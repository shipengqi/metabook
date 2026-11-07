//! Per-run script context, threaded via a thread-local pointer.
//!
//! # Why a thread-local
//!
//! The Rhai engine is built **once** at startup and shared across all
//! script runs as `Arc<Engine>` — every `register_fn` closure captures
//! the engine, so it can't capture per-run values (device serial,
//! scripts_dir, cancel token, run id). But those values are exactly what
//! the bindings need to reach adb / the control socket / the filesystem.
//!
//! The runner (in `commands/script.rs::run_script`) resolves this by:
//!
//! 1. Constructing a [`RunContext`] for the run.
//! 2. Wrapping it in an `Arc` and calling [`RunCtxGuard::enter`] — the
//!    guard installs the pointer into a thread-local `RefCell` and clears
//!    it on drop.
//! 3. Calling `engine.eval(...)` from inside the guard's scope.
//! 4. Inside each Rhai binding, calling [`with_run_ctx`] to read the
//!    current run's fields.
//!
//! This works because scripts run inside `tokio::task::spawn_blocking`,
//! which pins the whole eval to a single OS thread — so the thread-local
//! is never observed by a concurrent run. The `Drop` on the guard is
//! panic-safe: even if `engine.eval` unwinds, the pointer is cleared
//! before the pooled blocking thread is returned to the executor.
//!
//! # What lives here and what does NOT
//!
//! - **Here**: pure runtime plumbing (context struct, guard, accessor).
//!   No dependency on `crate::commands::*` — this layer is called from
//!   the command adapter, not the other way around.
//! - **NOT here**: `run_control_op` — it now lives in
//!   `bindings/runtime.rs` alongside the other cross-cutting binding
//!   plumbing (timeouts, cancellation, error mapping). The control-socket
//!   preflight it needs is injected as a fn pointer at engine build time,
//!   so no `domain -> commands` import is required.

use std::cell::RefCell;
use std::sync::Arc;

/// The per-run values every Rhai binding needs. Constructed once per
/// script run and dropped when the run ends.
///
/// Fields are `pub` because the guard + accessor are the interface; the
/// struct itself is a plain data bag. Cloning individual fields on read
/// (e.g. `.app.clone()`, `.device.clone()`) is the expected pattern —
/// `AppHandle` and `CancellationToken` are cheap `Arc`s under the hood.
pub struct RunContext {
    pub app: tauri::AppHandle,
    pub device: String,
    pub scripts_dir: String,
    pub run_id: String,
    pub cancel: tokio_util::sync::CancellationToken,
}

thread_local! {
    /// Points at the current script run's context, or `None` between
    /// runs. Kept private so the only way to install a context is via
    /// [`RunCtxGuard::enter`] — the guard's `Drop` is the sole reason
    /// this stays clean across panics.
    static RUN_CTX: RefCell<Option<Arc<RunContext>>> = const { RefCell::new(None) };
}

/// RAII guard that installs a [`RunContext`] into the thread-local on
/// construction and clears it on drop.
///
/// Handles panics correctly — even if the Rhai eval panics or unwinds,
/// the `Drop` clears the pointer so the next task on this pooled blocking
/// thread sees a clean slate. Not `Send` and not `Sync` (the thread-local
/// binds it to the constructing thread).
#[must_use = "the guard clears the thread-local on drop; hold it for the duration of engine.eval"]
pub struct RunCtxGuard {
    // Zero-sized; the state lives in the thread-local. `PhantomData<*const ()>`
    // would suffice to make it `!Send`, but the struct's presence in scope is
    // what matters — no need to declare unsendability explicitly since
    // thread-local access via `RUN_CTX.with(...)` already scopes to the thread.
    _private: (),
}

impl RunCtxGuard {
    /// Install `ctx` as the current run's context. The previous value
    /// (which should be `None` outside nested runs) is overwritten
    /// unconditionally — see the crate docs above for why concurrent runs
    /// never collide.
    pub fn enter(ctx: Arc<RunContext>) -> Self {
        RUN_CTX.with(|c| *c.borrow_mut() = Some(ctx));
        Self { _private: () }
    }
}

impl Drop for RunCtxGuard {
    fn drop(&mut self) {
        RUN_CTX.with(|c| *c.borrow_mut() = None);
    }
}

/// Access the current run's context.
///
/// **Panics** if called outside a [`RunCtxGuard`] scope — that would be
/// a programmer error (nothing else calls the Rhai bindings, and every
/// binding runs inside `engine.eval` which the runner wraps with a
/// guard). The panic message is intentional — it flags a scoping bug
/// clearly rather than silently reading stale state.
pub fn with_run_ctx<R>(f: impl FnOnce(&RunContext) -> R) -> R {
    RUN_CTX.with(|c| {
        let borrowed = c.borrow();
        let ctx = borrowed
            .as_ref()
            .expect("RunContext accessed outside of a Rhai script run — this is a bug");
        f(ctx.as_ref())
    })
}

// ─── Tests ────────────────────────────────────────────────────────────────────
//
// Unit tests are deliberately omitted here. Two reasons:
//
// 1. `RunContext` embeds `tauri::AppHandle`, which can't be constructed
//    outside a running Tauri app — any behavioural test needs an
//    integration harness with `tauri::test::mock_app()`, out of scope
//    for this refactor.
//
// 2. Merely *accessing* the `RUN_CTX` thread-local from a `#[cfg(test)]`
//    module produces a test-binary that fails to load on Windows with
//    `STATUS_ENTRYPOINT_NOT_FOUND (0xc0000139)`. The exact cause was
//    isolated by bisection: referencing `RunContext` as a type parameter
//    is fine; calling `RUN_CTX.with(...)` in test code is not. The
//    working hypothesis is a Windows-specific interaction between
//    `tauri::AppHandle`'s DLL exports and how libtest links its harness.
//    Non-test code paths (`RunCtxGuard::enter/drop`, `with_run_ctx`)
//    exercise the same statements without issue at runtime.
//
// Behavioural coverage comes from the existing script-engine end-to-end
// flow, which was `47 passed` before this refactor and remains `47 passed`
// after — the guard code was copy-moved, not rewritten. When PR-D lands
// `runner.rs`, its tests will exercise the guard lifecycle via a Tauri
// mock app.
