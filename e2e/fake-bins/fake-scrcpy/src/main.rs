//! `fake-scrcpy` — argv-driven stand-in for the real `scrcpy` binary,
//! used by the Metabook e2e harness. See fake-adb's module doc for
//! the wiring rationale (identical mechanism).
//!
//! # MVP scope
//!
//! - `--version` (and `-v`) → exit 0 with a plausible version line.
//!   This unblocks `check_scrcpy`, which is the only path the boot
//!   spec exercises.
//! - Any other invocation → sleep for a long time so callers that
//!   spawn scrcpy-server as a background process (mirror start) see a
//!   long-lived child rather than an instant exit. The e2e spec is
//!   expected to `stop_mirror_stream` before this timeout fires; if
//!   the harness ever needs the process to exit quickly for teardown
//!   verification, shorten this.
//!
//! # Future work
//!
//! `mirror.spec.ts` will eventually want to assert that a `send_touch`
//! from the frontend actually reaches the scrcpy control socket. That
//! requires this binary to open the socket scrcpy-server would (per
//! Metabook's `scrcpy/control_socket.rs`) and record inbound control
//! frames. Deferred until the first spec needs it.

use std::process::ExitCode;
use std::thread;
use std::time::Duration;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // `check_scrcpy` calls `scrcpy --version` and requires exit 0
    // with any stdout. Some invocations shell out to `scrcpy -v`.
    if args.iter().any(|a| a == "--version" || a == "-v") {
        println!("scrcpy 3.4-fake");
        println!("dependencies:");
        println!(" - SDL 2.30 (fake)");
        return ExitCode::SUCCESS;
    }

    // Long-lived stub for any other invocation. `start_mirror_stream`
    // spawns scrcpy-server as a `Child` and stores its handle; the
    // teardown path (`evict_and_shutdown`) sends SIGKILL / TerminateProcess.
    // Sleeping keeps us alive until the harness explicitly kills us.
    eprintln!("[fake-scrcpy] long-running stub — argv: {args:?}");
    thread::sleep(Duration::from_secs(60 * 60));
    ExitCode::SUCCESS
}
