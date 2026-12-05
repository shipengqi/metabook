//! HTTP binding — blocking `reqwest` client with JSON body / response
//! unwrapping.
//!
//! Bindings registered here:
//! - `http(method, url, body, headers)` → `{status: int, body: Dynamic}`
//!
//! Body serialisation goes through `util::rhai_to_json`; response bodies
//! that parse as JSON are unwrapped via `util::json_to_rhai`, so scripts
//! can index `resp.body.status_code` etc. directly; non-JSON responses
//! come back as a plain string.
//!
//! # Why blocking
//!
//! Rhai bindings are synchronous. The whole script runs inside
//! `spawn_blocking`, so a blocking `reqwest::blocking::Client` is fine
//! — it doesn't tie up an async task slot. Migrating to
//! `reqwest::Client` + `Handle::block_on` would gain nothing here.
//!
//! # Why an explicit timeout
//!
//! A bare blocking client does carry an implicit ~30s *total* timeout,
//! but no `connect_timeout` at all. While a script is blocked inside a native
//! Rust binding the Rhai VM does not advance, so `on_progress` never
//! fires and `stop_script`'s cancel token cannot be observed — the run
//! hangs until the socket gives up. Pinning connect 5s / total 10s
//! (matching `domain::api_key::HttpKeyValidator`) bounds that window
//! and keeps cancellation observable.

use std::error::Error as StdError;
use std::sync::OnceLock;

use rhai::Engine;

use crate::domain::scripts::bindings::runtime;
use crate::domain::scripts::util::{json_to_rhai, rhai_to_json};

/// Ceiling for a response body buffered by `http()`. Backend payloads here
/// are small JSON blobs; 32 MiB is far beyond any legitimate reply and
/// stops a hostile / misbehaving endpoint from exhausting script memory.
const MAX_RESPONSE_BYTES: u64 = 32 * 1024 * 1024;

/// `reqwest::Error`'s Display only says "error sending request for url (...)".
/// The actionable part (connection refused, DNS failure, read timeout, …)
/// lives in its `source()` chain, so surface the whole chain to scripts.
fn error_chain(err: &(dyn StdError + 'static)) -> String {
    let mut parts = vec![err.to_string()];
    let mut source = err.source();
    while let Some(cause) = source {
        parts.push(cause.to_string());
        source = cause.source();
    }
    parts.join(": ")
}

/// Keep transport failures distinguishable from HTTP status failures:
/// `expect()` handles the latter, while scripts need to back off on the
/// former. Prefix is stable so scripts can classify without string sniffing.
fn transport_error(err: &reqwest::Error) -> String {
    let kind = if err.is_connect() {
        "connect"
    } else if err.is_timeout() {
        "timeout"
    } else {
        "request"
    };
    format!("http transport({kind}): {}", error_chain(err))
}

/// Build the blocking client with both timeouts set. Extracted as a
/// pure function so it can be asserted without touching `RUN_CTX`.
fn build_http_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(5))
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())
}

/// Reuse one client across all `http()` calls. Building a client reloads
/// the TLS roots and creates a fresh connection pool each time, so the
/// old per-call construction prevented keep-alive and wasted CPU on
/// every script heartbeat.
static HTTP_CLIENT: OnceLock<reqwest::blocking::Client> = OnceLock::new();

fn cached_http_client() -> Result<&'static reqwest::blocking::Client, String> {
    if HTTP_CLIENT.get().is_none() {
        let client = build_http_client()?;
        let _ = HTTP_CLIENT.set(client);
    }
    Ok(HTTP_CLIENT.get().expect("client was just set"))
}

pub fn register(engine: &mut Engine) {
    engine.register_fn(
        "http",
        |method: &str,
         url: &str,
         body: rhai::Map,
         headers: rhai::Map|
         -> Result<rhai::Map, Box<rhai::EvalAltResult>> {
            let run = runtime::current();
            runtime::check_cancel(&run)?;

            let client =
                cached_http_client().map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let mut req = match method.to_uppercase().as_str() {
                "GET" => client.get(url),
                "POST" => client.post(url),
                "PUT" => client.put(url),
                "DELETE" => client.delete(url),
                "PATCH" => client.patch(url),
                other => return Err(format!("http: unsupported method '{}'", other).into()),
            };

            for (k, v) in &headers {
                let val = v
                    .clone()
                    .into_string()
                    .map_err(|_| -> Box<rhai::EvalAltResult> {
                        "http: header values must be strings".into()
                    })?;
                req = req.header(k.as_str(), val);
            }

            if !body.is_empty() {
                let json_body: serde_json::Value = body
                    .iter()
                    .map(|(k, v)| (k.to_string(), rhai_to_json(v)))
                    .collect();
                req = req.json(&json_body);
            }

            let resp = req
                .send()
                .map_err(|e| -> Box<rhai::EvalAltResult> { transport_error(&e).into() })?;
            let status = resp.status().as_u16() as i64;

            // Reject known-oversized bodies before `text()` buffers the
            // whole thing into memory. Responses without Content-Length
            // are streamed as before (documented residual).
            if resp.content_length().unwrap_or(0) > MAX_RESPONSE_BYTES {
                return Err(format!(
                    "http: response body exceeds {} byte limit",
                    MAX_RESPONSE_BYTES
                )
                .into());
            }
            let text = resp
                .text()
                .map_err(|e| -> Box<rhai::EvalAltResult> { transport_error(&e).into() })?;

            let body_val = if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                json_to_rhai(&json)
            } else {
                rhai::Dynamic::from(text)
            };

            let mut result = rhai::Map::new();
            result.insert("status".into(), rhai::Dynamic::from(status));
            result.insert("body".into(), body_val);
            runtime::check_cancel(&run)?;
            Ok(result)
        },
    );
}

#[cfg(test)]
mod tests {
    use std::fmt;

    use super::*;

    #[derive(Debug)]
    struct ChainError(&'static str, Option<Box<dyn StdError>>);

    impl fmt::Display for ChainError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.0)
        }
    }

    impl StdError for ChainError {
        fn source(&self) -> Option<&(dyn StdError + 'static)> {
            self.1.as_deref()
        }
    }

    #[test]
    fn http_client_builds_with_both_timeouts() {
        assert!(build_http_client().is_ok());
    }

    #[test]
    fn error_chain_includes_underlying_cause() {
        let root = ChainError("connection refused (os error 111)", None);
        let outer = ChainError("tcp connect error", Some(Box::new(root)));

        assert_eq!(error_chain(&outer), "tcp connect error: connection refused (os error 111)");
    }
}
