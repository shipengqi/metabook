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

    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;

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
    use image::ImageReader;
    use std::io::Cursor;

    let img = ImageReader::new(Cursor::new(png))
        .with_guessed_format()
        .map_err(|e| e.to_string())?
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
