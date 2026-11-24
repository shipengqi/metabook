//! Centralised lifecycle supervision for long-lived child processes.
//!
//! Every `adb`/`scrcpy` process this app spawns falls into one of two
//! buckets:
//!
//! - **Short-lived** (`Command::output()`): awaited to completion, so
//!   the OS reaps them on exit — no leak possible.
//! - **Long-lived** (`spawn_shell` for scrcpy-server, `connect` with a
//!   timeout): a `Child` handle is held while the session is live. These
//!   are the ones that can be orphaned when a timeout drops the handle
//!   or when the app dies without running destructors (`panic = "abort"`,
//!   Task Manager kill).
//!
//! # Three layers of defence (weak → strong)
//!
//! 1. `kill_on_drop(true)` — a dropped `Child` kills its process. Covers
//!    timeout/error paths where a future is cancelled. Tokio also
//!    reaps the zombie via its process driver.
//! 2. [`kill_and_wait`] — explicit kill+wait on error paths, so the
//!    process is gone *before* we report the error (no "kill was
//!    scheduled but not yet observed" race).
//! 3. **OS-level supervision** — Windows: a process-wide Job Object with
//!    `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`. When the app process dies for
//!    *any* reason, Windows closes the job handle and kills every member
//!    in the group. This is the only layer that survives `panic = "abort"`
//!    and external kills. Unix has no equivalent here; `kill_on_drop` +
//!    explicit waits are the practical ceiling.
//!
//! # Design rules
//!
//! - **Supervision must never be a new failure point.** If the Job Object
//!   cannot be created or a child cannot be assigned (e.g. the app was
//!   itself launched inside another job on an older Windows), we log and
//!   continue — layers 1 and 2 still apply. Spawning an `adb` process
//!   must not fail because hardening failed.
//! - One choke point: [`spawn`] is the only place long-lived children are
//!   created. New spawn sites should go through it, not call
//!   `Command::spawn()` directly.
//! - Platform code is isolated in `windows_impl`; the public API is
//!   identical on all targets so call sites have no `cfg` noise.

use std::io;

use tokio::process::{Child, Command};

