//! Shared runtime plumbing for Rhai bindings.
//!
//! Every binding that blocks (adb, control socket, HTTP, OSS) goes through
//! [`block`] / [`run_control_op`] here, so that:
//!
//! * the call has a hard timeout (a stalled wireless-ADB command can no
//!   longer hang the run indefinitely),
//! * the per-run cancel token is checked before AND after — Rhai's
//!   `on_progress` hook cannot fire *inside* a native Rust call,
//! * `String` errors become `Box<EvalAltResult>` in exactly one place,
//! * emitted `script-log` events always carry the real `run_id`.
//!
//! The control-socket preflight still lives in `commands::mirror` (it owns
//! the headless scrcpy startup chain). To keep the dependency direction
//! `commands -> domain`, it is injected at engine build time via
//! [`set_control_preflight`] rather than imported.

use std::future::Future;
use std::pin::Pin;
use std::sync::OnceLock;
use std::time::Duration;

use rhai::EvalAltResult;
use tauri::{AppHandle, Emitter};
use tokio_util::sync::CancellationToken;

use crate::domain::scripts::engine::with_run_ctx;

pub type ScriptResult<T> = Result<T, Box<EvalAltResult>>;

/// Default upper bound for a blocking binding call. Individual callers may
/// pass a shorter/longer one (screencap 3s, OSS 30s).
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

/// Headless scrcpy startup is much slower than a control op: pushing the
/// jar + adb forward + the 15 s peek-probe deadline in
/// `ScrcpyServer::start` can alone exceed `DEFAULT_TIMEOUT`. Timing the
/// whole preflight+op chain at 10 s made every cold start fail *and*
/// leave an orphan server behind. Give preflight its own 20 s budget.
pub const PREFLIGHT_TIMEOUT: Duration = Duration::from_secs(20);
pub const SCREENCAP_TIMEOUT: Duration = Duration::from_secs(3);
pub const OSS_TIMEOUT: Duration = Duration::from_secs(30);

pub fn err(msg: impl Into<String>) -> Box<EvalAltResult> {
    msg.into().into()
}

/// Snapshot of the current run's context. `AppHandle` and
/// `CancellationToken` are Arc-backed, so cloning is cheap.
pub struct Run {
    pub app: AppHandle,
    pub device: String,
    pub scripts_dir: String,
    pub run_id: String,
    pub cancel: CancellationToken,
}

pub fn current() -> Run {
    with_run_ctx(|ctx| Run {
        app: ctx.app.clone(),
        device: ctx.device.clone(),
        scripts_dir: ctx.scripts_dir.clone(),
        run_id: ctx.run_id.clone(),
        cancel: ctx.cancel.clone(),
    })
}

/// Fail fast if the user pressed Stop. Call this around any native work
/// that does not go through [`block`] (e.g. a synchronous `reqwest` PUT).
pub fn check_cancel(run: &Run) -> ScriptResult<()> {
    if run.cancel.is_cancelled() {
        Err(err("脚本已停止"))
    } else {
        Ok(())
    }
}

/// The only sanctioned bridge from a synchronous Rhai binding into async
/// work: hard timeout + cancellation checks on both sides + error mapping.
pub fn block<F, T>(run: &Run, timeout: Duration, fut: F) -> ScriptResult<T>
where
    F: Future<Output = Result<T, String>>,
{
    check_cancel(run)?;
    let outcome = tokio::runtime::Handle::current()
        .block_on(async { tokio::time::timeout(timeout, fut).await });
    check_cancel(run)?;
    match outcome {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(err(e)),
        Err(_) => Err(err(format!("operation timed out after {:?}", timeout))),
    }
}

/// Emit a log line tagged with the real run id. No binding should ever
/// fabricate its own `script-log` id (that silently drops lines in the UI).
pub fn log(run: &Run, line: impl Into<String>, stream: &'static str) {
    let _ = run.app.emit(
        "script-log",
        serde_json::json!({
            "id": run.run_id.clone(),
            "line": line.into(),
            "stream": stream,
        }),
    );
}

// ─── Injected control preflight ──────────────────────────────────────────────

/// Owns everything it needs (`AppHandle` + `String`), so the future is
/// `'static` and we can store a plain fn pointer without HRTB gymnastics.
pub type PreflightFuture =
    Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'static>>;
pub type Preflight = fn(&AppHandle, &str) -> PreflightFuture;

static PREFLIGHT: OnceLock<Preflight> = OnceLock::new();

/// Called once from `commands::script::build_rhai_engine` at app startup.
pub fn set_control_preflight(f: Preflight) {
    let _ = PREFLIGHT.set(f);
}

fn control_preflight() -> Preflight {
    *PREFLIGHT
        .get()
        .expect("control preflight not installed — build_rhai_engine must run first")
}

/// Await the injected preflight (start a headless scrcpy server if needed).
pub async fn ensure_control(app: &AppHandle, device: &str) -> Result<(), String> {
    control_preflight()(app, device).await
}

/// Run a control-socket operation: preflight + caller's future, each with
/// its own timeout and cancellation checks on both sides.
pub fn run_control_op<F, Fut, T>(f: F) -> ScriptResult<T>
where
    F: FnOnce(AppHandle, String) -> Fut,
    Fut: Future<Output = Result<T, String>>,
{
    let run = current();
    check_cancel(&run)?;
    let app = run.app.clone();
    let device = run.device.clone();
    let outcome = tokio::runtime::Handle::current().block_on(async move {
        match tokio::time::timeout(PREFLIGHT_TIMEOUT, ensure_control(&app, &device)).await {
            Err(_) => Err(format!(
                "control preflight timed out after {:?}",
                PREFLIGHT_TIMEOUT
            )),
            Ok(Err(e)) => Err(e),
            Ok(Ok(())) => {
                tokio::time::timeout(DEFAULT_TIMEOUT, f(app, device))
                    .await
                    .map_err(|_| {
                        format!("control operation timed out after {:?}", DEFAULT_TIMEOUT)
                    })
                    .and_then(|r| r)
            }
        }
    });
    check_cancel(&run)?;
    match outcome {
        Ok(v) => Ok(v),
        Err(e) => Err(err(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn err_maps_into_rhai_eval_alt_result() {
        let e = err("boom");
        assert!(e.to_string().contains("boom"));
    }

    #[test]
    fn timeouts_are_ordered_for_their_workloads() {
        assert!(SCREENCAP_TIMEOUT < DEFAULT_TIMEOUT);
        // A cold headless start (15 s probe) needs more than a plain op.
        assert!(DEFAULT_TIMEOUT < PREFLIGHT_TIMEOUT);
        assert!(PREFLIGHT_TIMEOUT < OSS_TIMEOUT);
    }
}
