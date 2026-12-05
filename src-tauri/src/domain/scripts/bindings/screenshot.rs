//! Screenshot bindings — single-frame save and burst capture.
//!
//! Bindings registered here:
//! - `screenshot_save(label)` → path
//! - `capture_burst(label)` → [path, …] (defaults)
//! - `capture_burst(label, options)` → [path, …]
//!
//! `capture_burst` saves JPEGs locally and never uploads. Frame count,
//! interval, JPEG quality, downscale width and the per-attempt screencap
//! timeout are all script-supplied via the optional `options` map; the
//! engine only holds conservative defaults.
//!
//! Uploading is a separate capability in `bindings/oss.rs`:
//! `oss_upload_file(cfg, key, path, content_type)`.

use std::sync::Arc;

use rhai::{Dynamic, Engine, Map};
use tauri::{Emitter, Manager};
use tokio::runtime::Handle;

use crate::domain::adb::{AdbBridge, AdbState};
use crate::domain::scripts::bindings::runtime;
use crate::domain::scripts::engine::with_run_ctx;
use crate::domain::scripts::oss::{png_to_jpeg, sanitize_key_segment};
use crate::domain::scripts::util::rand_f64;

/// `adb -s <device> exec-out screencap -p` returning raw PNG bytes.
/// Thin wrapper around [`AdbBridge::screencap_png`] — extracted for
/// test-time inspection of the migrated call chain (see PR-11a plan
/// and `bindings/device.rs::start_app_impl` docstring).
pub(super) async fn screencap_impl(
    bridge: &Arc<dyn AdbBridge>,
    device: &str,
) -> Result<Vec<u8>, String> {
    bridge.screencap_png(device).await
}

// ─── Burst options ───────────────────────────────────────────────────────────

/// Every knob `capture_burst` used to hard-code, now script-supplied.
/// `Default` reproduces the previous behaviour exactly so existing
/// one-argument calls are unchanged.
#[derive(Clone, Copy)]
struct BurstOptions {
    count: usize,
    quality: u8,
    /// `0` = keep the source resolution.
    max_width: u32,
    min_interval_ms: u64,
    max_interval_ms: u64,
    screencap_timeout_ms: u64,
}

impl Default for BurstOptions {
    fn default() -> Self {
        Self {
            count: 3,
            quality: 50,
            max_width: 0,
            min_interval_ms: 100,
            max_interval_ms: 250,
            screencap_timeout_ms: 3_000,
        }
    }
}

/// Read one optional integer option, rejecting wrong types and values
/// outside `[min, max]` before they can reach a `Duration` / `as` cast.
fn opt_int(
    opts: &Map,
    key: &str,
    default: i64,
    min: i64,
    max: i64,
) -> Result<i64, Box<rhai::EvalAltResult>> {
    let Some((_, v)) = opts.iter().find(|(k, _)| k.as_str() == key) else {
        return Ok(default);
    };
    let n = v.as_int().ok().ok_or_else(|| -> Box<rhai::EvalAltResult> {
        format!("capture_burst: options.{} must be an integer", key).into()
    })?;
    if !(min..=max).contains(&n) {
        return Err(format!(
            "capture_burst: options.{} must be in [{}, {}] (got {})",
            key, min, max, n
        )
        .into());
    }
    Ok(n)
}

impl BurstOptions {
    fn from_map(opts: &Map) -> Result<Self, Box<rhai::EvalAltResult>> {
        let d = Self::default();
        let min_ms = opt_int(
            opts,
            "min_interval_ms",
            d.min_interval_ms as i64,
            0,
            60_000,
        )?;
        let max_ms = opt_int(
            opts,
            "max_interval_ms",
            d.max_interval_ms as i64,
            0,
            60_000,
        )?;
        if max_ms < min_ms {
            return Err("capture_burst: max_interval_ms must be >= min_interval_ms".into());
        }
        Ok(Self {
            count: opt_int(opts, "count", d.count as i64, 1, 20)? as usize,
            quality: opt_int(opts, "quality", d.quality as i64, 1, 100)? as u8,
            max_width: opt_int(opts, "max_width", d.max_width as i64, 0, 4096)? as u32,
            min_interval_ms: min_ms as u64,
            max_interval_ms: max_ms as u64,
            screencap_timeout_ms: opt_int(
                opts,
                "screencap_timeout_ms",
                d.screencap_timeout_ms as i64,
                100,
                60_000,
            )? as u64,
        })
    }
}