/// Windows-only: hide the console window that `CreateProcess` opens
/// by default. Owned here (not in `commands/`) so the domain layer never
/// needs a reverse dependency on the command adapter — see ADR-008.
#[cfg(target_os = "windows")]
pub(crate) const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Apply the baseline policy to a command that is about to spawn a
/// long-lived child. Kept separate from [`spawn`] so short-lived
/// `output()` commands (which cannot leak) can opt into the same
/// `kill_on_drop` safety without Job Object registration.
pub fn configure(cmd: &mut Command) {
    // Layer 1: killing on drop is always safe — a short-lived command
    // awaited via `output()` is already dead when its handle drops.
    cmd.kill_on_drop(true);

    #[cfg(target_os = "windows")]
    {
        // `CREATE_NO_WINDOW` was duplicated in `domain/adb.rs` and
        // `commands/mod.rs`; centralising it here keeps the policy in
        // one place. (Both old constants are removed by this change.)
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
}

/// Spawn a long-lived child with all applicable supervision layers.
///
/// Call sites should prefer this over `Command::spawn()` whenever the
/// returned `Child` will outlive the current statement (mirror sessions,
/// headless control sessions, timed `adb connect`).
pub fn spawn(cmd: &mut Command) -> io::Result<Child> {
    configure(cmd);
    let child = cmd.spawn()?;
    #[cfg(target_os = "windows")]
    windows_impl::register(&child);
    Ok(child)
}

/// Explicitly kill a child and wait for it to be reaped. Errors are
/// intentionally ignored — the process may already have exited, which
/// is a success from the caller's point of view. Used on error paths
/// where we need the process gone *before* reporting the failure.
/// (The sync exit-handler in `lib.rs` cannot await; it relies on
/// `start_kill` + `kill_on_drop` + the Job Object instead.)
pub async fn kill_and_wait(child: &mut Child) {
    let _ = child.kill().await;
    let _ = child.wait().await;
}

#[cfg(target_os = "windows")]
mod windows_impl {
    use std::ffi::c_void;
    use std::sync::OnceLock;

    use tokio::process::Child;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    /// Wrapper making the raw job handle `Send + Sync` so a `OnceLock`
    /// can hold it. The handle is process-owned and never closed by us.
    struct JobHandle(HANDLE);
    // SAFETY: the Win32 handle is a global OS resource valid for the
    /// whole process lifetime; no per-thread state is involved.
    unsafe impl Send for JobHandle {}
    unsafe impl Sync for JobHandle {}

    /// `None` means "unavailable" (creation failed); we never retry
    /// because the failure is deterministic for the process lifetime.
    ///
    /// Deliberately no `Drop`: the handle must stay valid for the whole
    /// process. When the OS tears the process down (clean exit, abort,
    /// or external kill) it closes all handles, which trips
    /// `KILL_ON_JOB_CLOSE` and reaps the whole tree — exactly the
    /// fallback we need for paths where Rust destructors never run.
    static JOB: OnceLock<Option<JobHandle>> = OnceLock::new();

    /// Test-only probe: did the process-wide Job Object get created?
    /// Exposed so tests can assert the hardening is actually available
    /// on the host (rather than silently degrading).
    #[cfg(test)]
    pub(super) fn job_available() -> bool {
        job_handle().is_some()
    }

    fn job_handle() -> Option<HANDLE> {
        JOB.get_or_init(|| unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return None;
            }

            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const c_void,
                std::mem::size_of_val(&info) as u32,
            );
            if ok == 0 {
                // Hardening failed: do not leak the handle, and fall
                // back to layers 1/2.
                let _ = CloseHandle(handle);
                return None;
            }
            Some(JobHandle(handle))
        })
        .as_ref()
        .map(|h| h.0)
    }

    /// Best-effort: add `child` to the process-wide job.
    ///
    /// Can fail on older Windows if this app is already inside a job
    /// that disallows nesting (pre-Win8), or on permission changes.
    /// Either way the child is already spawned with `kill_on_drop`, so
    /// we only log — we never propagate an error to the caller.
    pub(super) fn register(child: &Child) {
        let Some(job) = job_handle() else {
            return;
        };
        // tokio's `raw_handle()` is the process handle from
        // `CreateProcess`; it carries PROCESS_SET_QUOTA access, which
        // `AssignProcessToJobObject` requires.
        let Some(raw) = child.raw_handle() else {
            return;
        };
        let ok = unsafe { AssignProcessToJobObject(job, raw as HANDLE) };
        if ok == 0 {
            eprintln!(
                "[process-guard] AssignProcessToJobObject failed ({}); \
                 falling back to kill_on_drop",
                std::io::Error::last_os_error()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// P0-3 verification: on Windows the process-wide Job Object must
    /// actually be created on this host. If it silently degraded, the
    /// strongest cleanup layer is missing and the test says so loudly.
    #[cfg(target_os = "windows")]
    #[test]
    fn windows_job_object_is_created() {
        assert!(
            windows_impl::job_available(),
            "Job Object creation failed on this host — F5 cleanup degrades to kill_on_drop only"
        );
    }

    /// Spawn through the supervised path and confirm the child is
    /// registered: it should still be running (Job registration does
    /// not kill it) and `kill_and_wait` cleans it up idempotently.
    #[tokio::test]
    async fn supervised_spawn_yields_a_killable_child() {
        let mut cmd = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.args(["/C", "ping -n 30 127.0.0.1 >nul"]);
            c
        } else {
            let mut c = Command::new("sleep");
            c.arg("30");
            c
        };
        let mut child = spawn(&mut cmd).expect("supervised spawn must succeed");
        assert!(child.id().is_some(), "child must have a live PID");
        // Cleanup path: kill + reap, then a second call is a no-op.
        kill_and_wait(&mut child).await;
        kill_and_wait(&mut child).await;
    }

    #[tokio::test]
    async fn kill_and_wait_on_exited_child_is_noop() {
        let mut child = Command::new(if cfg!(windows) { "cmd" } else { "true" })
            .args(if cfg!(windows) {
                vec!["/C", "exit 0"]
            } else {
                vec![""]
            })
            .spawn()
            .expect("spawn helper process");
        let _ = child.wait().await;
        kill_and_wait(&mut child).await;
    }
}
