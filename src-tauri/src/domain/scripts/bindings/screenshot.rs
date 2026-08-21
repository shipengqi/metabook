//! Screenshot bindings — single-frame save and burst-capture-with-OSS.
//!
//! Bindings registered here:
//! - `screenshot_save(label)` → path
//! - `capture_burst(label, task_name)` → [path, …]
//!
//! `capture_burst` is the biggest single binding in the whole engine
//! (~100 lines of composition logic): it captures COUNT=3 frames with
//! random 100–250ms intervals, saves each as JPEG locally, and
//! asynchronously uploads them to OSS if `configs/oss.json` is present.
//! Wireless-ADB frames sometimes come back corrupt, so it retries each
//! frame up to 2 times with a 3-second per-attempt timeout.

use std::sync::Arc;

use rhai::Engine;
use tauri::{Emitter, Manager};
use tokio::runtime::Handle;

use crate::domain::adb::{AdbBridge, AdbState};
use crate::domain::scripts::engine::with_run_ctx;
use crate::domain::scripts::oss::{oss_put, png_to_jpeg, OssConfig};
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

pub fn register(engine: &mut Engine) {
    // ── screenshot_save(label) → path ───────────────────────────────────
    engine.register_fn(
        "screenshot_save",
        |label: &str| -> Result<String, Box<rhai::EvalAltResult>> {
            let (device, sd, app) = with_run_ctx(|ctx| {
                (ctx.device.clone(), ctx.scripts_dir.clone(), ctx.app.clone())
            });
            let bridge = app.state::<AdbState>();
            let bytes = Handle::current()
                .block_on(screencap_impl(&bridge, &device))
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let dir = std::path::Path::new(&sd).join("screenshots");
            std::fs::create_dir_all(&dir)
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;
            let filename = format!(
                "{}_{}.png",
                label,
                chrono::Local::now().format("%Y%m%d_%H%M%S%3f")
            );
            let path = dir.join(&filename);
            std::fs::write(&path, &bytes)
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;
            Ok(path.to_string_lossy().to_string())
        },
    );

    // ── capture_burst(label, task_name) → [paths] ───────────────────────
    // Matches Python: dev.capture_burst(label=label, oss=oss, task_name=task_name)
    engine.register_fn(
        "capture_burst",
        |label: &str, task_name: &str| -> Result<rhai::Array, Box<rhai::EvalAltResult>> {
            const COUNT: usize = 3;
            const JPEG_QUALITY: u8 = 50;
            const MAX_WIDTH: u32 = 480;

            let (app, device, sd) = with_run_ctx(|ctx| {
                (ctx.app.clone(), ctx.device.clone(), ctx.scripts_dir.clone())
            });
            // PR-11a: `AdbState` fetched once per capture_burst call;
            // each retry uses this same handle. `Arc<dyn AdbBridge>`
            // is cheap to clone, cheaper still to reference.
            let bridge_state = app.state::<AdbState>();
            let bridge: Arc<dyn AdbBridge> = bridge_state.inner().clone();

            let dir = std::path::Path::new(&sd).join("screenshots");
            std::fs::create_dir_all(&dir)
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;

            let safe_serial = device.replace([':', '.'], "_");
            let ts = chrono::Local::now().format("%Y%m%d_%H%M%S%3f").to_string();
            let safe_label = if label.is_empty() {
                String::new()
            } else {
                format!(
                    "_{}",
                    label[..label.len().min(20)].replace(['/', ' '], "_")
                )
            };

            let oss_cfg = OssConfig::load(&sd).ok();
            let task_name = task_name.to_string();
            let label = label.to_string();

            let mut paths: rhai::Array = Vec::new();

            for j in 0..COUNT {
                if j > 0 {
                    let ms = 100 + (rand_f64() * 150.0) as u64;
                    std::thread::sleep(std::time::Duration::from_millis(ms));
                }

                // Wireless ADB can return corrupt/incomplete PNG; retry up to 2 attempts.
                let frame: Result<(Vec<u8>, Vec<u8>), String> = {
                    let mut result = Err(String::from("no attempt"));
                    for attempt in 0..2u8 {
                        if attempt > 0 {
                            std::thread::sleep(std::time::Duration::from_millis(200));
                        }
                        // 3-second timeout per attempt — wireless ADB can stall much longer.
                        let screencap = Handle::current().block_on(async {
                            tokio::time::timeout(
                                std::time::Duration::from_secs(3),
                                screencap_impl(&bridge, &device),
                            )
                            .await
                            .unwrap_or_else(|_| Err(String::from("screencap timed out")))
                        });
                        match screencap {
                            Err(e) => {
                                result = Err(e);
                            }
                            Ok(png) => match png_to_jpeg(&png, JPEG_QUALITY, 0) {
                                Ok(j) => {
                                    result = Ok((png, j));
                                    break;
                                }
                                Err(e) => {
                                    result = Err(e);
                                }
                            },
                        }
                    }
                    result
                };
                let (png, jpeg) = match frame {
                    Ok(pair) => pair,
                    Err(e) => {
                        let _ = app.emit(
                            "script-log",
                            serde_json::json!({
                                "id": format!("{}{}", safe_serial, safe_label),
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
                paths.push(rhai::Dynamic::from(path.to_string_lossy().to_string()));

                // Upload to OSS asynchronously (best-effort).
                if let Some(ref cfg) = oss_cfg {
                    let step = if label.is_empty() {
                        format!("{}", j + 1)
                    } else {
                        format!("{}_{}", label, j + 1)
                    };
                    let oss_key = format!("{}/{}/{}_{}.jpg", task_name, safe_serial, step, ts);
                    let upload_jpeg = png_to_jpeg(&png, JPEG_QUALITY, MAX_WIDTH)
                        .unwrap_or(jpeg.clone());
                    let access_key_id = cfg.access_key_id.clone();
                    let access_key_secret = cfg.access_key_secret.clone();
                    let bucket_name = cfg.bucket_name.clone();
                    let endpoint = cfg.endpoint.clone();
                    let app3 = app.clone();
                    let run_id_log = format!("{}{}", safe_serial, safe_label);
                    let local_path = path.clone();
                    tokio::task::spawn_blocking(move || {
                        let cfg = OssConfig {
                            access_key_id,
                            access_key_secret,
                            bucket_name,
                            endpoint,
                        };
                        if let Err(e) = oss_put(&cfg, &oss_key, upload_jpeg, "image/jpeg") {
                            let _ = app3.emit(
                                "script-log",
                                serde_json::json!({
                                    "id": run_id_log,
                                    "line": format!("[oss] 上传失败: {}", e),
                                    "stream": "stderr"
                                }),
                            );
                        } else {
                            let _ = std::fs::remove_file(&local_path);
                        }
                    });
                }
            }

            Ok(paths)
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
}
