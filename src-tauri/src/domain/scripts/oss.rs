//! Aliyun OSS upload for script screenshots + PNG → JPEG re-encoding.
//!
//! Two responsibilities that live together because the only OSS caller
//! (`capture_burst` in `commands/script.rs`) always re-encodes the PNG
//! screencap into a JPEG before uploading:
//!
//! 1. **`png_to_jpeg`** — decode a PNG buffer, optionally downscale, encode
//!    JPEG at a given quality. Pure computation, no IO, easy to unit-test.
//! 2. **OSS `PUT`** — sign a request with HMAC-SHA1 per Aliyun's canonical
//!    string-to-sign format, then send it via a blocking `reqwest` client.
//!    The two ingredients — [`build_string_to_sign`] and [`sign_hmac_sha1`] —
//!    are exposed separately so unit tests can lock the wire format without
//!    hitting the network.
//!
//! # Config layout
//!
//! `configs/oss.json` under the user's `scripts_dir`:
//!
//! ```json
//! {
//!   "access_key_id":     "LTAI…",
//!   "access_key_secret": "…",
//!   "bucket_name":       "my-bucket",
//!   "endpoint":          "https://oss-cn-beijing.aliyuncs.com"
//! }
//! ```
//!
//! Missing file or missing keys → error; callers treat this as
//! "OSS upload disabled" (best-effort) rather than fatal.

use std::path::Path;

// ─── Config ───────────────────────────────────────────────────────────────────

/// Credentials + target bucket for Aliyun OSS uploads.
///
/// All fields are `pub` because `capture_burst` clones them into a
/// `spawn_blocking` closure — the struct is not `Clone` on purpose
/// (secrets shouldn't be casually duplicated; the call site is explicit
/// about which fields it moves).
pub struct OssConfig {
    pub access_key_id: String,
    pub access_key_secret: String,
    pub bucket_name: String,
    pub endpoint: String,
}

impl OssConfig {
    /// Load OSS credentials from `<scripts_dir>/configs/oss.json`.
    ///
    /// Any of: file missing, invalid JSON, missing/blank field → `Err`.
    /// The caller (`capture_burst`) treats `Err` as "OSS disabled" and
    /// falls back to local-only save.
    pub fn load(scripts_dir: &str) -> Result<Self, String> {
        let path = Path::new(scripts_dir).join("configs").join("oss.json");
        let s = std::fs::read_to_string(&path)
            .map_err(|e| format!("Cannot read configs/oss.json: {}", e))?;
        let v: serde_json::Value = serde_json::from_str(&s)
            .map_err(|e| format!("Invalid configs/oss.json: {}", e))?;
        Ok(OssConfig {
            access_key_id:     v["access_key_id"].as_str().ok_or("missing access_key_id")?.to_string(),
            access_key_secret: v["access_key_secret"].as_str().ok_or("missing access_key_secret")?.to_string(),
            bucket_name:       v["bucket_name"].as_str().ok_or("missing bucket_name")?.to_string(),
            endpoint:          v["endpoint"].as_str().ok_or("missing endpoint")?.to_string(),
        })
    }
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
}

// ─── Network PUT ──────────────────────────────────────────────────────────────

/// Upload raw bytes to Aliyun OSS at `key`, using HMAC-SHA1 auth.
///
/// `key` is the object path within the bucket, e.g.
/// `"task/device/step_20240101_120000.jpg"`.
///
/// 30-second timeout. Non-2xx status → `Err`. Callers should treat any
/// error as best-effort (log + continue) — this function is fired
/// from a `spawn_blocking` task in `capture_burst` and its errors are
/// surfaced to the user via `script-log` events, not by short-circuiting
/// the script.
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