/// Shared implementation behind both `capture_burst` overloads.
fn capture_burst_impl(
    label: &str,
    opts: BurstOptions,
) -> Result<rhai::Array, Box<rhai::EvalAltResult>> {
    let (app, device, sd, run_id, cancel) = with_run_ctx(|ctx| {
        (
            ctx.app.clone(),
            ctx.device.clone(),
            ctx.scripts_dir.clone(),
            ctx.run_id.clone(),
            ctx.cancel.clone(),
        )
    });
    let bridge_state = app.state::<AdbState>();
    let bridge: Arc<dyn AdbBridge> = bridge_state.inner().clone();

    let dir = std::path::Path::new(&sd).join("screenshots");
    std::fs::create_dir_all(&dir)
        .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;

    // Keep the pre-existing `.`/`:` → `_` rule so local filenames stay
    // byte-identical, then sanitise anything else unusual.
    let safe_serial = sanitize_key_segment(&device.replace([':', '.'], "_"));
    let ts = chrono::Local::now().format("%Y%m%d_%H%M%S%3f").to_string();
    let safe_label = if label.is_empty() {
        String::new()
    } else {
        // `label` is script-supplied and commonly Chinese. Slicing by
        // *bytes* can land mid-UTF-8 and panic — with `panic = "abort"`
        // that kills the whole app. Take 20 chars, then replace
        // filename-illegal characters while leaving Unicode intact.
        let short: String = label.chars().take(20).collect();
        let cleaned = safe_label_chars(&short);
        format!("_{}", cleaned)
    };

    let mut paths: rhai::Array = Vec::new();

    for j in 0..opts.count {
        // Native bindings do not advance the Rhai VM, so `on_progress`
        // cannot observe cancellation in here — check the token ourselves.
        if cancel.is_cancelled() {
            return Err("脚本已停止".into());
        }
        if j > 0 {
            let span = opts.max_interval_ms.saturating_sub(opts.min_interval_ms);
            let ms = opts.min_interval_ms + (rand_f64() * span as f64) as u64;
            std::thread::sleep(std::time::Duration::from_millis(ms));
            if cancel.is_cancelled() {
                return Err("脚本已停止".into());
            }
        }

        // Wireless ADB can return corrupt/incomplete PNG; retry up to 2 attempts.
        let frame: Result<Vec<u8>, String> = {
            let mut result = Err(String::from("no attempt"));
            for attempt in 0..2u8 {
                if attempt > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
                let screencap = Handle::current().block_on(async {
                    tokio::time::timeout(
                        std::time::Duration::from_millis(opts.screencap_timeout_ms),
                        screencap_impl(&bridge, &device),
                    )
                    .await
                    .unwrap_or_else(|_| Err(String::from("screencap timed out")))
                });
                match screencap {
                    Err(e) => result = Err(e),
                    Ok(png) => match png_to_jpeg(&png, opts.quality, opts.max_width) {
                        Ok(jpeg) => {
                            result = Ok(jpeg);
                            break;
                        }
                        Err(e) => result = Err(e),
                    },
                }
            }
            result
        };
        let jpeg = match frame {
            Ok(jpeg) => jpeg,
            Err(e) => {
                let _ = app.emit(
                    "script-log",
                    serde_json::json!({
                        "id": run_id.clone(),
                        "line": format!("[capture_burst] frame {} skipped: {}", j + 1, e),
                        "stream": "stderr"
                    }),
                );
                continue;
            }
        };
        let filename = format!("{}{}_{}_{}.jpg", safe_serial, safe_label, ts, j + 1);
        let path = dir.join(&filename);
        std::fs::write(&path, &jpeg)
            .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;
        paths.push(Dynamic::from(path.to_string_lossy().to_string()));
    }

    Ok(paths)
}

/// Replace filename-illegal characters in a script-supplied label while
/// preserving Unicode. No truncation here — callers that need a length
/// cap apply their own, so existing `capture_burst` filenames stay
/// byte-identical. `screenshot_save` uses this too; previously a label
/// like `../../foo` could escape the screenshots directory.
fn safe_label_chars(label: &str) -> String {
    label
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | ' ') {
                '_'
            } else {
                c
            }
        })
        .collect()
}

