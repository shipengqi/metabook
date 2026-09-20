//! `fake-adb` — argv-driven stand-in for the real `adb` CLI, used by
//! the Metabook e2e harness. Emits the stdout shape Metabook's Rust
//! command handlers parse, without needing a real Android device or
//! an ADB server.
//!
//! # Wiring
//!
//! The Metabook binary launched under `METABOOK_E2E=1 +
//! METABOOK_E2E_BIN_DIR=<dir>` resolves `adb` via `get_binary_path`,
//! which short-circuits to `<dir>/adb[.exe]` when both env vars are
//! set (see `src-tauri/src/commands/mod.rs`). So this binary is
//! invoked exactly like the real `adb` — argv, stdout, exit code —
//! and only needs to answer the argv patterns Metabook actually
//! issues.
//!
//! # Fixture selection
//!
//! `METABOOK_E2E_FIXTURE=<name>` in the environment picks a preset
//! (currently "default" only). Fixtures can shape the stdout of
//! `devices`, `connect`, `pair`, etc. — see `fixture()` below.
//!
//! # Scrcpy control-socket daemon
//!
//! Real scrcpy-server runs on the Android device and listens on
//! `localabstract:scrcpy_<scid>`. On the host, Metabook first issues
//! `adb forward tcp:<host_port> localabstract:scrcpy_<scid>`, then
//! opens two TCP connections to `127.0.0.1:<host_port>` — the first
//! is the video socket, the second is the control socket
//! (see `src-tauri/src/commands/mirror.rs::start_mirror_stream`).
//!
//! Because fake-adb has no real device, we mirror-server the socket
//! on the host itself. Every `forward tcp:PORT ...` call spawns a
//! detached child fake-adb with the private argv
//! `__socket-daemon <port>`; the daemon binds that port and impersonates
//! scrcpy-server for both connections. The parent returns exit 0
//! immediately, matching real `adb forward`'s fire-and-forget shape.
//!
//! The daemon writes each parsed `InjectTouchEvent` frame from the
//! control socket to `%TEMP%\fake-scrcpy-events.jsonl` (fallback
//! `/tmp/`), one JSON object per line — that's the wire the e2e specs
//! read to assert input round-trip. Non-touch control messages break
//! the loop with a diagnostic (the spec MVP only exercises touch;
//! extend the parser when a spec sends other frames).
//!
//! Daemon cleanup: children are `detached_process`-spawned so they
//! outlive their parent, but they're leaked processes from Windows'
//! point of view once the test session ends. `wdio.conf.ts::afterSession`
//! runs `taskkill /F /IM adb.exe /T` as a broom (this crate compiles
//! to `adb.exe`, not `fake-adb.exe` — see the `[[bin]] name = "adb"`
//! in Cargo.toml, chosen so the `get_binary_path` PATH shim finds it
//! under its real name).
//!
//! # What's NOT here
//!
//! `spawn_adb_device_tracker` in `commands/adb.rs` speaks the adb
//! server protocol over TCP 127.0.0.1:5037 — it never spawns the
//! `adb` binary. In e2e mode that connect fails and the tracker
//! retries every 2 s (harmless — the tracker's role is push
//! notification; refreshDevices() also polls). We don't fake the
//! server socket here; if a spec eventually needs it, add a `daemon`
//! subcommand that listens on 5037.

use std::env;
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

