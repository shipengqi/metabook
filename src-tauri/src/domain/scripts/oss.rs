//! Aliyun OSS capability + PNG → JPEG re-encoding.
//!
//! The runtime provides *functions*, not configuration: credentials,
//! bucket and endpoint are supplied by the script through
//! `bindings/oss.rs::oss_upload_file`. Nothing in this module reads a
//! config file from disk.
//!
//! Two responsibilities live together because screenshot scripts
//! commonly re-encode a PNG screencap into a JPEG before uploading:
//!
//! 1. **`png_to_jpeg`** — decode a PNG buffer, optionally downscale, encode
//!    JPEG at a given quality. Pure computation, no IO, easy to unit-test.
//! 2. **OSS `PUT`** — sign a request with HMAC-SHA1 per Aliyun's canonical
//!    string-to-sign format, then send it via a blocking `reqwest` client.
//!    The two ingredients — [`build_string_to_sign`] and [`sign_hmac_sha1`] —
//!    are exposed separately so unit tests can lock the wire format without
//!    hitting the network.
//!
//! Object keys must contain only URL-safe bytes; see
//! [`sanitize_key_segment`] and the guard in `bindings/oss.rs`. A key that
//! reqwest would percent-encode while the signature signs it raw yields a
//! 403 SignatureDoesNotMatch.

use std::sync::OnceLock;
use std::time::Duration;

// ─── Config ───────────────────────────────────────────────────────────────────

/// Credentials + target bucket for one Aliyun OSS upload.
///
/// Fields are `pub` because the Rhai binding constructs this from a
/// script-supplied map. The struct is deliberately not `Clone` — secrets
/// shouldn't be casually duplicated.
pub struct OssConfig {
    pub access_key_id: String,
    pub access_key_secret: String,
    pub bucket_name: String,
    pub endpoint: String,
}

// ─── Aliyun signature primitives (pure, unit-testable) ────────────────────────

/// Build Aliyun's canonical string-to-sign for a single-object `PUT`.
///
/// Format (see Aliyun OSS "Adding a signature to a header" docs):
///
/// ```text
/// VERB\n
/// Content-MD5\n
/// Content-Type\n
/// Date\n
/// CanonicalizedOSSHeaders
/// CanonicalizedResource
/// ```
///
/// We don't send Content-MD5 (blank line) and we don't send any
/// `x-oss-*` headers, so `CanonicalizedOSSHeaders` is empty. The
/// `CanonicalizedResource` for a bucket + key is `/{bucket}/{key}`.
pub fn build_string_to_sign(
    method: &str,
    content_type: &str,
    date: &str,
    bucket: &str,
    key: &str,
) -> String {
    format!(
        "{}\n\n{}\n{}\n/{}/{}",
        method, content_type, date, bucket, key
    )
}

/// HMAC-SHA1 sign `string_to_sign` with `secret` and base64-encode the
/// digest. Returns `Err` only on the (documented-impossible) case of
/// HMAC key init failing.
pub fn sign_hmac_sha1(secret: &str, string_to_sign: &str) -> Result<String, String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use hmac::{Hmac, KeyInit, Mac};
    use sha1::Sha1;

    let mut mac = Hmac::<Sha1>::new_from_slice(secret.as_bytes())
        .map_err(|e| e.to_string())?;
    mac.update(string_to_sign.as_bytes());
    Ok(STANDARD.encode(mac.finalize().into_bytes()))
}

/// Strip the URL scheme from an endpoint, e.g.
/// `"https://oss-cn-beijing.aliyuncs.com"` → `"oss-cn-beijing.aliyuncs.com"`.
///
/// The full upload URL is `https://{bucket}.{host}/{key}` — we always use
/// HTTPS regardless of what the config declares.
pub fn endpoint_host(endpoint: &str) -> &str {
    endpoint
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/')
}

/// Make one OSS object-key segment safe for BOTH the request URL and the
/// `CanonicalizedResource` used in the HMAC-SHA1 signature.
///
/// `task_name` / `label` come straight from a user script and may contain
/// spaces, CJK characters, `?`, `#` or `/`. reqwest percent-encodes those
/// in the URL while the signature still signs the raw key — Aliyun then
/// sees a different resource and returns 403 SignatureDoesNotMatch.
/// Restricting to `[A-Za-z0-9._-]` keeps both sides byte-identical and
/// also closes the `..` path-traversal shape.
pub fn sanitize_key_segment(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "_".to_string()
    } else {
        cleaned
    }
}

// ─── Backend-signed upload (user-isolated) ───────────────────────────────────

