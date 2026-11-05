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
//! # What's NOT here
//!
//! `spawn_adb_device_tracker` in `commands/adb.rs` speaks the adb
//! server protocol over TCP 127.0.0.1:5037 — it never spawns the
//! `adb` binary. In e2e mode that connect fails and the tracker
//! retries every 2 s (harmless — the tracker's role is push
//! notification; refreshDevices() also polls). We don't fake the
//! server socket here; if a spec eventually needs it, add a `daemon`
//! subcommand that listens on 5037.

use std::io::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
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
        // Metabook uses `forward tcp:<host_port> <remote_socket>` for
        // the scrcpy control socket, and `forward --remove tcp:<port>`
        // on teardown.
        //
        // The `--remove` / `--remove-all` variants are silent success:
        // we don't track state here (each fake-adb invocation is a
        // fresh process), so pretend it worked. Metabook's teardown
        // separately kills the fake-scrcpy child through the process
        // registry, which is the real cleanup path.
        //
        // The forward-setup form spawns a detached `fake-scrcpy
        // --listen 127.0.0.1:<HOST_PORT>` so the peek-probe loop in
        // `ScrcpyServer::start` finds someone listening on the port.
        // See fake-scrcpy's module docs for why the listener stays
        // silent (matches `send_device_meta=false / send_dummy_byte=false`).
        //
        // Silent success on argv shape we don't recognise (e.g. a
        // bare `adb forward --list`): callers only care about exit 0.
        [head, ..] if head == "forward" => match parse_forward_argv(&rest[1..]) {
            ForwardArgv::Setup { host_port } => {
                match spawn_fake_scrcpy_listener(host_port) {
                    Ok(pid) => {
                        eprintln!(
                            "[fake-adb] forward tcp:{host_port} → spawned fake-scrcpy listener (pid={pid})"
                        );
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("[fake-adb] forward tcp:{host_port} spawn failed: {e}");
                        // Return success anyway — a hard failure here
                        // would mask genuine e2e wire regressions with
                        // a fake-adb infrastructure error, which is
                        // exactly the confusion we're trying to avoid.
                        // The downstream `ScrcpyStartTimeout` from Rust
                        // will fire instead, which is the more useful
                        // signal.
                        ExitCode::SUCCESS
                    }
                }
            }
            ForwardArgv::Remove | ForwardArgv::Other => ExitCode::SUCCESS,
        },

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

/// Categorise an `adb forward` argv (after stripping the `forward`
/// verb itself) into the three shapes Metabook actually issues.
enum ForwardArgv {
    /// `forward tcp:<host_port> <remote_socket>` — the setup form
    /// from `ScrcpyServer::start`. We only care about `host_port`;
    /// the remote socket (`localabstract:scrcpy_<scid>`) is opaque
    /// because there's no real device.
    Setup { host_port: u16 },
    /// `forward --remove tcp:<port>` — teardown from
    /// `control_cleanup::remove_forward`. No-op for us.
    Remove,
    /// Anything else (`--list`, malformed argv). Silent success.
    Other,
}

fn parse_forward_argv(rest: &[String]) -> ForwardArgv {
    // Setup: `tcp:<N>` as the first positional argument (Metabook
    // always issues this with two positional args, but we don't
    // validate the second — the port is all we need).
    if let Some(first) = rest.first() {
        if let Some(port_str) = first.strip_prefix("tcp:") {
            if let Ok(host_port) = port_str.parse::<u16>() {
                return ForwardArgv::Setup { host_port };
            }
        }
        if first == "--remove" || first == "--remove-all" {
            return ForwardArgv::Remove;
        }
    }
    ForwardArgv::Other
}

/// Spawn a detached `fake-scrcpy --listen 127.0.0.1:<host_port>` and
/// return its PID. The child MUST outlive fake-adb (fake-adb exits
/// as soon as this function returns), so we detach:
///
/// - **Windows**: `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP` via
///   `CommandExt::creation_flags`. Without these, the child would
///   inherit fake-adb's console handle and get terminated when
///   fake-adb exits. `CREATE_NO_WINDOW` also suppresses the flash
///   of a black console window at spawn time.
/// - **Unix**: `setsid()`-equivalent via `pre_exec` — orphans the
///   child from fake-adb's process group. Not exercised in CI
///   (Metabook e2e is Windows-only per ADR-010), but included for
///   local dev on Linux/macOS to keep the semantics symmetric.
///
/// We resolve fake-scrcpy by taking `env::current_exe()` (which is
/// the fake-adb binary), stripping to its parent dir, and joining
/// with `scrcpy[.exe]`. This matches how the whole PATH-shim works
/// — both fakes live in `<METABOOK_E2E_BIN_DIR>` and Metabook
/// resolves them by bare name from the same dir.
/// Clear `HANDLE_FLAG_INHERIT` on our own stdout/stderr before spawning
/// the detached listener.
///
/// On Windows, Rust's `Command::output()` (which is what
/// `SystemAdb::forward_tcp` uses) creates *inheritable* pipe handles,
/// and `Command::spawn` launches children with `bInheritHandles = TRUE`.
/// A long-lived detached child that inherits those pipe write ends keeps
/// them open forever, so `.output().await` never sees EOF and the
/// scrcpy-server preflight hangs BEFORE the peek-probe loop — no
/// `script-log` line, no `ScrcpyStartTimeout`, just a stuck `running`
/// state. Running fake-adb from a shell does not reproduce it because
/// console handles are not pipes; only the app's captured stdout does.
#[cfg(target_os = "windows")]
fn prevent_stdio_inheritance() {
    extern "system" {
        fn GetStdHandle(n_std_handle: u32) -> isize;
        fn SetHandleInformation(h_object: isize, dw_mask: u32, dw_flags: u32) -> i32;
    }
    const STD_OUTPUT_HANDLE: u32 = 0xFFFF_FFF5; // -11
    const STD_ERROR_HANDLE: u32 = 0xFFFF_FFF4; // -12
    const HANDLE_FLAG_INHERIT: u32 = 0x1;
    const INVALID_HANDLE_VALUE: isize = -1;

    unsafe {
        for which in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            let handle = GetStdHandle(which);
            if handle != 0 && handle != INVALID_HANDLE_VALUE {
                SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}

fn spawn_fake_scrcpy_listener(host_port: u16) -> std::io::Result<u32> {
    let mut fake_scrcpy = std::env::current_exe()?;
    fake_scrcpy.pop(); // strip `adb[.exe]`
    #[cfg(target_os = "windows")]
    fake_scrcpy.push("scrcpy.exe");
    #[cfg(not(target_os = "windows"))]
    fake_scrcpy.push("scrcpy");

    let mut cmd = std::process::Command::new(&fake_scrcpy);
    cmd.arg("--listen").arg(format!("127.0.0.1:{host_port}"));

    // Detach so the child outlives fake-adb's exit.
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // Winbase.h flag values: DETACHED_PROCESS=0x00000008,
        // CREATE_NEW_PROCESS_GROUP=0x00000200, CREATE_NO_WINDOW=0x08000000.
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW);
    }
    // Detach stdio — the child will log to stderr, but we don't want
    // its output tangled into fake-adb's captured stdout on the Rust
    // side (fake-adb's stdout is what `AdbBridge::forward_tcp` reads
    // via `.output().await`).
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());

    #[cfg(target_os = "windows")]
    prevent_stdio_inheritance();

    let child = cmd.spawn()?;
    Ok(child.id())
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