/// Private argv marker that puts this process into control-socket
/// daemon mode. Chosen with a `__` prefix so it can't collide with any
/// real adb subcommand.
const SOCKET_DAEMON_ARGV: &str = "__socket-daemon";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Private daemon dispatch — MUST come before argv normalisation so
    // `strip_serial` can't eat the port argument.
    if let [head, port_str] = args.as_slice() {
        if head == SOCKET_DAEMON_ARGV {
            let port: u16 = match port_str.parse() {
                Ok(p) => p,
                Err(e) => {
                    eprintln!("[fake-adb daemon] bad port {port_str:?}: {e}");
                    return ExitCode::FAILURE;
                }
            };
            return run_socket_daemon(port);
        }
    }

    let fixture = std::env::var("METABOOK_E2E_FIXTURE").unwrap_or_else(|_| "default".to_string());

    // Strip a leading `-s <serial>` (device selector) so pattern
    // matching below is uniform. We stash the serial for verbs that
    // want to echo it back (`shell` output includes it, e.g. for
    // debugging).
    let (serial, rest) = strip_serial(&args);

    match rest.as_slice() {
        // ── daemon lifecycle ────────────────────────────────────────
        // These are called by `kill_adb` and by adb clients on
        // demand. All succeed silently.
        [c] if c == "kill-server" || c == "start-server" => ExitCode::SUCCESS,

        // ── device listing ──────────────────────────────────────────
        // `adb devices`. Metabook parses lines like
        //   emulator-5554\tdevice
        //   emulator-5556\toffline
        // The header line "List of devices attached" is skipped by
        // `get_devices` (`.lines().skip(1)`).
        [c] if c == "devices" => {
            let out = devices_stdout(&fixture);
            print!("{out}");
            ExitCode::SUCCESS
        }

        // ── mdns ────────────────────────────────────────────────────
        // `adb mdns services`. Empty listing (no discoverable
        // devices) is fine — Metabook renders "no mdns devices".
        [a, b] if a == "mdns" && b == "services" => {
            println!("List of discovered mdns services");
            ExitCode::SUCCESS
        }

        // ── wireless connect / disconnect / pair ────────────────────
        // Metabook's `adb_connect` inspects stdout for the substrings
        // "cannot connect" and "failed" to decide `AdbOk.success`.
        [a, ip] if a == "connect" => {
            let ok = fixture != "connect_fail";
            if ok {
                println!("connected to {ip}");
            } else {
                println!("failed to connect to {ip}: cannot connect (fake)");
            }
            ExitCode::SUCCESS
        }
        [a, ip] if a == "disconnect" => {
            println!("disconnected {ip}");
            ExitCode::SUCCESS
        }
        [a, ip, code] if a == "pair" => {
            let ok = fixture != "pair_fail";
            if ok {
                println!("Successfully paired to {ip} [guid=fake-{code}]");
            } else {
                println!("Failed: could not pair with {ip} (fake)");
            }
            ExitCode::SUCCESS
        }

        // ── shell ───────────────────────────────────────────────────
        // Metabook drives adb shell for:
        //   getprop ro.product.model  → device model probe
        //   input tap / swipe / text  → direct input (currently NOT
        //                              routed through adb — via scrcpy
        //                              control socket instead; only
        //                              Rhai bindings hit this)
        //   wm size / dumpsys ...     → resolve_coord, etc.
        // A sensible-looking stdout keeps the parsers happy.
        [head, ..] if head == "shell" => {
            let sub = &rest[1..];
            print!("{}", shell_stdout(sub, &serial, &fixture));
            ExitCode::SUCCESS
        }

        // ── push / install ──────────────────────────────────────────
        // Return the shape that `SystemAdb::push`/`install_apk`'s
        // `map_output` interprets as success (exit 0, non-error
        // stdout is fine).
        [head, ..] if head == "push" => {
            println!("[100%] fake push complete");
            ExitCode::SUCCESS
        }
        [head, ..] if head == "install" => {
            println!("Success");
            ExitCode::SUCCESS
        }

        // ── forward ─────────────────────────────────────────────────
        // Metabook uses `forward tcp:<host_port> <remote_socket>`
        // for the scrcpy control socket and `forward --remove` on
        // teardown.
        //
        // For the ADD path we spawn a detached child running our own
        // `__socket-daemon <port>` mode — it binds the port and
        // impersonates scrcpy-server so the two subsequent
        // `TcpStream::connect(127.0.0.1:port)` calls from Metabook
        // (video + control) actually succeed. Parent returns exit 0
        // immediately (real `adb forward` is fire-and-forget).
        //
        // `--remove` is a no-op: real adb tears down the forward
        // mapping, but here the daemon holds the socket, and it
        // dies naturally when the video/control connections close —
        // or gets swept by `taskkill /F /IM fake-adb.exe /T` in
        // wdio's afterSession hook.
        [head, sub @ ..] if head == "forward" => {
            if let Some(port) = parse_forward_add_port(sub) {
                if let Err(e) = spawn_socket_daemon(port) {
                    // Fail loudly. Prior revision returned SUCCESS
                    // here and let the subsequent TcpStream::connect
                    // race — which surfaced as a silent 15s
                    // peek-probe timeout in Metabook with no
                    // diagnostic in the CI log. Exiting non-zero
                    // makes `SystemAdb::forward_tcp` return a failed
                    // `Output`, which `ScrcpyServer::start` maps to
                    // `AppError::AdbCli(...)` with the stderr text
                    // preserved. Message goes to fake-adb's own
                    // stderr, which mirror.rs surfaces via the
                    // mirror-error overlay.
                    eprintln!("[fake-adb] spawn socket daemon for {port} failed: {e}");
                    return ExitCode::FAILURE;
                }
            }
            ExitCode::SUCCESS
        }

        // ── screencap ───────────────────────────────────────────────
        // `exec-out screencap -p`. Emit the 8-byte PNG magic so any
        // "looks like a PNG" check downstream is satisfied. Do NOT
        // synthesize a real PNG — Metabook's screencap consumers
        // may treat malformed images as an error, in which case add
        // a proper 1x1 PNG here.
        [head, ..] if head == "exec-out" => {
            let png_magic: &[u8] = &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
            let _ = std::io::stdout().write_all(png_magic);
            ExitCode::SUCCESS
        }

        // Fallback: unknown argv. Silent success — a strict fail here
        // would surface every un-mocked adb subcommand as a red spec.
        // Tighten to non-zero if you'd rather diagnose than paper
        // over.
        _ => {
            eprintln!("[fake-adb] unmatched argv (serial={serial:?}): {rest:?}");
            ExitCode::SUCCESS
        }
    }
}

