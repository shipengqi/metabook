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
//! - `now_ms()` → i64 (Unix epoch milliseconds, for time-based heartbeats)
//! - `rand_float()` → f64
//! - `start_app(package)`
//! - `shell(cmd)` → String
//! - `screen_size()` → \[w, h\]
//! - `load_json(path)` → Map
//!
//! # PR-11a: the `_impl` pattern
//!
//! `start_app` and `shell` shell out to adb via the injected
//! `AdbBridge`. The Rhai `register_fn` closures cannot be unit-tested
//! on Windows: touching `RUN_CTX` from a test binary produces
//! `STATUS_ENTRYPOINT_NOT_FOUND` (see `engine.rs:113-138`). So the
//! adb-touching logic is extracted into pure async fns
//! ([`start_app_impl`], [`shell_impl`]) that take
//! `&AdbState` + `&str` directly and test cleanly with `MockAdb`.
//! The Rhai closure is a thin adapter that fetches the bridge from
//! Tauri State and calls `Handle::current().block_on(...)`.

use std::sync::Arc;

use rhai::{Dynamic, Engine};
use tauri::Manager;

use crate::domain::adb::{AdbBridge, AdbState};
use crate::domain::registry::DeviceRegistry;
use crate::domain::scripts::bindings::runtime;
use crate::domain::scripts::engine::with_run_ctx;
use crate::domain::scripts::util::{json_to_rhai, rand_f64};

/// `adb -s <device> shell monkey -p <package> -c ... 1`.
///
/// Success maps to `Ok(())`; adb spawn / IO errors map to the string
/// form. Errors from adb itself (non-zero exit) are NOT surfaced
/// today — matches pre-PR-11a behaviour where `create_std_command`
/// just discarded the `Output.status` bit. If a script needs to
/// distinguish "launch failed", it should shell out to `pm` or
/// `getprop` itself.
/// Reject shell metacharacters in a package name.
///
/// `shell_output` hands the command to the device shell, which interprets
/// `;`, `&&`, `$(...)`, redirects, etc. `start_app` is not a shell escape
/// hatch — scripts that need one should call `shell()` explicitly. `/`
/// stays allowed for the common `package/Activity` form.
fn valid_package(package: &str) -> bool {
    !package.is_empty()
        && !package.chars().any(|c| {
            c.is_whitespace()
                || matches!(
                    c,
                    ';' | '&' | '|' | '$' | '`' | '(' | ')' | '<' | '>' | '"' | '\'' | '\\'
                        | '*' | '?' | '[' | ']' | '{' | '}' | '!' | '#'
                )
        })
}

