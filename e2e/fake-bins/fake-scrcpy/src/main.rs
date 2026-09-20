//! `fake-scrcpy` — argv-driven stand-in for the real `scrcpy` binary,
//! used by the Metabook e2e harness. See fake-adb's module doc for
//! the wiring rationale (identical PATH-shim mechanism).
//!
//! # Modes
//!
//! - `--version` / `-v` → exit 0 with a plausible version line.
//!   Serves `check_scrcpy`, which is the only path the boot spec
//!   exercises. Historically the entire fake-scrcpy universe.
//! - `--listen <addr>` → bind `TcpListener` on `<addr>` and accept
//!   in a loop, keeping every accepted connection alive without
//!   writing anything. Emulates the scrcpy-server control socket
//!   after `adb forward` connects host → device. See `# Listen mode`
//!   below.
//! - Any other argv → long-lived sleep so callers that spawn scrcpy
//!   as a background process (mirror start) see a live child rather
//!   than an instant exit. Metabook's teardown SIGKILLs the child;
//!   we don't need graceful shutdown.
//!
//! # Listen mode
//!
//! The scrcpy-server on a real Android device binds an abstract-namespace
//! socket, then `adb forward tcp:HOST_PORT localabstract:scrcpy_<scid>`
//! bridges a host loopback port to it. Metabook's `ScrcpyServer::start`
//! peek-probes `127.0.0.1:HOST_PORT` with a 15s deadline until either
//! `peek(1)` returns bytes, errors, or times out (600 ms) — all three
//! are the "server is up" signal. See `src-tauri/src/domain/scrcpy_server.rs`
//! (~line 346).
//!
//! Under `ServerOpts { send_device_meta: false, send_dummy_byte: false }`
//! (which is what `start_server_and_connect` in `commands/mirror.rs`
//! passes), the real server sends NOTHING after accept — so
//! `peek(1)` hits the 600 ms timeout and Rust `break s`. **Our listen
//! mode replicates that exact silence**: accept the TCP connection,
//! then park the thread on a channel that never fires. This satisfies
//! the peek-probe unconditionally without emitting any bytes that
//! might confuse a future decoder.
//!
//! Detach behaviour: fake-adb's `forward` verb spawns this process
//! and returns immediately (adb's `forward` is silent-success and
//! doesn't hold the transport open). We rely on the parent's
//! process-group setup rather than doing anything ourselves — the
//! spawn side is where the detach lives.

use std::io::Write;
use std::net::TcpListener;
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

    // `--listen <addr>` — the e2e `adb forward` bridge target. See
    // module docs for the semantics.
    if let Some(idx) = args.iter().position(|a| a == "--listen") {
        let Some(addr) = args.get(idx + 1) else {
            eprintln!("[fake-scrcpy] --listen requires an <addr> argument");
            return ExitCode::FAILURE;
        };
        return listen_mode(addr);
    }

    // Long-lived stub for any other invocation. `start_mirror_stream`
    // spawns scrcpy-server as a `Child` and stores its handle; the
    // teardown path (`evict_and_shutdown`) sends SIGKILL / TerminateProcess.
    // Sleeping keeps us alive until the harness explicitly kills us.
    eprintln!("[fake-scrcpy] long-running stub — argv: {args:?}");
    thread::sleep(Duration::from_secs(60 * 60));
    ExitCode::SUCCESS
}

/// Bind `addr`, accept forever, silently hold every connection open.
///
/// The listener is single-threaded — one accept, one spawned worker
/// thread that just parks. The worker owns the `TcpStream`; dropping
/// it would close the connection and Metabook's peek would return
/// EOF, so we keep it alive by leaking it into `std::mem::forget`
/// after moving it into a never-returning parker. Simpler: hold the
/// stream on the thread's stack and park the thread with
/// `thread::park()` (never gets unparked). Same outcome, no ceremony.
///
/// # Why not tokio
///
/// std suffices — one thread per active connection, ~few connections
/// per e2e run (2 devices × 1 headless session each). Adding tokio
/// as a dep would blow up fake-bins' clean-compile time by orders
/// of magnitude for zero benefit here.
///
/// # Failure modes
///
/// - Bind failure → exit 1 with the OS error message. fake-adb's
///   caller may retry a different port.
/// - Accept failure → log to stderr and continue; e2e specs will
///   catch the downstream `ScrcpyStartTimeout` if things stay broken.
fn listen_mode(addr: &str) -> ExitCode {
    let listener = match TcpListener::bind(addr) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("[fake-scrcpy] --listen bind {addr}: {e}");
            let _ = std::io::stderr().flush();
            return ExitCode::FAILURE;
        }
    };
    eprintln!("[fake-scrcpy] --listen bound {addr}");

    loop {
        match listener.accept() {
            Ok((stream, peer)) => {
                eprintln!("[fake-scrcpy] --listen accepted {peer}");
                thread::spawn(move || {
                    // Silence: no writes, no reads. Park forever.
                    // The stream stays alive on this stack until the
                    // process dies (Metabook kills us at teardown).
                    let _keep = stream;
                    thread::park();
                });
            }
            Err(e) => {
                eprintln!("[fake-scrcpy] --listen accept: {e}");
                thread::sleep(Duration::from_millis(200));
            }
        }
    }
}