/// If `args` begins with `-s <serial>`, return `(Some(serial), rest)`;
/// else `(None, args cloned)`.
fn strip_serial(args: &[String]) -> (Option<String>, Vec<String>) {
    if args.len() >= 2 && args[0] == "-s" {
        (Some(args[1].clone()), args[2..].to_vec())
    } else {
        (None, args.to_vec())
    }
}

/// Stdout for `adb devices`. Metabook's `get_devices` parses lines
/// containing `\tdevice` or `\toffline`, so the exact spacing must
/// use tabs.
fn devices_stdout(fixture: &str) -> String {
    match fixture {
        "empty" => "List of devices attached\n".into(),
        "one_offline" => {
            "List of devices attached\nemulator-5554\tdevice\nemulator-5556\toffline\n"
                .into()
        }
        // "default" and unknowns → two online devices, which is what
        // `boot.spec.ts` asserts on.
        _ => "List of devices attached\nemulator-5554\tdevice\nemulator-5556\tdevice\n"
            .into(),
    }
}

/// Stdout for `adb shell <cmd...>`.
fn shell_stdout(sub: &[String], serial: &Option<String>, _fixture: &str) -> String {
    let joined = sub
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" ");
    match joined.as_str() {
        "getprop ro.product.model" => "Pixel 7 (fake)\n".into(),
        "wm size" => "Physical size: 1080x2400\n".into(),
        s if s.starts_with("input ") => String::new(),
        // Fallback: empty stdout, success — mirrors real adb's silent
        // success for many admin-shell commands.
        _ => {
            eprintln!(
                "[fake-adb] shell fallthrough (serial={serial:?}): {joined}"
            );
            String::new()
        }
    }
}

// ── Scrcpy control-socket daemon ──────────────────────────────────

