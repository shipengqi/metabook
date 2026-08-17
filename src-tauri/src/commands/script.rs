use tauri::{State, Manager, Emitter};
use std::sync::Arc;
use crate::{ControlState, ScrcpyState, ScriptState};
use crate::scrcpy::control_msg::ScrcpyControlMsg;
use tokio::time::Duration;
use super::{get_binary_path, create_command};
use crate::commands::mirror::ensure_control_alive_with_app;
use crate::commands::input::{send_hid_tap, send_hid_swipe, get_control_tx, send_text, send_key};
use crate::commands::adb::screencap_device;

// ─── Rhai per-run context (§2.3) ──────────────────────────────────────────────
//
// The Rhai engine is now built once at startup and shared as Arc<Engine>.
// Every register_fn closure and every engine hook needs to access the
// current script run's device/scripts_dir/cancel/etc., but they can't
// capture these values (the engine is shared across all runs).
//
// Solution: a thread-local pointer to the current RunContext. Before
// entering `engine.eval(...)` we set the thread-local; on exit we clear it.
// Any Rhai binding invoked during that eval reads via `with_run_ctx(...)`.
//
// This works because `spawn_blocking` gives us a dedicated thread for the
// duration of one script run — the thread-local is never observed by
// concurrent runs.

pub struct RunContext {
    pub app: tauri::AppHandle,
    pub device: String,
    pub scripts_dir: String,
    pub run_id: String,
    pub cancel: tokio_util::sync::CancellationToken,
}

thread_local! {
    static RUN_CTX: std::cell::RefCell<Option<Arc<RunContext>>> = const { std::cell::RefCell::new(None) };
}

/// Guard that sets the thread-local RunContext on construction and clears
/// it on drop. Handles panics correctly — even if the Rhai eval panics or
/// unwinds, the drop clears the pointer so the next task on this pooled
/// blocking thread sees a clean slate.
pub struct RunCtxGuard;

impl RunCtxGuard {
    pub fn enter(ctx: Arc<RunContext>) -> Self {
        RUN_CTX.with(|c| *c.borrow_mut() = Some(ctx));
        Self
    }
}

impl Drop for RunCtxGuard {
    fn drop(&mut self) {
        RUN_CTX.with(|c| *c.borrow_mut() = None);
    }
}

/// Access the current run's context. Panics if called outside of a Rhai
/// script eval — that would be a programmer error (nothing else calls
/// these bindings).
fn with_run_ctx<R>(f: impl FnOnce(&RunContext) -> R) -> R {
    RUN_CTX.with(|c| {
        let borrowed = c.borrow();
        let ctx = borrowed.as_ref().expect(
            "RunContext accessed outside of a Rhai script run — this is a bug"
        );
        f(ctx.as_ref())
    })
}
#[tauri::command]
pub async fn check_runtime() -> Result<String, String> {
    Ok("Rhai built-in".to_string())
}

/// List .rhai files in the scripts directory, recursing into subdirectories.
/// Skips lib/, __pycache__, configs/, and hidden directories.
/// Returns paths relative to scripts_dir, e.g. "dy/full_comment.rhai".
#[tauri::command]
pub async fn list_scripts(scripts_dir: String) -> Result<Vec<String>, String> {
    let root = std::path::Path::new(&scripts_dir);
    if !root.exists() {
        std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
        return Ok(vec![]);
    }
    let mut scripts = vec![];
    collect_scripts(root, root, &mut scripts);
    scripts.sort();
    Ok(scripts)
}

fn collect_scripts(root: &std::path::Path, dir: &std::path::Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let dir_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if dir_name == "lib" || dir_name == "configs" || dir_name.starts_with('.') || dir_name == "__pycache__" {
                continue;
            }
            collect_scripts(root, &path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rhai") {
            if let Ok(rel) = path.strip_prefix(root) {
                if let Some(s) = rel.to_str() {
                    out.push(s.replace('\\', "/"));
                }
            }
        }
    }
}

// ─── Aliyun OSS upload ────────────────────────────────────────────────────────

struct OssConfig {
    access_key_id: String,
    access_key_secret: String,
    bucket_name: String,
    endpoint: String,
}