/// Signed upload instructions returned by livesrv.
#[derive(Debug, Clone)]
pub struct UploadTicket {
    pub upload_url: String,
    pub headers: Vec<(String, String)>,
    pub size_bytes: u64,
    pub key: String,
}

#[derive(serde::Deserialize)]
struct UploadURLResponse {
    code: i64,
    message: String,
    data: UploadURLData,
}

#[derive(serde::Deserialize)]
struct UploadURLData {
    key: String,
    upload_url: String,
    headers: std::collections::HashMap<String, String>,
    size_bytes: i64,
}

/// Strip the OSS signature query string to get the stable object URL that
/// can be reported back as a task screenshot. The signed URL itself must
/// never be persisted or logged.
pub fn public_url_from_upload_url(upload_url: &str) -> Result<String, String> {
    let mut url = reqwest::Url::parse(upload_url)
        .map_err(|_| "oss: backend returned an invalid upload_url".to_string())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("oss: backend returned an unsafe upload_url".to_string());
    }
    url.set_query(None);
    url.set_fragment(None);
    Ok(url.to_string())
}

// Per-timeout-profile client cache. Constructing a blocking client
// reloads TLS roots and creates a new pool every time; screenshot
// scripts call these functions in tight loops and were paying that cost
// on every upload.
static CLIENT_10S: OnceLock<reqwest::blocking::Client> = OnceLock::new();
static CLIENT_30S: OnceLock<reqwest::blocking::Client> = OnceLock::new();
static CLIENT_PUT_30S: OnceLock<reqwest::blocking::Client> = OnceLock::new();

fn cached_client(
    slot: &'static OnceLock<reqwest::blocking::Client>,
    connect_secs: Option<u64>,
    total_secs: u64,
) -> Result<&'static reqwest::blocking::Client, String> {
    if slot.get().is_none() {
        let mut builder = reqwest::blocking::Client::builder().timeout(Duration::from_secs(total_secs));
        if let Some(secs) = connect_secs {
            builder = builder.connect_timeout(Duration::from_secs(secs));
        }
        let client = builder
            .build()
            .map_err(|e| format!("oss: cannot build HTTP client: {e}"))?;
        let _ = slot.set(client);
    }
    Ok(slot.get().expect("client was just set"))
}