pub fn register(engine: &mut Engine) {
    // ── screenshot_save(label) → path ───────────────────────────────────
    engine.register_fn(
        "screenshot_save",
        |label: &str| -> Result<String, Box<rhai::EvalAltResult>> {
            let run = runtime::current();
            let bridge = run.app.state::<AdbState>();
            let bytes = runtime::block(
                &run,
                runtime::SCREENCAP_TIMEOUT,
                screencap_impl(&bridge, &run.device),
            )?;
            let dir = std::path::Path::new(&run.scripts_dir).join("screenshots");
            std::fs::create_dir_all(&dir)
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;
            let filename = format!(
                "{}_{}.png",
                safe_label_chars(label),
                chrono::Local::now().format("%Y%m%d_%H%M%S%3f")
            );
            let path = dir.join(&filename);
            std::fs::write(&path, &bytes)
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;
            Ok(path.to_string_lossy().to_string())
        },
    );

    // ── capture_burst(label) → [paths] — defaults ───────────────────────
    engine.register_fn(
        "capture_burst",
        |label: &str| -> Result<rhai::Array, Box<rhai::EvalAltResult>> {
            capture_burst_impl(label, BurstOptions::default())
        },
    );

    // ── capture_burst(label, options) → [paths] ─────────────────────────
    engine.register_fn(
        "capture_burst",
        |label: &str, options: Dynamic| -> Result<rhai::Array, Box<rhai::EvalAltResult>> {
            let map = options
                .try_cast::<Map>()
                .ok_or_else(|| -> Box<rhai::EvalAltResult> {
                    "capture_burst: options must be a map".into()
                })?;
            let opts = BurstOptions::from_map(&map)?;
            capture_burst_impl(label, opts)
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::mock_adb::{AdbCall, MockAdb};

    #[tokio::test]
    async fn screencap_impl_delegates_to_bridge() {
        let mock = Arc::new(MockAdb::new());
        let bridge: Arc<dyn AdbBridge> = mock.clone();
        let bytes = screencap_impl(&bridge, "emu-5554")
            .await
            .expect("screencap_impl should be Ok");
        // MockAdb::screencap_png returns the PNG magic bytes (89 50 4E 47 ...).
        assert_eq!(&bytes[..4], b"\x89PNG");
        assert_eq!(
            mock.calls(),
            vec![AdbCall::ScreencapPng {
                device: "emu-5554".to_string(),
            }]
        );
    }

    #[test]
    fn burst_options_defaults_match_previous_hard_coded_behaviour() {
        let d = BurstOptions::default();
        assert_eq!(d.count, 3);
        assert_eq!(d.quality, 50);
        assert_eq!(d.max_width, 0, "0 keeps the source resolution");
        assert_eq!(d.screencap_timeout_ms, 3_000);
        assert_eq!(d.min_interval_ms, 100);
        assert_eq!(d.max_interval_ms, 250);
    }

    #[test]
    fn burst_options_rejects_out_of_range_and_wrong_types() {
        for bad_count in [0, 21, 999] {
            let mut m = Map::new();
            m.insert("count".into(), Dynamic::from(bad_count as i64));
            assert!(BurstOptions::from_map(&m).is_err(), "count={bad_count}");
        }
        let mut float = Map::new();
        float.insert("quality".into(), Dynamic::from(0.8_f64));
        assert!(BurstOptions::from_map(&float).is_err());

        let mut bad_quality = Map::new();
        bad_quality.insert("quality".into(), Dynamic::from(0_i64));
        assert!(BurstOptions::from_map(&bad_quality).is_err());
    }

    #[test]
    fn burst_options_accepts_partial_map_and_checks_interval_order() {
        let mut m = Map::new();
        m.insert("count".into(), Dynamic::from(2_i64));
        m.insert("quality".into(), Dynamic::from(80_i64));
        m.insert("max_width".into(), Dynamic::from(480_i64));
        let o = BurstOptions::from_map(&m).expect("valid options");
        assert_eq!(o.count, 2);
        assert_eq!(o.quality, 80);
        assert_eq!(o.max_width, 480);
        assert_eq!(o.min_interval_ms, 100, "unset fields keep defaults");

        let mut reversed = Map::new();
        reversed.insert("min_interval_ms".into(), Dynamic::from(500_i64));
        reversed.insert("max_interval_ms".into(), Dynamic::from(100_i64));
        assert!(BurstOptions::from_map(&reversed).is_err());
    }
}