fn load_oss_config(scripts_dir: &str) -> Result<OssConfig, String> {
    let path = std::path::Path::new(scripts_dir).join("configs").join("oss.json");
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

/// Upload raw bytes to Aliyun OSS using HMAC-SHA1 auth.
/// key = object key, e.g. "task/device/step_20240101_120000.jpg"
fn oss_put(cfg: &OssConfig, key: &str, data: Vec<u8>, content_type: &str) -> Result<(), String> {
    use hmac::{Hmac, Mac, KeyInit};
    use sha1::Sha1;
    use base64::{Engine, engine::general_purpose::STANDARD};

    let date = chrono::Utc::now().format("%a, %d %b %Y %H:%M:%S GMT").to_string();
    let string_to_sign = format!(
        "PUT\n\n{}\n{}\n/{}/{}",
        content_type, date, cfg.bucket_name, key
    );

    let mut mac = Hmac::<Sha1>::new_from_slice(cfg.access_key_secret.as_bytes())
        .map_err(|e| e.to_string())?;
    mac.update(string_to_sign.as_bytes());
    let sig = STANDARD.encode(mac.finalize().into_bytes());

    // Strip scheme from endpoint to build host, e.g. "oss-cn-beijing.aliyuncs.com"
    let host_part = cfg.endpoint.trim_start_matches("https://").trim_start_matches("http://");
    let url = format!("https://{}.{}/{}", cfg.bucket_name, host_part, key);

    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client.put(&url)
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

/// Encode raw PNG bytes → JPEG at the given quality (0–100), optionally downscaling to max_width.
fn png_to_jpeg(png: &[u8], quality: u8, max_width: u32) -> Result<Vec<u8>, String> {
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

    let mut buf = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality);
    encoder.encode_image(&img).map_err(|e| format!("JPEG encode failed: {}", e))?;
    Ok(buf)
}

/// Load configs/ui_coords.json and resolve a coord key for the given device.
fn resolve_coord(scripts_dir: &str, app: &tauri::AppHandle, device: &str, key: &str) -> Result<(i64, i64), String> {
    let coords_path = std::path::Path::new(scripts_dir).join("configs").join("ui_coords.json");
    let coords_str = std::fs::read_to_string(&coords_path)
        .map_err(|e| format!("Cannot read configs/ui_coords.json: {}", e))?;
    let coords: serde_json::Value = serde_json::from_str(&coords_str)
        .map_err(|e| format!("Invalid configs/ui_coords.json: {}", e))?;

    // Get screen size
    let control_state = app.state::<ControlState>();
    let (w, h) = {
        let sockets = control_state.sockets.lock();
        if let Some(sock) = sockets.get(device) {
            (sock.width as f64, sock.height as f64)
        } else {
            (1080.0, 2400.0) // fallback
        }
    };

    // Resolve model + resolution
    let adb_path = get_binary_path("adb", None);
    let model = std::process::Command::new(&adb_path)
        .args(["-s", device, "shell", "getprop", "ro.product.model"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let resolution = format!("{}x{}", w as u32, h as u32);

    let section = coords.get(&model)
        .or_else(|| coords.get(&resolution))
        .or_else(|| coords.get("default"))
        .ok_or_else(|| format!("No coord section found for device {}", device))?;

    let entry = section.get(key)
        .or_else(|| coords["default"].get(key))
        .ok_or_else(|| format!("Coord key '{}' not found", key))?;

    let rx = entry[0].as_f64().ok_or("coord rx not a number")?;
    let ry = entry[1].as_f64().ok_or("coord ry not a number")?;
    Ok(((w * rx) as i64, (h * ry) as i64))
}

/// Build the Rhai engine. Called ONCE at app startup — the resulting
/// engine is registered as a shared `Arc<Engine>` via `RhaiEngineState`
/// and reused for every script run.
///
/// All bindings and hooks read per-run state (device, cancel, run_id, …)
/// from the thread-local RunContext, so the engine itself carries none.
pub fn build_rhai_engine() -> rhai::Engine {
    use rhai::{Engine, Dynamic};
    use tokio::runtime::Handle;

    let mut engine = Engine::new();

    // Cancellation + logging hooks read per-run state from the thread-local
    // RunContext (see §2.3). They no longer capture app/run_id/cancel,
    // which lets us share this Engine across all script runs.

    // Cancellation check on every Rhai op (≈every instruction).
    engine.on_progress(|_ops| {
        with_run_ctx(|ctx| {
            if ctx.cancel.is_cancelled() {
                Some(Dynamic::from("脚本已停止"))
            } else {
                None
            }
        })
    });

    // print / debug → script-log event
    engine.on_print(|msg| {
        with_run_ctx(|ctx| {
            let _ = ctx.app.emit("script-log", serde_json::json!({
                "id": ctx.run_id, "line": msg, "stream": "stdout"
            }));
        });
    });
    engine.on_debug(|msg, _, _| {
        with_run_ctx(|ctx| {
            let _ = ctx.app.emit("script-log", serde_json::json!({
                "id": ctx.run_id, "line": msg, "stream": "stdout"
            }));
        });
    });

    // ── device_serial() ──────────────────────────────────────────────────────
    engine.register_fn("device_serial", || -> String {
        with_run_ctx(|ctx| ctx.device.clone())
    });

    // ── scripts_dir() ─────────────────────────────────────────────────────────
    engine.register_fn("scripts_dir", || -> String {
        with_run_ctx(|ctx| ctx.scripts_dir.clone())
    });

    // ── sleep(seconds: float) ─────────────────────────────────────────────────
    engine.register_fn("sleep", |secs: f64| -> Result<(), Box<rhai::EvalAltResult>> {
        let cancel = with_run_ctx(|ctx| ctx.cancel.clone());
        let end = std::time::Instant::now() + std::time::Duration::from_secs_f64(secs.max(0.0));
        let interval = std::time::Duration::from_millis(100);
        while std::time::Instant::now() < end {
            if cancel.is_cancelled() {
                return Err("脚本已停止".into());
            }
            let remaining = end.saturating_duration_since(std::time::Instant::now());
            std::thread::sleep(interval.min(remaining));
        }
        Ok(())
    });

    // ── rand_float() -> float  [0.0, 1.0) ────────────────────────────────────
    engine.register_fn("rand_float", rand_f64);

    // ── tap(x, y) ─────────────────────────────────────────────────────────────
    {
        engine.register_fn("tap", move |x: i64, y: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            let (app, device) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone()));
            Handle::current().block_on(async move {
                ensure_control_alive_with_app(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_tap(&state, &device, x as i32, y as i32).await
            }).map_err(|e| e.into())
        });
    }

    // ── tap([x, y]) — accepts coord() array ───────────────────────────────────
    {
        engine.register_fn("tap", move |arr: rhai::Array| -> Result<(), Box<rhai::EvalAltResult>> {
            let x = arr.get(0).and_then(|v| v.as_int().ok()).ok_or("tap: array must be [x, y]")
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let y = arr.get(1).and_then(|v| v.as_int().ok()).ok_or("tap: array must be [x, y]")
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let (app, device) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone()));
            Handle::current().block_on(async move {
                ensure_control_alive_with_app(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_tap(&state, &device, x as i32, y as i32).await
            }).map_err(|e| e.into())
        });
    }

    // ── human_tap(x, y) ───────────────────────────────────────────────────────
    {
        engine.register_fn("human_tap", move |x: i64, y: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            let (app, device) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone()));
            Handle::current().block_on(async move {
                ensure_control_alive_with_app(&app, &device).await?;
                let state = app.state::<ControlState>();
                let jx = (rand_f64() * 6.0 - 3.0) as i32;
                let jy = (rand_f64() * 6.0 - 3.0) as i32;
                send_hid_tap(&state, &device, x as i32 + jx, y as i32 + jy).await
            }).map_err(|e| e.into())
        });
    }

    // ── human_tap([x, y]) ─────────────────────────────────────────────────────
    {
        engine.register_fn("human_tap", move |arr: rhai::Array| -> Result<(), Box<rhai::EvalAltResult>> {
            let x = arr.get(0).and_then(|v| v.as_int().ok()).ok_or("human_tap: array must be [x, y]")
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let y = arr.get(1).and_then(|v| v.as_int().ok()).ok_or("human_tap: array must be [x, y]")
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let (app, device) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone()));
            Handle::current().block_on(async move {
                ensure_control_alive_with_app(&app, &device).await?;
                let state = app.state::<ControlState>();
                let jx = (rand_f64() * 6.0 - 3.0) as i32;
                let jy = (rand_f64() * 6.0 - 3.0) as i32;
                send_hid_tap(&state, &device, x as i32 + jx, y as i32 + jy).await
            }).map_err(|e| e.into())
        });
    }

    // ── tap(coord_key: string) ────────────────────────────────────────────────
    {
        engine.register_fn("tap", move |key: &str| -> Result<(), Box<rhai::EvalAltResult>> {
            let (app, device, sd) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone(), ctx.scripts_dir.clone()));
            let (x, y) = resolve_coord(&sd, &app, &device, key).map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            Handle::current().block_on(async move {
                ensure_control_alive_with_app(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_tap(&state, &device, x as i32, y as i32).await
            }).map_err(|e| e.into())
        });
    }

    // ── coord(key) -> array [x, y] ────────────────────────────────────────────
    engine.register_fn("coord", |key: &str| -> Result<rhai::Array, Box<rhai::EvalAltResult>> {
        let (x, y) = with_run_ctx(|ctx| resolve_coord(&ctx.scripts_dir, &ctx.app, &ctx.device, key))
            .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
        Ok(vec![Dynamic::from(x), Dynamic::from(y)])
    });

    // ── swipe(x1, y1, x2, y2) / swipe(x1, y1, x2, y2, ms) ───────────────────
    {
        engine.register_fn("swipe", move |x1: i64, y1: i64, x2: i64, y2: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            let (app, device) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone()));
            Handle::current().block_on(async move {
                ensure_control_alive_with_app(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_swipe(&state, &device, x1 as i32, y1 as i32, x2 as i32, y2 as i32, 300).await
            }).map_err(|e| e.into())
        });
    }
    {
        engine.register_fn("swipe", move |x1: i64, y1: i64, x2: i64, y2: i64, ms: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            let (app, device) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone()));
            Handle::current().block_on(async move {
                ensure_control_alive_with_app(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_swipe(&state, &device, x1 as i32, y1 as i32, x2 as i32, y2 as i32, ms as u32).await
            }).map_err(|e| e.into())
        });
    }

    // ── swipe(from_key, to_key) / swipe(from_key, to_key, ms) ────────────────
    {
        engine.register_fn("swipe", move |from_key: &str, to_key: &str| -> Result<(), Box<rhai::EvalAltResult>> {
            let (app, device, sd) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone(), ctx.scripts_dir.clone()));
            let (x1, y1) = resolve_coord(&sd, &app, &device, from_key).map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let (x2, y2) = resolve_coord(&sd, &app, &device, to_key).map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            Handle::current().block_on(async move {
                ensure_control_alive_with_app(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_swipe(&state, &device, x1 as i32, y1 as i32, x2 as i32, y2 as i32, 300).await
            }).map_err(|e| e.into())
        });
    }
    {
        engine.register_fn("swipe", move |from_key: &str, to_key: &str, ms: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            let (app, device, sd) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone(), ctx.scripts_dir.clone()));
            let (x1, y1) = resolve_coord(&sd, &app, &device, from_key).map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let (x2, y2) = resolve_coord(&sd, &app, &device, to_key).map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            Handle::current().block_on(async move {
                ensure_control_alive_with_app(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_swipe(&state, &device, x1 as i32, y1 as i32, x2 as i32, y2 as i32, ms as u32).await
            }).map_err(|e| e.into())
        });
    }

    // ── swipe([x1,y1], [x2,y2]) / swipe([x1,y1], [x2,y2], ms) — coord() arrays ─
    {
        engine.register_fn("swipe", move |a1: rhai::Array, a2: rhai::Array| -> Result<(), Box<rhai::EvalAltResult>> {
            let x1 = a1.get(0).and_then(|v| v.as_int().ok()).ok_or("swipe: from must be [x, y]").map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let y1 = a1.get(1).and_then(|v| v.as_int().ok()).ok_or("swipe: from must be [x, y]").map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let x2 = a2.get(0).and_then(|v| v.as_int().ok()).ok_or("swipe: to must be [x, y]").map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let y2 = a2.get(1).and_then(|v| v.as_int().ok()).ok_or("swipe: to must be [x, y]").map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let (app, device) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone()));
            Handle::current().block_on(async move {
                ensure_control_alive_with_app(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_swipe(&state, &device, x1 as i32, y1 as i32, x2 as i32, y2 as i32, 300).await
            }).map_err(|e| e.into())
        });
    }
    {
        engine.register_fn("swipe", move |a1: rhai::Array, a2: rhai::Array, ms: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            let x1 = a1.get(0).and_then(|v| v.as_int().ok()).ok_or("swipe: from must be [x, y]").map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let y1 = a1.get(1).and_then(|v| v.as_int().ok()).ok_or("swipe: from must be [x, y]").map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let x2 = a2.get(0).and_then(|v| v.as_int().ok()).ok_or("swipe: to must be [x, y]").map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let y2 = a2.get(1).and_then(|v| v.as_int().ok()).ok_or("swipe: to must be [x, y]").map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let (app, device) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone()));
            Handle::current().block_on(async move {
                ensure_control_alive_with_app(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_swipe(&state, &device, x1 as i32, y1 as i32, x2 as i32, y2 as i32, ms as u32).await
            }).map_err(|e| e.into())
        });
    }

    // ── scroll helpers ────────────────────────────────────────────────────────
    {
        engine.register_fn("scroll_down", move |dist: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            let (app, device) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone()));
            let (cx, cy) = {
                let state = app.state::<ControlState>();
                let sockets = state.sockets.lock();
                sockets.get(&device).map(|s| (s.width as i32 / 2, s.height as i32 / 2)).unwrap_or((540, 1200))
            };
            Handle::current().block_on(async move {
                ensure_control_alive_with_app(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_swipe(&state, &device, cx, cy, cx, cy - dist as i32, 400).await
            }).map_err(|e| e.into())
        });
    }
    {
        engine.register_fn("scroll_up", move |dist: i64| -> Result<(), Box<rhai::EvalAltResult>> {
            let (app, device) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone()));
            let (cx, cy) = {
                let state = app.state::<ControlState>();
                let sockets = state.sockets.lock();
                sockets.get(&device).map(|s| (s.width as i32 / 2, s.height as i32 / 2)).unwrap_or((540, 1200))
            };
            Handle::current().block_on(async move {
                ensure_control_alive_with_app(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_hid_swipe(&state, &device, cx, cy, cx, cy + dist as i32, 400).await
            }).map_err(|e| e.into())
        });
    }

    // ── type_text(s) ──────────────────────────────────────────────────────────
    {
        engine.register_fn("type_text", move |text: String| -> Result<(), Box<rhai::EvalAltResult>> {
            let (app, device) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone()));
            Handle::current().block_on(async move {
                ensure_control_alive_with_app(&app, &device).await?;
                let is_ascii = text.is_ascii();
                let state = app.state::<ControlState>();
                if is_ascii {
                    send_text(state, device, text).await
                } else {
                    // Non-ASCII: set clipboard with paste:true so the scrcpy server
                    // calls performContextMenuAction(paste) via InputConnection.
                    // This bypasses HID Ctrl+V which T9/九宫格 IMEs intercept.
                    let (tx, _, _) = get_control_tx(&state, &device)?;
                    tx.send(ScrcpyControlMsg::SetClipboard { sequence: 0, paste: true, text })
                        .map_err(|e| e.to_string())?;
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    Ok(())
                }
            }).map_err(|e| e.into())
        });
    }

    // ── clear_and_type(s) ─────────────────────────────────────────────────────
    {
        engine.register_fn("clear_and_type", move |text: String| -> Result<(), Box<rhai::EvalAltResult>> {
            let (app, device) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone()));
            Handle::current().block_on(async move {
                ensure_control_alive_with_app(&app, &device).await?;
                let state = app.state::<ControlState>();
                // Ctrl+A
                use crate::scrcpy::constant::HID_ID_KEYBOARD;
                let (tx, _, _) = get_control_tx(&state, &device)?;
                let mut report = [0u8; 8];
                report[0] = 0x01; // LCtrl
                report[2] = 0x04; // A
                tx.send(ScrcpyControlMsg::UhidInput { id: HID_ID_KEYBOARD, data: report.to_vec() })
                    .map_err(|e| e.to_string())?;
                tokio::time::sleep(Duration::from_millis(50)).await;
                let (tx2, _, _) = get_control_tx(&state, &device)?;
                tx2.send(ScrcpyControlMsg::UhidInput { id: HID_ID_KEYBOARD, data: vec![0u8; 8] })
                    .map_err(|e| e.to_string())?;
                tokio::time::sleep(Duration::from_millis(50)).await;
                // Backspace
                let (tx3, _, _) = get_control_tx(&state, &device)?;
                let mut del = [0u8; 8];
                del[2] = 0x2a; // Backspace
                tx3.send(ScrcpyControlMsg::UhidInput { id: HID_ID_KEYBOARD, data: del.to_vec() })
                    .map_err(|e| e.to_string())?;
                tokio::time::sleep(Duration::from_millis(50)).await;
                let (tx4, _, _) = get_control_tx(&state, &device)?;
                tx4.send(ScrcpyControlMsg::UhidInput { id: HID_ID_KEYBOARD, data: vec![0u8; 8] })
                    .map_err(|e| e.to_string())?;
                tokio::time::sleep(Duration::from_millis(50)).await;
                // Now type the text
                let is_ascii = text.is_ascii();
                if is_ascii {
                    send_text(state, device, text).await
                } else {
                    let (tx5, _, _) = get_control_tx(&state, &device)?;
                    tx5.send(ScrcpyControlMsg::SetClipboard { sequence: 0, paste: true, text })
                        .map_err(|e| e.to_string())?;
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    Ok(())
                }
            }).map_err(|e| e.into())
        });
    }

    // ── press(key) ────────────────────────────────────────────────────────────
    {
        engine.register_fn("press", move |key: &str| -> Result<(), Box<rhai::EvalAltResult>> {
            let (app, device) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone())); let key = key.to_string();
            Handle::current().block_on(async move {
                ensure_control_alive_with_app(&app, &device).await?;
                let state = app.state::<ControlState>();
                send_key(state, device, key).await
            }).map_err(|e| e.into())
        });
    }

    // ── start_app(package) ────────────────────────────────────────────────────
    engine.register_fn("start_app", |package: &str| -> Result<(), Box<rhai::EvalAltResult>> {
        let device = with_run_ctx(|ctx| ctx.device.clone());
        let adb_path = get_binary_path("adb", None);
        let cmd = format!("monkey -p {} -c android.intent.category.LAUNCHER 1", package);
        std::process::Command::new(&adb_path)
            .args(["-s", &device, "shell", &cmd])
            .output()
            .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;
        Ok(())
    });

    // ── shell(cmd) -> string ──────────────────────────────────────────────────
    engine.register_fn("shell", |cmd: &str| -> Result<String, Box<rhai::EvalAltResult>> {
        let device = with_run_ctx(|ctx| ctx.device.clone());
        let adb_path = get_binary_path("adb", None);
        let out = std::process::Command::new(&adb_path)
            .args(["-s", &device, "shell", cmd])
            .output()
            .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    });

    // ── screen_size() -> array [w, h] ─────────────────────────────────────────
    engine.register_fn("screen_size", || -> rhai::Array {
        with_run_ctx(|ctx| {
            let state = ctx.app.state::<ControlState>();
            let sockets = state.sockets.lock();
            let (w, h) = sockets.get(&ctx.device).map(|s| (s.width as i64, s.height as i64)).unwrap_or((1080, 2400));
            vec![Dynamic::from(w), Dynamic::from(h)]
        })
    });

    // ── load_json(path) -> Map ────────────────────────────────────────────────
    engine.register_fn("load_json", |path: &str| -> Result<rhai::Dynamic, Box<rhai::EvalAltResult>> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| -> Box<rhai::EvalAltResult> { format!("load_json: cannot read '{}': {}", path, e).into() })?;
        let json: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| -> Box<rhai::EvalAltResult> { format!("load_json: invalid JSON in '{}': {}", path, e).into() })?;
        Ok(json_to_rhai(&json))
    });

    // ── screenshot_save(label) ────────────────────────────────────────────────
    engine.register_fn("screenshot_save", |label: &str| -> Result<String, Box<rhai::EvalAltResult>> {
        let (device, sd) = with_run_ctx(|ctx| (ctx.device.clone(), ctx.scripts_dir.clone()));
        let bytes = Handle::current().block_on(screencap_device(device, None))
            .map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
        let dir = std::path::Path::new(&sd).join("screenshots");
        std::fs::create_dir_all(&dir).map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;
        let filename = format!("{}_{}.png", label, chrono::Local::now().format("%Y%m%d_%H%M%S%3f"));
        let path = dir.join(&filename);
        std::fs::write(&path, &bytes).map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;
        Ok(path.to_string_lossy().to_string())
    });

    // ── capture_burst(label, task_name) ──────────────────────────────────────
    // Takes `count` screenshots (default 3) with random 100-250ms intervals,
    // saves as JPEG locally, and asynchronously uploads each frame to OSS.
    // Signature: capture_burst(label, task_name)
    // Matches Python: dev.capture_burst(label=label, oss=oss, task_name=task_name)
    engine.register_fn("capture_burst", |label: &str, task_name: &str| -> Result<rhai::Array, Box<rhai::EvalAltResult>> {
        const COUNT: usize = 3;
        const JPEG_QUALITY: u8 = 50;
        const MAX_WIDTH: u32 = 480;

        let (app, device, sd) = with_run_ctx(|ctx| (ctx.app.clone(), ctx.device.clone(), ctx.scripts_dir.clone()));

        let dir = std::path::Path::new(&sd).join("screenshots");
        std::fs::create_dir_all(&dir)
            .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;

        let safe_serial = device.replace(':', "_").replace('.', "_");
        let ts = chrono::Local::now().format("%Y%m%d_%H%M%S%3f").to_string();
        let safe_label = if label.is_empty() {
            String::new()
        } else {
            format!("_{}", &label[..label.len().min(20)].replace('/', "_").replace(' ', "_"))
        };

        let oss_cfg = load_oss_config(&sd).ok();
        let task_name = task_name.to_string();
        let label = label.to_string();

        let mut paths: rhai::Array = Vec::new();

        for j in 0..COUNT {
            if j > 0 {
                let ms = 100 + (rand_f64() * 150.0) as u64;
                std::thread::sleep(std::time::Duration::from_millis(ms));
            }

            // Wireless ADB can return corrupt/incomplete PNG; retry up to 3 times.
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
                            screencap_device(device.clone(), None),
                        ).await.unwrap_or_else(|_| Err(String::from("screencap timed out")))
                    });
                    match screencap {
                        Err(e) => { result = Err(e); }
                        Ok(png) => match png_to_jpeg(&png, JPEG_QUALITY, 0) {
                            Ok(j) => { result = Ok((png, j)); break; }
                            Err(e) => { result = Err(e); }
                        }
                    }
                }
                result
            };
            let (png, jpeg) = match frame {
                Ok(pair) => pair,
                Err(e) => {
                    let _ = app.emit("script-log", serde_json::json!({
                        "id": format!("{}{}", safe_serial, safe_label),
                        "line": format!("[capture_burst] frame {} skipped: {}", j + 1, e),
                        "stream": "stderr"
                    }));
                    continue;
                }
            };
            let filename = format!("{}{}_{}_{}.jpg", safe_serial, safe_label, ts, j + 1);
            let path = dir.join(&filename);
            std::fs::write(&path, &jpeg)
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;
            paths.push(rhai::Dynamic::from(path.to_string_lossy().to_string()));

            // Upload to OSS asynchronously (best-effort)
            if let Some(ref cfg) = oss_cfg {
                let step = if label.is_empty() { format!("{}", j + 1) } else { format!("{}_{}", label, j + 1) };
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
                    let cfg = OssConfig { access_key_id, access_key_secret, bucket_name, endpoint };
                    if let Err(e) = oss_put(&cfg, &oss_key, upload_jpeg, "image/jpeg") {
                        let _ = app3.emit("script-log", serde_json::json!({
                            "id": run_id_log, "line": format!("[oss] 上传失败: {}", e), "stream": "stderr"
                        }));
                    } else {
                        let _ = std::fs::remove_file(&local_path);
                    }
                });
            }
        }

        Ok(paths)
    });

    // ── http(method, url, body, headers) -> Map ───────────────────────────────
    engine.register_fn("http", |method: &str, url: &str, body: rhai::Map, headers: rhai::Map|
        -> Result<rhai::Map, Box<rhai::EvalAltResult>> {

        let client = reqwest::blocking::Client::new();
        let mut req = match method.to_uppercase().as_str() {
            "GET"    => client.get(url),
            "POST"   => client.post(url),
            "PUT"    => client.put(url),
            "DELETE" => client.delete(url),
            "PATCH"  => client.patch(url),
            other    => return Err(format!("http: unsupported method '{}'", other).into()),
        };

        for (k, v) in &headers {
            let val = v.clone().into_string()
                .map_err(|_| -> Box<rhai::EvalAltResult> { "http: header values must be strings".into() })?;
            req = req.header(k.as_str(), val);
        }

        if !body.is_empty() {
            let json_body: serde_json::Value = body.iter()
                .map(|(k, v)| (k.to_string(), rhai_to_json(v)))
                .collect();
            req = req.json(&json_body);
        }

        let resp = req.send()
            .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;
        let status = resp.status().as_u16() as i64;
        let text = resp.text()
            .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;

        let body_val = if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
            json_to_rhai(&json)
        } else {
            rhai::Dynamic::from(text)
        };

        let mut result = rhai::Map::new();
        result.insert("status".into(), rhai::Dynamic::from(status));
        result.insert("body".into(), body_val);
        Ok(result)
    });

    engine
}

