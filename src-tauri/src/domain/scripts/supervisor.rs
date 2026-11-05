//! Per-run barrier for the Rhai script fan-out.
//!
//! `runner::launch` spawns one blocking task per device. Those tasks
//! are already running concurrently; this module only provides the
//! *barrier* the per-run supervisor awaits before it deregisters the
//! `run_id` and emits the terminal `script-stopped` event.
//!
//! Keeping this as a free function generic over `Future` (rather than
//! `tokio::task::JoinSet`) is deliberate: Tauri's
//! `async_runtime::JoinHandle` is a different type from tokio's, and
//! `JoinSet` only accepts the latter. The generic bound accepts both,
//! which also lets these tests drive the barrier with tokio handles —
//! no `tauri::test::mock_app` and no extra Cargo feature needed.
//!
//! Every `Err` (a panicked/unwound task, a cancelled task) is
//! deliberately discarded: one misbehaving device must not strand the
//! shared `run_id`. In release builds `panic = "abort"` terminates the
//! process outright, so this only protects unwind builds; see the
//! `runner` module docblock for the full boundary.

use std::future::Future;

/// Await every handle, ignoring individual task failures.
///
/// `H: Future<Output = Result<(), E>>` matches both
/// `tauri::async_runtime::JoinHandle<()>` (`E = tauri::Error`) and
/// `tokio::task::JoinHandle<()>` (`E = tokio::task::JoinError`).
pub(crate) async fn settle_all<H, E>(handles: Vec<H>)
where
    H: Future<Output = Result<(), E>>,
{
    for handle in handles {
        let _ = handle.await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::scripts::state::ScriptRuns;

    #[tokio::test]
    async fn panicked_task_still_counts_as_settled() {
        let ok = tokio::spawn(async {});
        let boom = tokio::spawn(async { panic!("device task blew up") });
        // Must not hang, must not propagate the JoinError.
        settle_all(vec![ok, boom]).await;
    }

    #[tokio::test]
    async fn empty_handle_vec_settles() {
        // Covers the boundary where every device failed preflight.
        let handles: Vec<tokio::task::JoinHandle<()>> = Vec::new();
        settle_all::<_, tokio::task::JoinError>(handles).await;
    }

    #[tokio::test]
    async fn run_removed_exactly_once_after_all_tasks_settle() {
        let runs = ScriptRuns::default();
        let _token = runs.register("r1");
        assert!(runs.contains("r1"));

        let fast = tokio::spawn(async {});
        let slow = tokio::spawn(async {
            tokio::task::yield_now().await;
        });
        settle_all(vec![fast, slow]).await;

        // The barrier itself must never deregister — that is the
        // supervisor's job, and only after `settle_all` returns.
        assert!(
            runs.contains("r1"),
            "run must stay registered until the supervisor deregisters it"
        );
        assert!(runs.deregister("r1"));
        assert!(!runs.deregister("r1"));
        assert!(runs.is_empty());
    }
}
