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
        // Metabook uses `forward tcp:<host_port> <remote_socket>`
        // for the scrcpy control socket and `forward --remove` on
        // teardown. Both silent success.
        [head, ..] if head == "forward" => ExitCode::SUCCESS,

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