/// Ask livesrv for a PUT URL scoped to the API key owner's OSS prefix.
/// The script supplies only a relative prefix/filename; `user_id` is never
/// sent, so a client cannot escape its user space.
pub fn request_upload_url(
    backend_url: &str,
    api_key: &str,
    client_id: &str,
    prefix: &str,
    filename: &str,
    content_type: &str,
    size_bytes: u64,
) -> Result<UploadTicket, String> {
    let endpoint = format!("{}/oss/upload-url", backend_url.trim_end_matches('/'));
    let body = serde_json::json!({
        "prefix": prefix,
        "filename": filename,
        "content_type": content_type,
        "size_bytes": size_bytes,
    });
    let client = cached_client(&CLIENT_10S, Some(5), 10)?;
    let response = client
        .post(endpoint)
        .header("Authorization", api_key)
        .header("X-Client-Id", client_id)
        .json(&body)
        .send()
        .map_err(|e| format!("oss: upload-url request failed: {e}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("oss: upload-url returned HTTP {status}"));
    }
    let parsed: UploadURLResponse = response
        .json()
        .map_err(|e| format!("oss: invalid upload-url response: {e}"))?;
    if parsed.code != 200 {
        return Err(format!("oss: upload-url failed: {}", parsed.message));
    }
    if parsed.data.size_bytes < 0 || parsed.data.size_bytes as u64 != size_bytes {
        return Err("oss: upload-url size_bytes mismatch".to_string());
    }
    // Basic sanity check (http(s), host present, no userinfo) + strip the
    // signature before we use the URL. NOTE: this is NOT a host allowlist
    // — backends legitimately use custom domains / CDNs. A malicious
    // backend could still name another host; that is consciously out of
    // scope here because restricting hosts would break deployments.
    public_url_from_upload_url(&parsed.data.upload_url)?;

    let mut headers: Vec<(String, String)> = parsed.data.headers.into_iter().collect();
    headers.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(UploadTicket {
        upload_url: parsed.data.upload_url,
        headers,
        size_bytes,
        key: parsed.data.key,
    })
}

/// PUT the local bytes to the signed URL. `Content-Length` is set by reqwest
/// from the body; sending it twice corrupts the signed request.
pub fn put_upload(ticket: &UploadTicket, data: Vec<u8>) -> Result<(), String> {
    if data.len() as u64 != ticket.size_bytes {
        return Err(format!(
            "oss: local file size {} does not match signed size {}",
            data.len(),
            ticket.size_bytes
        ));
    }
    let client = cached_client(&CLIENT_30S, Some(5), 30)?;
    let mut req = client.put(&ticket.upload_url);
    for (name, value) in &ticket.headers {
        if name.eq_ignore_ascii_case("content-length") {
            continue;
        }
        req = req.header(name.as_str(), value.as_str());
    }
    let response = req
        .body(data)
        .send()
        .map_err(|e| format!("oss: signed PUT failed: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("oss: signed PUT returned HTTP {}", response.status()));
    }
    Ok(())
}

// ─── Network PUT ──────────────────────────────────────────────────────────────

/// Upload raw bytes to Aliyun OSS at `key`, using HMAC-SHA1 auth.
///
/// `key` is the object path within the bucket, e.g.
/// `"task/device/step_20240101_120000.jpg"`.
///
/// 30-second timeout. Non-2xx status → `Err`. Called synchronously from
/// the `oss_upload_file` Rhai binding; an error propagates as a Rhai
/// exception so the script can decide whether to retry or continue.
pub fn oss_put(cfg: &OssConfig, key: &str, data: Vec<u8>, content_type: &str) -> Result<(), String> {
    let date = chrono::Utc::now()
        .format("%a, %d %b %Y %H:%M:%S GMT")
        .to_string();
    let string_to_sign = build_string_to_sign("PUT", content_type, &date, &cfg.bucket_name, key);
    let sig = sign_hmac_sha1(&cfg.access_key_secret, &string_to_sign)?;

    let url = format!(
        "https://{}.{}/{}",
        cfg.bucket_name,
        endpoint_host(&cfg.endpoint),
        key
    );

    let client = cached_client(&CLIENT_PUT_30S, None, 30)?;

    let resp = client
        .put(&url)
        .header("Date", &date)
        .header("Content-Type", content_type)
        .header("Authorization", format!("OSS {}:{}", cfg.access_key_id, sig))
        .body(data)
        .send()
        .map_err(|e| format!("OSS PUT failed: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("OSS PUT {} returned {}", key, resp.status()));
    }
    Ok(())
}

// ─── PNG → JPEG ───────────────────────────────────────────────────────────────

/// Decode a PNG buffer, optionally downscale, and re-encode as JPEG.
///
/// - `quality` — JPEG encoder quality, 0..=100. Higher = larger.
/// - `max_width` — if non-zero AND the source width exceeds it, downscale
///   proportionally with `Triangle` filtering. `0` means "no downscale".
///
/// Errors on PNG decode failure or JPEG encode failure. Pure computation
/// — no IO, safe for unit tests.
pub fn png_to_jpeg(png: &[u8], quality: u8, max_width: u32) -> Result<Vec<u8>, String> {
    use image::{ImageReader, Limits};
    use std::io::Cursor;

    // `image`'s default limit is 512 MiB of total allocation, which still
    // allows a hostile / corrupt header to request e.g. a 100k×100k image
    // before the decoder notices. Screenshots from a phone are at most a
    // few thousand pixels per side; 8192 and 128 MiB leave generous headroom
    // while turning a malformed PNG into a cheap error.
    let mut reader = ImageReader::new(Cursor::new(png))
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let img = reader
        .decode()
        .map_err(|e| format!("PNG decode failed: {}", e))?;

    let img = if max_width > 0 && img.width() > max_width {
        let scale = max_width as f32 / img.width() as f32;
        let new_h = (img.height() as f32 * scale) as u32;
        img.resize(max_width, new_h, image::imageops::FilterType::Triangle)
    } else {
        img
    };

    // Heuristic pre-size: JPEG output is typically smaller than PNG input,
    // so len/2 is a reasonable initial capacity (floor 8 KiB).
    let estimated_capacity = std::cmp::max(8192, png.len() / 2);
    let mut buf = Vec::with_capacity(estimated_capacity);
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality);
    encoder
        .encode_image(&img)
        .map_err(|e| format!("JPEG encode failed: {}", e))?;
    Ok(buf)
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_url_from_upload_url_strips_signature_without_touching_key() {
        let signed = "https://bucket.oss-cn-beijing.aliyuncs.com/u/7/dy/20261126/abc_1.jpg?X-Amz-Signature=secret&x=1";
        assert_eq!(
            public_url_from_upload_url(signed).unwrap(),
            "https://bucket.oss-cn-beijing.aliyuncs.com/u/7/dy/20261126/abc_1.jpg"
        );
    }

    #[test]
    fn public_url_from_upload_url_rejects_credentials_and_non_http() {
        assert!(public_url_from_upload_url("ftp://bucket/x.jpg?sig=1").is_err());
        assert!(public_url_from_upload_url("https://u:p@bucket/x.jpg").is_err());
        assert!(public_url_from_upload_url("not a url").is_err());
    }

    #[test]
    fn put_upload_refuses_size_mismatch_before_network() {
        let ticket = UploadTicket {
            upload_url: "https://example.invalid/x.jpg".into(),
            headers: vec![("Content-Type".into(), "image/jpeg".into())],
            size_bytes: 2,
            key: "x.jpg".into(),
        };
        let err = put_upload(&ticket, b"abc".to_vec()).unwrap_err();
        assert!(err.contains("size mismatch") || err.contains("does not match"));
    }

    /// Golden test for the exact wire format Aliyun expects. Locks the
    /// canonical string-to-sign shape — if this ever drifts, uploads will
    /// silently start returning 403 (SignatureDoesNotMatch).
    #[test]
    fn string_to_sign_matches_aliyun_canonical_form() {
        let got = build_string_to_sign(
            "PUT",
            "image/jpeg",
            "Wed, 01 Jan 2025 00:00:00 GMT",
            "my-bucket",
            "task/device/step_1.jpg",
        );
        assert_eq!(
            got,
            "PUT\n\nimage/jpeg\nWed, 01 Jan 2025 00:00:00 GMT\n/my-bucket/task/device/step_1.jpg"
        );
    }

    /// Golden signature — computed once with a known key + payload and
    /// pinned. Catches any accidental base64/encoding change in future
    /// dependency bumps.
    #[test]
    fn sign_hmac_sha1_produces_stable_base64() {
        // Reference computation: HMAC-SHA1(key="test-secret",
        // msg="PUT\n\nimage/jpeg\nWed, 01 Jan 2025 00:00:00 GMT\n/b/k.jpg")
        // then base64 STANDARD.
        let sig = sign_hmac_sha1(
            "test-secret",
            "PUT\n\nimage/jpeg\nWed, 01 Jan 2025 00:00:00 GMT\n/b/k.jpg",
        )
        .expect("hmac init should not fail");
        // Value pinned; if `hmac`/`sha1`/`base64` semantics change, this
        // fails and forces us to re-verify against Aliyun docs.
        assert_eq!(sig, "bo3sNx9p5/04NCD8jJ0JcyCac/k=");
    }

    /// The stripping rule must handle both schemes and leave a bare host
    /// with no scheme untouched.
    #[test]
    fn endpoint_host_strips_scheme() {
        assert_eq!(
            endpoint_host("https://oss-cn-beijing.aliyuncs.com"),
            "oss-cn-beijing.aliyuncs.com"
        );
        assert_eq!(
            endpoint_host("http://oss-cn-beijing.aliyuncs.com"),
            "oss-cn-beijing.aliyuncs.com"
        );
        assert_eq!(
            endpoint_host("oss-cn-beijing.aliyuncs.com"),
            "oss-cn-beijing.aliyuncs.com"
        );
        assert_eq!(
            endpoint_host("https://oss-cn-beijing.aliyuncs.com/"),
            "oss-cn-beijing.aliyuncs.com"
        );
    }

    /// Every segment that ends up in an object key must survive the
    /// round-trip through a URL unchanged — otherwise the signed
    /// CanonicalizedResource and the path Aliyun sees diverge (403).
    #[test]
    fn sanitize_key_segment_keeps_only_url_safe_bytes() {
        assert_eq!(sanitize_key_segment("dy.comment"), "dy.comment");
        // `.` is legal in a URL path, so it is preserved (only `:` is
        // replaced here); the binding applies its own `.`/`:` rule for
        // device serials to keep local filenames stable.
        assert_eq!(sanitize_key_segment("127.0.0.1:5555"), "127.0.0.1_5555");
        assert_eq!(sanitize_key_segment("评论任务"), "____");
        assert_eq!(sanitize_key_segment("a/b?c#d e"), "a_b_c_d_e");
        assert_eq!(sanitize_key_segment(".."), "_");
        assert_eq!(sanitize_key_segment(""), "_");
        // Already-clean segments are untouched, so existing keys are stable.
        assert_eq!(sanitize_key_segment("task_20261107_1"), "task_20261107_1");
    }

    /// Round-trip: a valid PNG in → JPEG bytes out, whose header starts
    /// with the JPEG SOI marker `0xFF 0xD8`. Also verifies that `max_width=0`
    /// means "don't downscale" — the encoded JPEG decodes back to the
    /// original dimensions.
    #[test]
    fn request_upload_url_sends_key_and_client_id_and_parses_ticket() {
        use std::io::{Read, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback listener");
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let mut raw = Vec::new();
            loop {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                if raw.windows(4).any(|part| part == b"\r\n\r\n") {
                    break;
                }
            }
            let body = r#"{"code":200,"message":"ok","data":{"key":"dy/1.jpg","upload_url":"https://oss.example.com/bucket/dy/1.jpg?sig=secret","headers":{"Content-Type":"image/jpeg"},"size_bytes":4}}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream.write_all(response.as_bytes()).unwrap();
            String::from_utf8(raw).unwrap()
        });

        let ticket = request_upload_url(
            &format!("http://{addr}"),
            "saved-api-key",
            "mb-test-client",
            "dy",
            "1.jpg",
            "image/jpeg",
            4,
        )
        .expect("valid ticket");
        let request = server.join().unwrap();
        let lower = request.to_ascii_lowercase();
        assert!(lower.starts_with("post /oss/upload-url http/1.1"));
        assert!(lower.contains("authorization: saved-api-key\r\n"));
        assert!(lower.contains("x-client-id: mb-test-client\r\n"));
        assert!(request.contains("\"prefix\":\"dy\""));
        assert_eq!(ticket.key, "dy/1.jpg");
        assert_eq!(ticket.size_bytes, 4);
        assert_eq!(
            ticket.headers,
            vec![("Content-Type".to_owned(), "image/jpeg".to_owned())]
        );
    }

    #[test]
    fn request_upload_url_rejects_size_mismatch_and_non_success_codes() {
        use std::io::{Read, Write};

        for (status, body) in [
            (
                "200 OK",
                r#"{"code":200,"message":"ok","data":{"key":"k","upload_url":"https://oss.example.com/b/k","headers":{},"size_bytes":3}}"#,
            ),
            ("401 Unauthorized", "{}"),
        ] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind listener");
            let addr = listener.local_addr().unwrap();
            let server = std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf).unwrap();
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes());
            });
            let err = request_upload_url(
                &format!("http://{addr}"),
                "saved-api-key",
                "mb-test-client",
                "dy",
                "1.jpg",
                "image/jpeg",
                4,
            )
            .expect_err("must reject");
            server.join().unwrap();
            assert!(err.contains("size_bytes mismatch") || err.contains("HTTP 401"), "{err}");
        }
    }

    #[test]
    fn png_to_jpeg_round_trips_a_synthetic_image() {
        // Build a 32×16 RGB PNG in-memory.
        let png = {
            let img = image::RgbImage::from_fn(32, 16, |x, y| {
                image::Rgb([(x * 8) as u8, (y * 16) as u8, 128])
            });
            let mut buf = Vec::new();
            image::DynamicImage::ImageRgb8(img)
                .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
                .expect("png encode");
            buf
        };

        let jpeg = png_to_jpeg(&png, 80, 0).expect("re-encode");
        assert!(jpeg.len() > 2, "encoded jpeg should not be empty");
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8], "must be a JPEG (SOI marker)");

        // Round-trip decode and confirm dimensions are preserved (no downscale).
        let decoded = image::load_from_memory(&jpeg).expect("jpeg decode");
        assert_eq!(decoded.width(), 32);
        assert_eq!(decoded.height(), 16);
    }

    /// `max_width` > 0 and less than the source width must downscale
    /// proportionally.
    #[test]
    fn png_to_jpeg_downscales_when_max_width_smaller() {
        let png = {
            let img = image::RgbImage::from_pixel(200, 100, image::Rgb([100, 150, 200]));
            let mut buf = Vec::new();
            image::DynamicImage::ImageRgb8(img)
                .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
                .expect("png encode");
            buf
        };

        let jpeg = png_to_jpeg(&png, 70, 50).expect("re-encode");
        let decoded = image::load_from_memory(&jpeg).expect("jpeg decode");
        assert_eq!(decoded.width(), 50, "downscaled to max_width");
        assert_eq!(decoded.height(), 25, "aspect ratio preserved (100 * 50/200)");
    }

    /// Corrupt input → `Err`, not panic.
    #[test]
    fn png_to_jpeg_returns_err_on_garbage_input() {
        let result = png_to_jpeg(b"not a png", 80, 0);
        assert!(result.is_err(), "garbage input must not panic or succeed");
    }
}