pub(super) async fn start_app_impl(
    bridge: &Arc<dyn AdbBridge>,
    device: &str,
    package: &str,
) -> Result<(), String> {
    if !valid_package(package) {
        return Err(format!("start_app: invalid package name '{}'", package));
    }
    let cmd = format!(
        "monkey -p {} -c android.intent.category.LAUNCHER 1",
        package
    );
    bridge
        .shell_output(device, &cmd)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// `adb -s <device> shell <cmd>` returning trimmed stdout as a
/// `String`. Non-zero exit is silently ignored (pre-refactor
/// behaviour); a script that cares checks the returned text.
pub(super) async fn shell_impl(
    bridge: &Arc<dyn AdbBridge>,
    device: &str,
    cmd: &str,
) -> Result<String, String> {
    let out = bridge
        .shell_output(device, cmd)
        .await
        .map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Upper bound on `sleep(seconds)`. Far below `Instant` / `Duration`
/// overflow territory, and generous for any real automation script.
const MAX_SLEEP_SECS: f64 = 86_400.0;

/// Validate a script-supplied sleep duration before it reaches
/// `Duration::from_secs_f64`, which **panics** on `+INFINITY` and on
/// overflow. Under `[profile.release] panic = "abort"`, that panic
/// would terminate the whole GUI — a script must never be able to do
/// that. A range check rejects `NaN` and both infinities too (none of
/// them is `contained` by `0.0..=MAX_SLEEP_SECS`); the old `f64::max`
/// silently degraded NaN to 0.0. Pure function: no `RUN_CTX`, so it is
/// testable on every platform (see engine.rs's Windows harness caveat).
fn validate_sleep_secs(secs: f64) -> Result<std::time::Duration, String> {
    if !(0.0..=MAX_SLEEP_SECS).contains(&secs) {
        return Err(format!(
            "sleep: seconds must be finite and in [0, {MAX_SLEEP_SECS}]"
        ));
    }
    Ok(std::time::Duration::from_secs_f64(secs))
}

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
            let total =
                validate_sleep_secs(secs).map_err(|e| -> Box<rhai::EvalAltResult> { e.into() })?;
            let cancel = with_run_ctx(|ctx| ctx.cancel.clone());
            let end = std::time::Instant::now() + total;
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

    // ── now_ms() → Unix epoch ms ─────────────────────────────────────────
    // Scripts use this to keep leases alive on wall-clock time, not on the
    // number of UI actions they happened to perform.
    engine.register_fn("now_ms", || -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0)
    });

    // ── rand_float() → [0.0, 1.0) ───────────────────────────────────────
    engine.register_fn("rand_float", rand_f64);

    // ── start_app(package) ──────────────────────────────────────────────
    // Uses `am`-equivalent `monkey` intent because it works on more
    // Android versions than `am start-activity` without a component name.
    engine.register_fn(
        "start_app",
        |package: &str| -> Result<(), Box<rhai::EvalAltResult>> {
            let run = runtime::current();
            let bridge = run.app.state::<AdbState>();
            runtime::block(
                &run,
                runtime::DEFAULT_TIMEOUT,
                start_app_impl(&bridge, &run.device, package),
            )
        },
    );

    // ── shell(cmd) → stdout ─────────────────────────────────────────────
    // Trims trailing newline. Errors from adb itself (non-zero exit) are
    // *not* surfaced — this matches the pre-refactor behaviour and keeps
    // scripts terse (they check the output text if they care).
    engine.register_fn(
        "shell",
        |cmd: &str| -> Result<String, Box<rhai::EvalAltResult>> {
            let run = runtime::current();
            let bridge = run.app.state::<AdbState>();
            runtime::block(
                &run,
                runtime::DEFAULT_TIMEOUT,
                shell_impl(&bridge, &run.device, cmd),
            )
        },
    );

    // ── screen_size() → [w, h] ──────────────────────────────────────────
    // Reads the current scrcpy control-socket dimensions; falls back to
    // 1080×2400 when no session is active.
    engine.register_fn("screen_size", || -> rhai::Array {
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
            let text = std::fs::read_to_string(path).map_err(|e| -> Box<rhai::EvalAltResult> {
                format!("load_json: cannot read '{}': {}", path, e).into()
            })?;
            let json: serde_json::Value =
                serde_json::from_str(&text).map_err(|e| -> Box<rhai::EvalAltResult> {
                    format!("load_json: invalid JSON in '{}': {}", path, e).into()
                })?;
            Ok(json_to_rhai(&json))
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::mock_adb::{AdbCall, MockAdb};

    #[test]
    fn sleep_rejects_inf_nan_negative_and_absurd() {
        for bad in [
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NAN,
            -1.0,
            -0.001,
            1e30,
            MAX_SLEEP_SECS + 1.0,
        ] {
            assert!(
                validate_sleep_secs(bad).is_err(),
                "sleep({bad}) must be rejected before Duration::from_secs_f64"
            );
        }
    }

    #[test]
    fn sleep_accepts_finite_values_in_range() {
        for good in [0.0, 0.1, 30.0, MAX_SLEEP_SECS] {
            assert!(
                validate_sleep_secs(good).is_ok(),
                "sleep({good}) should be accepted"
            );
        }
    }

    /// Prove `shell_impl` calls the bridge with the exact argv the
    /// Rhai binding passed AND returns trimmed stdout. The
    /// `Arc<MockAdb>` handle stays in scope so `.calls()` is
    /// inspectable after the `Arc<dyn AdbBridge>` view has been used.
    #[tokio::test]
    async fn shell_impl_routes_through_bridge_and_trims_stdout() {
        use std::process::ExitStatus;
        #[cfg(unix)]
        let status = <ExitStatus as std::os::unix::process::ExitStatusExt>::from_raw(0);
        #[cfg(windows)]
        let status = <ExitStatus as std::os::windows::process::ExitStatusExt>::from_raw(0);
        let canned = std::process::Output {
            status,
            stdout: b"Pixel 7\n".to_vec(),
            stderr: Vec::new(),
        };
        let mock = Arc::new(MockAdb::new().with_shell_output_response(canned));
        let bridge: Arc<dyn AdbBridge> = mock.clone();

        let s = shell_impl(&bridge, "emu-5554", "getprop ro.product.model")
            .await
            .expect("shell_impl should be Ok");
        assert_eq!(s, "Pixel 7"); // trimmed
        assert_eq!(
            mock.calls(),
            vec![AdbCall::ShellOutput {
                device: "emu-5554".to_string(),
                cmd: "getprop ro.product.model".to_string(),
            }]
        );
    }

    /// Locks the exact `monkey` argv. If someone drifts this to
    /// `am start-activity` (which needs a full component name and
    /// works on fewer Android versions), the test fails loudly.
    #[tokio::test]
    async fn start_app_impl_sends_monkey_intent() {
        let mock = Arc::new(MockAdb::new());
        let bridge: Arc<dyn AdbBridge> = mock.clone();
        start_app_impl(&bridge, "emu-5554", "com.example.app")
            .await
            .expect("start_app_impl should be Ok");
        assert_eq!(
            mock.calls(),
            vec![AdbCall::ShellOutput {
                device: "emu-5554".to_string(),
                cmd: "monkey -p com.example.app -c android.intent.category.LAUNCHER 1".to_string(),
            }]
        );
    }

    #[test]
    fn start_app_rejects_shell_metacharacters_but_accepts_component_names() {
        assert!(valid_package("com.example.app"));
        assert!(valid_package("com.example.app/.MainActivity"));
        assert!(!valid_package("com.example.app; rm -rf /"));
        assert!(!valid_package("com.example.app && id"));
        assert!(!valid_package("$(id)"));
        assert!(!valid_package(""));
    }
}
