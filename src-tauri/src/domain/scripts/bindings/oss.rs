//! Aliyun OSS bindings — capability only, configuration comes from the script.
//!
//! The engine never reads credentials from disk. Credentials, bucket and
//! endpoint are supplied by the script as a Rhai map, so the author decides
//! where they come from (literal, `load_json`, an env-derived file, ...).
//! This is the original design: the runtime provides functions, the script
//! provides policy.
//!
//! Bindings registered here:
//! - `oss_upload_file(cfg, key, path, content_type)` → public URL string (script-owned credentials)
//! - `oss_upload_via_livesrv(backend_url, prefix, filename, path, content_type)` → public URL string
//! - `oss_safe_key(s)` → URL-safe single key segment
//!
//! Example:
//! ```rhai
//! let cfg = #{
//!     access_key_id: "...",
//!     access_key_secret: "...",
//!     bucket_name: "my-bucket",
//!     endpoint: "https://oss-cn-beijing.aliyuncs.com"
//! };
//! let paths = capture_burst("step");
//! let url = oss_upload_file(cfg, `my_task/${oss_safe_key(label)}/1.jpg`,
//!                           paths[0], "image/jpeg");
//! ```

use rhai::{Engine, Map};
use std::sync::Arc;

use crate::domain::api_key::CredentialStore;
use crate::domain::scripts::bindings::runtime;
use crate::domain::scripts::oss::{
    endpoint_host, oss_put, public_url_from_upload_url, put_upload, request_upload_url,
    sanitize_key_segment, OssConfig,
};

/// Characters that survive a URL round-trip unchanged in an OSS object key.
///
/// Kept deliberately narrow: the same key string is used verbatim in BOTH
/// the request URL and the HMAC-SHA1 CanonicalizedResource. Any character
/// reqwest might percent-encode would desynchronise the two and produce a
/// 403 SignatureDoesNotMatch (the exact bug that motivated
/// `sanitize_key_segment`).
fn is_key_safe(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/' | b'~')
}

fn read_field(cfg: &Map, field: &str) -> Result<String, Box<rhai::EvalAltResult>> {
    let value = cfg
        .iter()
        .find(|(k, _)| k.as_str() == field)
        .and_then(|(_, v)| v.clone().into_string().ok())
        .ok_or_else(|| format!("oss: cfg.{} is missing or not a string", field))?;
    if value.trim().is_empty() {
        return Err(format!("oss: cfg.{} must not be empty", field).into());
    }
    Ok(value)
}

fn config_from_map(cfg: &Map) -> Result<OssConfig, Box<rhai::EvalAltResult>> {
    Ok(OssConfig {
        access_key_id: read_field(cfg, "access_key_id")?,
        access_key_secret: read_field(cfg, "access_key_secret")?,
        bucket_name: read_field(cfg, "bucket_name")?,
        endpoint: read_field(cfg, "endpoint")?,
    })
}

