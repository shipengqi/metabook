//! Device-info + shell + timing bindings.
//!
//! These read the per-run device serial (and sometimes `scripts_dir`)
//! out of the thread-local `RunContext` and either return metadata or
//! shell out to `adb` directly. None of them need the control socket
//! — `input.rs` is where anything that goes through scrcpy lives.
//!
//! Bindings registered here:
//! - `device_serial()` → String
//! - `scripts_dir()` → String
//! - `sleep(seconds)` — cancellable
//! - `rand_float()` → f64
//! - `start_app(package)`
//! - `shell(cmd)` → String
//! - `screen_size()` → \[w, h\]
//! - `load_json(path)` → Map

use rhai::{Dynamic, Engine};

use crate::commands::{create_std_command, get_binary_path};
use crate::domain::registry::DeviceRegistry;
use crate::domain::scripts::engine::with_run_ctx;
use crate::domain::scripts::util::{json_to_rhai, rand_f64};

pub fn register(engine: &mut Engine) {
    // ── device_serial() ─────────────────────────────────────────────────
    engine.register_fn("device_serial", || -> String {
        with_run_ctx(|ctx| ctx.device.clone())
    });

    // ── scripts_dir() ───────────────────────────────────────────────────
    engine.register_fn("scripts_dir", || -> String {
        with_run_ctx(|ctx| ctx.scripts_dir.clone())
    });

    // ── sleep(seconds: float) ───────────────────────────────────────────
    // Polls the run's cancel token every 100ms so long sleeps abort
    // promptly on stop.
    engine.register_fn(
        "sleep",
        |secs: f64| -> Result<(), Box<rhai::EvalAltResult>> {
            let cancel = with_run_ctx(|ctx| ctx.cancel.clone());
            let end =
                std::time::Instant::now() + std::time::Duration::from_secs_f64(secs.max(0.0));
            let interval = std::time::Duration::from_millis(100);
            while std::time::Instant::now() < end {
                if cancel.is_cancelled() {
                    return Err("脚本已停止".into());
                }
                let remaining = end.saturating_duration_since(std::time::Instant::now());
                std::thread::sleep(interval.min(remaining));
            }
            Ok(())
        },
    );

    // ── rand_float() → [0.0, 1.0) ───────────────────────────────────────
    engine.register_fn("rand_float", rand_f64);

    // ── start_app(package) ──────────────────────────────────────────────
    // Uses `am`-equivalent `monkey` intent because it works on more
    // Android versions than `am start-activity` without a component name.
    engine.register_fn(
        "start_app",
        |package: &str| -> Result<(), Box<rhai::EvalAltResult>> {
            let device = with_run_ctx(|ctx| ctx.device.clone());
            let adb_path = get_binary_path("adb", None);
            let cmd = format!(
                "monkey -p {} -c android.intent.category.LAUNCHER 1",
                package
            );
            // PR-14c: `create_std_command` sets CREATE_NO_WINDOW on
            // Windows so scripts calling `start_app` don't flash a
            // console per call. Same fix at `shell` below and
            // `util.rs::resolve_coord`.
            create_std_command(&adb_path)
                .args(["-s", &device, "shell", &cmd])
                .output()
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;
            Ok(())
        },
    );

    // ── shell(cmd) → stdout ─────────────────────────────────────────────
    // Trims trailing newline. Errors from adb itself (non-zero exit) are
    // *not* surfaced — this matches the pre-refactor behaviour and keeps
    // scripts terse (they check the output text if they care).
    engine.register_fn(
        "shell",
        |cmd: &str| -> Result<String, Box<rhai::EvalAltResult>> {
            let device = with_run_ctx(|ctx| ctx.device.clone());
            let adb_path = get_binary_path("adb", None);
            let out = create_std_command(&adb_path)
                .args(["-s", &device, "shell", cmd])
                .output()
                .map_err(|e| -> Box<rhai::EvalAltResult> { e.to_string().into() })?;
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
        },
    );

    // ── screen_size() → [w, h] ──────────────────────────────────────────
    // Reads the current scrcpy control-socket dimensions; falls back to
    // 1080×2400 when no session is active.
    engine.register_fn("screen_size", || -> rhai::Array {
        use tauri::Manager;
        with_run_ctx(|ctx| {
            let registry = ctx.app.state::<DeviceRegistry>();
            let (w, h) = registry
                .with_control(&ctx.device, |s| (s.width as i64, s.height as i64))
                .unwrap_or((1080, 2400));
            vec![Dynamic::from(w), Dynamic::from(h)]
        })
    });

    // ── load_json(path) → Dynamic ───────────────────────────────────────
    engine.register_fn(
        "load_json",
        |path: &str| -> Result<rhai::Dynamic, Box<rhai::EvalAltResult>> {
            let text = std::fs::read_to_string(path).map_err(
                |e| -> Box<rhai::EvalAltResult> {
                    format!("load_json: cannot read '{}': {}", path, e).into()
                },
            )?;
            let json: serde_json::Value = serde_json::from_str(&text).map_err(
                |e| -> Box<rhai::EvalAltResult> {
                    format!("load_json: invalid JSON in '{}': {}", path, e).into()
                },
            )?;
            Ok(json_to_rhai(&json))
        },
    );
}