/// Absolute path to the jsonl file the daemon appends parsed control
/// frames to. Specs read this to assert input round-trip.
fn jsonl_path() -> PathBuf {
    let dir = env::var_os("TEMP")
        .or_else(|| env::var_os("TMP"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    dir.join("fake-scrcpy-events.jsonl")
}

/// Parse the port out of the `adb forward` add form. Ignores the
/// `--remove` and `--list` subforms.
///
/// Real adb accepts several `forward` shapes; Metabook only issues
/// `forward tcp:<port> localabstract:<name>` in the mirror path
/// (see `src-tauri/src/domain/scrcpy_server.rs::start`).
fn parse_forward_add_port(sub: &[String]) -> Option<u16> {
    // Skip `--remove` / `--remove-all` / `--list` and anything that
    // doesn't look like the add form.
    if sub.iter().any(|s| s == "--remove" || s == "--remove-all" || s == "--list") {
        return None;
    }
    // Find the first `tcp:<n>` argument.
    for s in sub {
        if let Some(rest) = s.strip_prefix("tcp:") {
            if let Ok(p) = rest.parse::<u16>() {
                return Some(p);
            }
        }
    }
    None
}

/// Spawn `fake-adb __socket-daemon <port>` as a detached child so it
/// outlives this fire-and-forget `adb forward` invocation, then wait
/// synchronously for the child to signal that its `TcpListener` is
/// bound. The synchronisation matters: the caller (Metabook's
/// `ScrcpyServer::start`) immediately opens a `TcpStream::connect` to
/// the same port with a 300ms per-attempt timeout inside a 15s
/// peek-probe budget — if the daemon hasn't bound yet, the first
/// connect races the bind and often loses.
///
/// # Windows creation flags
///
/// Only `CREATE_NO_WINDOW` (0x08000000) is set. An earlier revision
/// ORed in `DETACHED_PROCESS` (0x00000008) too; that combo silently
/// misbehaved under gsudo's de-elevated shell on the windows-latest
/// CI runner — `spawn()` returned Ok but the child never bound the
/// listener. `CREATE_NO_WINDOW` alone plus `Stdio::null()` on all
/// three fds is enough to make the child fully detached from the
/// console; the parent exiting doesn't kill the child.
///
/// # Bind synchronisation
///
/// We pipe the child's stderr and read one line ("listening on ..."
/// on success, any other diagnostic on failure), with a 1s cap. The
/// pipe is dropped after — the daemon's subsequent `eprintln!`s go
/// to the closed pipe and are silently dropped (Rust println/eprintln
/// don't propagate broken-pipe errors past the syscall).
///
/// Non-Windows: same handshake, no creation flags.
fn spawn_socket_daemon(port: u16) -> std::io::Result<()> {
    let exe = env::current_exe()?;
    let mut cmd = Command::new(exe);
    cmd.arg(SOCKET_DAEMON_ARGV)
        .arg(port.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        // Pipe stderr so we can synchronise on the "listening on ..."
        // line the daemon prints right after a successful bind. The
        // pipe stays open only until we've read one line; after that
        // we drop the child handle and the pipe closes on our side.
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn()?;
    let stderr = child.stderr.take().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::Other, "child stderr not piped")
    })?;

    // Read the daemon's first stderr line with a 1s cap. Success
    // signal: line contains "listening on". Anything else — including
    // an early EOF (child crashed before printing) — is a failure.
    //
    // `BufReader::read_line` blocks; we bound wall-clock via a
    // background thread + `Instant::now()` on the main path. Rust's
    // stdlib has no timeout-read on pipes, and pulling in a runtime
    // for a single line is overkill.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let result = BufReader::new(stderr).read_line(&mut line);
        let _ = tx.send(result.map(|_| line));
    });

    let deadline = Instant::now() + Duration::from_secs(1);
    let outcome = loop {
        match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(res) => break res,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if Instant::now() >= deadline {
                    // No line within budget. The child MAY still be
                    // fine (maybe stderr got buffered) but reporting
                    // failure here makes the forward command exit
                    // non-zero, which surfaces at the Metabook side
                    // as AppError::AdbCli — infinitely preferable to
                    // a silent 15s peek-probe timeout.
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        format!("daemon bind on :{port} did not signal within 1s"),
                    ));
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "daemon stderr reader thread disconnected",
                ));
            }
        }
    };

    match outcome {
        Ok(line) if line.contains("listening on") => Ok(()),
        Ok(line) => Err(std::io::Error::new(
            std::io::ErrorKind::Other,
            format!("daemon first stderr line was not a listening signal: {line:?}"),
        )),
        Err(e) => Err(e),
    }
}