fn rhai_to_json(v: &rhai::Dynamic) -> serde_json::Value {
    if let Ok(i) = v.as_int() {
        serde_json::Value::Number(i.into())
    } else if let Ok(f) = v.as_float() {
        serde_json::Number::from_f64(f)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null)
    } else if let Ok(b) = v.as_bool() {
        serde_json::Value::Bool(b)
    } else if let Ok(s) = v.clone().into_string() {
        serde_json::Value::String(s)
    } else if let Ok(arr) = v.clone().into_array() {
        serde_json::Value::Array(arr.iter().map(rhai_to_json).collect())
    } else if let Some(map) = v.clone().try_cast::<rhai::Map>() {
        serde_json::Value::Object(map.iter().map(|(k, v)| (k.to_string(), rhai_to_json(v))).collect())
    } else {
        serde_json::Value::Null
    }
}

fn json_to_rhai(v: &serde_json::Value) -> rhai::Dynamic {
    match v {
        serde_json::Value::Null    => rhai::Dynamic::UNIT,
        serde_json::Value::Bool(b) => rhai::Dynamic::from(*b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() { rhai::Dynamic::from(i) }
            else if let Some(f) = n.as_f64() { rhai::Dynamic::from(f) }
            else { rhai::Dynamic::UNIT }
        }
        serde_json::Value::String(s) => rhai::Dynamic::from(s.clone()),
        serde_json::Value::Array(arr) => {
            rhai::Dynamic::from(arr.iter().map(json_to_rhai).collect::<rhai::Array>())
        }
        serde_json::Value::Object(obj) => {
            let map: rhai::Map = obj.iter()
                .map(|(k, v)| (k.clone().into(), json_to_rhai(v)))
                .collect();
            rhai::Dynamic::from(map)
        }
    }
}