pub fn register(
    engine: &mut Engine,
    store: Arc<dyn CredentialStore>,
    client_id: Arc<String>,
) {
    // Pure helper: lets scripts derive a safe key segment from arbitrary
    // task names / labels (CJK, spaces, punctuation) without the engine
    // silently rewriting their keys.
    engine.register_fn("oss_safe_key", |s: &str| -> String {
        sanitize_key_segment(s)
    });

    engine.register_fn(
        "oss_upload_file",
        |cfg: rhai::Dynamic, key: &str, path: &str, content_type: &str|
         -> Result<String, Box<rhai::EvalAltResult>> {
            let run = runtime::current();
            runtime::check_cancel(&run)?;

            // `cfg` can be a `#{...}` literal OR the `Dynamic` produced by
            // `load_json()` — both hold a Map at runtime. Accepting Dynamic
            // lets scripts keep credentials in their own config file.
            let cfg_map = cfg
                .try_cast::<Map>()
                .ok_or_else(|| -> Box<rhai::EvalAltResult> {
                    "oss: cfg must be a map (#{...} or load_json(...))".into()
                })?;
            let cfg = config_from_map(&cfg_map)?;

            if key.is_empty() || key.starts_with('/') {
                return Err("oss: key must be a non-empty relative object path".into());
            }
            if let Some(bad) = key.as_bytes().iter().find(|&&b| !is_key_safe(b)) {
                return Err(format!(
                    "oss: key contains byte 0x{:02X}, which would be percent-encoded in the URL but not in the signature; run each path segment through oss_safe_key()",
                    bad
                )
                .into());
            }

            let data = std::fs::read(path).map_err(|e| -> Box<rhai::EvalAltResult> {
                format!("oss: cannot read '{}': {}", path, e).into()
            })?;
            let ct = if content_type.is_empty() {
                "application/octet-stream"
            } else {
                content_type
            };

            // NOTE: this is a blocking native call (30s timeout in
            // `oss_put`). Task #3's unified binding entry will wrap it with
            // cancellation + a shorter timeout; keep that in mind when
            // reviewing stop responsiveness for this function.
            oss_put(&cfg, key, data, ct)
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;

            runtime::check_cancel(&run)?;
            Ok(format!(
                "https://{}.{}/{}",
                cfg.bucket_name,
                endpoint_host(&cfg.endpoint),
                key
            ))
        },
    );

    // Backend-signed upload: livesrv decides the user-scoped key and signs
    // the PUT URL; the script only picks a relative prefix/filename.
    engine.register_fn(
        "oss_upload_via_livesrv",
        move |backend_url: &str,
              prefix: &str,
              filename: &str,
              path: &str,
              content_type: &str|
              -> Result<String, Box<rhai::EvalAltResult>> {
            let run = runtime::current();
            runtime::check_cancel(&run)?;

            let metadata = std::fs::metadata(path)
                .map_err(|e| -> Box<rhai::EvalAltResult> {
                    format!("oss: cannot stat '{}': {}", path, e).into()
                })?;
            let size = metadata.len();
            if size == 0 {
                return Err("oss: refusing to upload an empty file".into());
            }

            let api_key = store
                .read()
                .map_err(|e| -> Box<rhai::EvalAltResult> {
                    format!("oss: cannot read saved API key: {}", e).into()
                })?
                .ok_or_else(|| -> Box<rhai::EvalAltResult> {
                    "oss: no saved API key; configure it in settings first".into()
                })?;

            let ticket = request_upload_url(
                backend_url,
                &api_key,
                &client_id,
                prefix,
                filename,
                content_type,
                size,
            )
            .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            runtime::check_cancel(&run)?;

            let data = std::fs::read(path).map_err(|e| -> Box<rhai::EvalAltResult> {
                format!("oss: cannot read '{}': {}", path, e).into()
            })?;
            put_upload(&ticket, data)
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            runtime::check_cancel(&run)?;

            // The ticket's upload_url is signed; return only the stable public
            // object URL so scripts can report it as screenshot_url.
            public_url_from_upload_url(&ticket.upload_url)
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use rhai::Dynamic;

    fn cfg_map() -> Map {
        let mut m = Map::new();
        m.insert("access_key_id".into(), Dynamic::from("LTAI123"));
        m.insert("access_key_secret".into(), Dynamic::from("secret"));
        m.insert("bucket_name".into(), Dynamic::from("my-bucket"));
        m.insert(
            "endpoint".into(),
            Dynamic::from("https://oss-cn-beijing.aliyuncs.com"),
        );
        m
    }

    #[test]
    fn config_from_map_reads_every_field() {
        let cfg = config_from_map(&cfg_map()).expect("valid cfg");
        assert_eq!(cfg.access_key_id, "LTAI123");
        assert_eq!(cfg.access_key_secret, "secret");
        assert_eq!(cfg.bucket_name, "my-bucket");
        assert_eq!(cfg.endpoint, "https://oss-cn-beijing.aliyuncs.com");
    }

    #[test]
    fn config_from_map_rejects_missing_and_blank_fields() {
        let mut missing = cfg_map();
        missing.remove("bucket_name");
        assert!(config_from_map(&missing).is_err());

        let mut blank = cfg_map();
        blank.insert("access_key_secret".into(), Dynamic::from("   "));
        assert!(config_from_map(&blank).is_err());
    }

    #[test]
    fn cfg_from_load_json_shaped_dynamic_is_accepted() {
        // `load_json()` goes through `json_to_rhai()` and returns a
        // `Dynamic` wrapping a Map. The binding must accept that directly,
        // otherwise every script that keeps credentials in its own file
        // would need to rebuild the map by hand.
        let value = crate::domain::scripts::util::json_to_rhai(&serde_json::json!({
            "access_key_id": "LTAI123",
            "access_key_secret": "secret",
            "bucket_name": "my-bucket",
            "endpoint": "https://oss-cn-beijing.aliyuncs.com"
        }));
        let map = value
            .try_cast::<Map>()
            .expect("load_json()-shaped Dynamic must cast to Map");
        let cfg = config_from_map(&map).expect("valid cfg");
        assert_eq!(cfg.bucket_name, "my-bucket");
    }

    #[test]
    fn key_safety_rejects_space_and_non_ascii_but_allows_paths() {
        assert!("task/dev/step_1.jpg".as_bytes().iter().all(|&b| is_key_safe(b)));
        assert!(!"task name".as_bytes().iter().all(|&b| is_key_safe(b)));
        // CJK UTF-8 bytes are all >= 0x80 and must be rejected.
        assert!(!"任务".as_bytes().iter().all(|&b| is_key_safe(b)));
        assert!(!"a?b".as_bytes().iter().all(|&b| is_key_safe(b)));
    }
}