/// Bind `127.0.0.1:<port>`, accept the video connection, hand it a
/// synthesized codec-id + session header so Metabook's demuxer
/// proceeds to open the control connection, then loop parsing control
/// frames into `%TEMP%\fake-scrcpy-events.jsonl` until the client
/// closes or emits a message type this parser doesn't handle.
///
/// Screen size (1080×2400) matches `fake-adb shell wm size`. If a
/// spec ever needs a different size, extend the parser to read a
/// fixture env var.
fn run_socket_daemon(port: u16) -> ExitCode {
    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("[fake-adb daemon] bind {port} failed: {e}");
            return ExitCode::FAILURE;
        }
    };
    eprintln!("[fake-adb daemon] listening on 127.0.0.1:{port}");

    // ── accept #1: video ─────────────────────────────────────────
    // Metabook's `start_mirror_stream` reads:
    //   [0..4]   codec_id (u32 BE) — value ignored, we send zeroes
    //   [0..12]  session header, MSB of byte 0 must be 1
    //   [4..8]   width (u32 BE)
    //   [8..12]  height (u32 BE)
    let (mut video, _addr) = match listener.accept() {
        Ok(pair) => pair,
        Err(e) => {
            eprintln!("[fake-adb daemon] video accept failed: {e}");
            return ExitCode::FAILURE;
        }
    };
    let mut hdr = [0u8; 16];
    // codec id (bytes 0..4) — zero is fine, Metabook only logs it.
    // session header (bytes 4..16):
    //   byte 4: 0x80 (MSB=1)  → signals "session packet"
    //   bytes 8..12: width  = 1080 = 0x00_00_04_38
    //   bytes 12..16: height = 2400 = 0x00_00_09_60
    hdr[4] = 0x80;
    hdr[8..12].copy_from_slice(&1080u32.to_be_bytes());
    hdr[12..16].copy_from_slice(&2400u32.to_be_bytes());
    if let Err(e) = video.write_all(&hdr) {
        eprintln!("[fake-adb daemon] video header write failed: {e}");
        return ExitCode::FAILURE;
    }
    // Deliberately leak the video stream: keeping it open lets
    // Metabook's frame-reader loop sit blocked on read_exact instead
    // of tearing down the whole session on EOF. The daemon process
    // dies via taskkill in wdio afterSession, taking the stream with
    // it.
    std::mem::forget(video);

    // ── accept #2: control ──────────────────────────────────────
    let (mut ctrl, _addr) = match listener.accept() {
        Ok(pair) => pair,
        Err(e) => {
            eprintln!("[fake-adb daemon] control accept failed: {e}");
            return ExitCode::FAILURE;
        }
    };

    let events_path = jsonl_path();
    let mut file = match OpenOptions::new()
        .create(true)
        .append(true)
        .open(&events_path)
    {
        Ok(f) => f,
        Err(e) => {
            eprintln!(
                "[fake-adb daemon] open {} failed: {e}",
                events_path.display()
            );
            return ExitCode::FAILURE;
        }
    };
    eprintln!(
        "[fake-adb daemon] appending events to {}",
        events_path.display()
    );

    // Message type IDs — mirror the discriminants of
    // `ScrcpyControlMsgType` in `src-tauri/src/scrcpy/control_msg.rs`.
    // Only InjectTouchEvent (2) is parsed today; other types break
    // the loop with a diagnostic. Extend when a spec needs it.
    const MSG_INJECT_TOUCH_EVENT: u8 = 2;

    loop {
        let mut ty = [0u8; 1];
        match ctrl.read_exact(&mut ty) {
            Ok(()) => {}
            Err(e) => {
                eprintln!("[fake-adb daemon] ctrl read type: {e}");
                break;
            }
        }
        match ty[0] {
            MSG_INJECT_TOUCH_EVENT => {
                // Full frame is 32 bytes; we've already read 1.
                let mut rest = [0u8; 31];
                if let Err(e) = ctrl.read_exact(&mut rest) {
                    eprintln!("[fake-adb daemon] ctrl read touch body: {e}");
                    break;
                }
                let action = rest[0];
                let pointer_id = u64::from_be_bytes(rest[1..9].try_into().unwrap());
                let x = i32::from_be_bytes(rest[9..13].try_into().unwrap());
                let y = i32::from_be_bytes(rest[13..17].try_into().unwrap());
                let w = u16::from_be_bytes(rest[17..19].try_into().unwrap());
                let h = u16::from_be_bytes(rest[19..21].try_into().unwrap());
                let pressure_bits = u16::from_be_bytes(rest[21..23].try_into().unwrap());
                let action_button = u32::from_be_bytes(rest[23..27].try_into().unwrap());
                let buttons = u32::from_be_bytes(rest[27..31].try_into().unwrap());

                // Manually-formatted single-line JSON — no serde
                // dependency for a two-crate fake harness. Keys stay
                // aligned with the spec's expect.objectContaining.
                let line = format!(
                    "{{\"type\":\"InjectTouchEvent\",\"action\":{action},\"pointer_id\":{pointer_id},\"x\":{x},\"y\":{y},\"w\":{w},\"h\":{h},\"pressure_bits\":{pressure_bits},\"action_button\":{action_button},\"buttons\":{buttons}}}"
                );
                if let Err(e) = writeln!(file, "{line}") {
                    eprintln!("[fake-adb daemon] jsonl write: {e}");
                    break;
                }
                let _ = file.flush();
            }
            other => {
                // Without a length-prefix on the scrcpy wire format,
                // we can't skip an unknown message safely. Log and
                // exit — the spec MVP only sends touch events, so
                // this shouldn't fire in practice. If it does,
                // extend the match arms above.
                eprintln!("[fake-adb daemon] unhandled ctrl msg type {other} — closing");
                break;
            }
        }
    }

    ExitCode::SUCCESS
}