/// Fast non-crypto random float [0.0, 1.0) — user-space PRNG, no syscall.
/// Uses fastrand (Wyrand); per-thread state.
fn rand_f64() -> f64 {
    fastrand::f64()
}

/// Launch a Rhai script, running one instance per selected device concurrently.
/// Returns a run_id shared by all device tasks for this invocation.
#[tauri::command]
pub async fn run_script(
    script_state: State<'_, ScriptState>,
    script_path: String,
    devices: Vec<String>,
    scripts_dir: String,
    app_handle: tauri::AppHandle,
) -> Result<String, String> {
    let source = std::fs::read_to_string(&script_path)
        .map_err(|e| format!("Cannot read script: {}", e))?;

    let run_id = format!("{}", chrono::Local::now().format("%Y%m%d%H%M%S%3f"));
    let cancel = tokio_util::sync::CancellationToken::new();

    script_state.runs.lock().insert(run_id.clone(), cancel.clone());

    // Pull the shared Rhai engine once. Arc clones are cheap.
    let engine = app_handle.state::<crate::RhaiEngineState>().engine.clone();

    for device in devices.iter() {
        let device = device.clone();
        let source = source.clone();
        let scripts_dir = scripts_dir.clone();
        let run_id_dev = run_id.clone();
        let cancel_dev = cancel.clone();
        let app = app_handle.clone();
        let engine = engine.clone();

        // Connect control socket before running the script. Uses the shared
        // ensure_control_alive_with_app helper — idempotent (reuses an existing
        // mirror or headless socket) and avoids the disruptive `adb forward
        // --remove-all` that the old inline code used to issue.
        let connect_result = ensure_control_alive_with_app(&app, &device).await;

        if let Err(e) = connect_result {
            let _ = app.emit("script-log", serde_json::json!({
                "id": run_id_dev, "line": format!("[{}] 连接设备失败: {}", device, e), "stream": "stderr"
            }));
            continue;
        }

        let app_run = app.clone();
        let device_run = device.clone();
        let run_id_fin = run_id_dev.clone();
        let devices_fin = vec![device.clone()];

        // Run the Rhai script on the app's shared tokio runtime via
        // spawn_blocking. `spawn_blocking` gives us a dedicated blocking
        // thread (not a worker), on which:
        //   * `Handle::current()` returns the shared runtime's handle,
        //     so Rhai bindings' `Handle::current().block_on(...)` work.
        //   * `reqwest::blocking` is safe (not on a worker thread).
        //   * The thread is pooled — no per-run 2-worker Runtime::new().
        //
        // Before: N devices × new 2-worker multi_thread runtime + fresh Engine.
        // After:  N devices × spawn_blocking on the shared pool + shared Arc<Engine>.
        tauri::async_runtime::spawn_blocking(move || {
            let eval_result = {
                // Set per-run context so Rhai hooks (on_progress / on_print /
                // on_debug) and all bindings can read app/device/etc.
                // Guard drops at end of scope → thread-local cleared.
                let _ctx_guard = RunCtxGuard::enter(Arc::new(RunContext {
                    app: app_run.clone(),
                    device: device_run.clone(),
                    scripts_dir,
                    run_id: run_id_dev,
                    cancel: cancel_dev,
                }));
                // Uses the shared startup-built Rhai engine (§2.3 step 3).
                engine.eval::<rhai::Dynamic>(&source)
            };

            match eval_result {
                Err(e) => {
                    let msg = e.to_string();
                    if !msg.contains("脚本已停止") {
                        let _ = app_run.emit("script-log", serde_json::json!({
                            "id": run_id_fin, "line": format!("[{}] 脚本执行出错: {}", device_run, msg), "stream": "stderr"
                        }));
                    }
                }
                Ok(_) => {
                    let _ = app_run.emit("script-log", serde_json::json!({
                        "id": run_id_fin, "line": format!("[{}] 执行完成", device_run), "stream": "stdout"
                    }));
                }
            }

            // Async cleanup on the shared runtime — Handle::current() works
            // because we're on a tokio blocking thread that holds the handle.
            tokio::runtime::Handle::current().block_on(async {
                let scrcpy_state = app_run.state::<ScrcpyState>();
                let control_state = app_run.state::<ControlState>();
                for dev in &devices_fin {
                    // Only remove the socket if it belongs to this headless session.
                    // A mirror stream for the same device uses the same map key but
                    // has headless=false — removing it would kill the visible video stream.
                    let is_headless = control_state.sockets.lock()
                        .get(dev).map(|s| s.headless).unwrap_or(false);
                    if is_headless {
                        let socket = control_state.sockets.lock().remove(dev);
                        if let Some(s) = socket {
                            let _ = create_command(&s.adb_path)
                                .args(["-s", dev, "forward", "--remove", &format!("tcp:{}", s.forward_port)])
                                .output().await;
                        }
                    }
                    let key = format!("__headless__{}", dev);
                    let child = scrcpy_state.processes.lock().remove(&key);
                    if let Some(mut c) = child {
                        let _ = c.kill().await;
                        let _ = c.wait().await;
                    }
                }
                let script_state = app_run.state::<ScriptState>();
                script_state.runs.lock().remove(&run_id_fin);
            });
        });
    }

    Ok(run_id)
}

/// Stop all device tasks for a run_id by cancelling the shared token.
#[tauri::command]
pub async fn stop_script(
    script_state: State<'_, ScriptState>,
    script_id: String,
) -> Result<(), String> {
    if let Some(token) = script_state.runs.lock().get(&script_id) {
        token.cancel();
    }
    Ok(())
}


#[tauri::command]
pub async fn open_in_finder(path: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(&path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}


