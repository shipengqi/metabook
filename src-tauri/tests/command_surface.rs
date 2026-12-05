//! Freezes the IPC surface. Cross-checks `docs/ipc-surface.md` against the
//! runtime handler table in `src-tauri/src/lib.rs`. Any drift — a command
//! renamed, added, or removed on one side but not the other — fails this
//! test.
//!
//! This test is deliberately *textual*: it does not compile the Tauri
//! builder (which would require the app's full runtime + resources). It
//! reads the two source files as UTF-8 and extracts the command name sets
//! from each. That's fragile against unrelated formatting changes but
//! extremely cheap and does exactly one thing.
//!
//! # Sources of truth
//!
//! - Handler table: the `tauri::generate_handler![ ... ]` macro invocation
//!   inside `src/lib.rs`.
//! - Documented surface: every top-level `### <name>` heading in
//!   `docs/ipc-surface.md` (case-sensitive, no backticks).
//!
//! # Expected drift-detection failure modes
//!
//! 1. **Missing from doc**: a command name appears in the handler table but
//!    not in the doc. Add a `### <name>` section to `docs/ipc-surface.md`.
//! 2. **Missing from handler**: a command name appears in the doc but not
//!    in the handler table. Either register the command via `generate_handler!`,
//!    or delete the doc section.
//! 3. **Rename**: shows as one missing-from-doc + one missing-from-handler.
//!    Both sides need updating in the same commit.

use std::collections::BTreeSet;
use std::path::PathBuf;

/// Read `src/lib.rs` and return the set of command names listed inside the
/// `tauri::generate_handler![ ... ]` block.
///
/// The extractor is permissive: it strips whitespace, comments, and the
/// `commands::` prefix, then splits by comma.
fn commands_from_lib_rs() -> BTreeSet<String> {
    let lib_rs = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("lib.rs");
    let src = std::fs::read_to_string(&lib_rs)
        .unwrap_or_else(|e| panic!("cannot read {}: {}", lib_rs.display(), e));

    // Locate `tauri::generate_handler![` — accept minor whitespace variation.
    let start = src
        .find("generate_handler!")
        .expect("generate_handler! macro not found in lib.rs");
    let after = &src[start..];
    let open = after
        .find('[')
        .expect("generate_handler![ opening bracket not found");
    let close = after[open..]
        .find(']')
        .expect("generate_handler![...] closing bracket not found");
    let inside = &after[open + 1..open + close];

    let mut out = BTreeSet::new();
    for raw in inside.split(',') {
        // Strip line comments — the handler block sometimes has // notes.
        let no_comment = match raw.find("//") {
            Some(i) => &raw[..i],
            None => raw,
        };
        let name = no_comment.trim();
        if name.is_empty() {
            continue;
        }
        // Strip module prefix (`commands::foo` → `foo`).
        let bare = name.rsplit("::").next().unwrap_or(name).trim();
        if !bare.is_empty() {
            out.insert(bare.to_string());
        }
    }
    out
}

/// Read `docs/ipc-surface.md` and return the set of command names,
/// extracted from every `### <name>` heading whose name matches a valid
/// Rust identifier.
fn commands_from_ipc_surface_md() -> BTreeSet<String> {
    let md = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .join("docs")
        .join("ipc-surface.md");
    let src = std::fs::read_to_string(&md)
        .unwrap_or_else(|e| panic!("cannot read {}: {}", md.display(), e));

    let mut out = BTreeSet::new();
    for line in src.lines() {
        // Match `### <name>` at start of line (not `####` or deeper).
        // The name may be wrapped in backticks (`### \`foo\``) or bare
        // (`### foo`). Strip surrounding backticks/spaces before validation.
        if let Some(rest) = line.strip_prefix("### ") {
            let trimmed = rest.trim();
            let name = trimmed.trim_matches('`').trim();
            if is_rust_ident(name) {
                out.insert(name.to_string());
            }
        }
    }
    out
}

fn is_rust_ident(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let mut chars = s.chars();
    let first = chars.next().unwrap();
    if !(first.is_ascii_alphabetic() || first == '_') {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[test]
fn ipc_surface_matches_handler_table() {
    let handlers = commands_from_lib_rs();
    let docs = commands_from_ipc_surface_md();

    let missing_from_docs: Vec<_> = handlers.difference(&docs).cloned().collect();
    let missing_from_handlers: Vec<_> = docs.difference(&handlers).cloned().collect();

    if !missing_from_docs.is_empty() || !missing_from_handlers.is_empty() {
        let mut msg = String::from(
            "\n\n**IPC surface drift detected**. docs/ipc-surface.md and src/lib.rs disagree.\n",
        );
        if !missing_from_docs.is_empty() {
            msg.push_str("\nCommands registered in lib.rs but not documented:\n");
            for c in &missing_from_docs {
                msg.push_str(&format!("  - {c}\n"));
            }
            msg.push_str("→ Add a `### <name>` section to docs/ipc-surface.md.\n");
        }
        if !missing_from_handlers.is_empty() {
            msg.push_str("\nCommands documented but not registered in lib.rs:\n");
            for c in &missing_from_handlers {
                msg.push_str(&format!("  - {c}\n"));
            }
            msg.push_str(
                "→ Either add the handler via generate_handler! or remove the doc entry.\n",
            );
        }
        msg.push_str(&format!(
            "\nCurrent counts: handlers={}, docs={}.\n",
            handlers.len(),
            docs.len()
        ));
        panic!("{msg}");
    }
}

#[test]
fn ipc_surface_has_expected_size() {
    // Sanity guard: if either extractor returns 0, something is very wrong.
    let handlers = commands_from_lib_rs();
    let docs = commands_from_ipc_surface_md();
    assert!(
        handlers.len() >= 30,
        "expected ≥30 handlers registered, got {}",
        handlers.len()
    );
    assert!(
        docs.len() >= 30,
        "expected ≥30 documented commands, got {}",
        docs.len()
    );
}

/// PR-14: state types (`ScrcpyState`, `ControlState`, `MirrorState`,
/// `ScriptState`, `MirrorStreamEntry`) no longer exist. This test
/// walks `src/domain/` for any lingering references to those names —
/// if one shows up in a future refactor, this test catches it before
/// runtime.
///
/// **Scope**: state-type reverse dependencies only. Helper-function
/// back-edges to `commands::input::send_hid_*`,
/// `commands::mirror::ensure_control_alive_with_app`, and
/// `commands::script::run_control_op` remain (they're not adb
/// operations — see `domain/scripts/bindings/mod.rs`). ADB-related
/// back-edges (`create_command("adb"...)` / `create_std_command` /
/// `screencap_device`) were severed in PR-11a and are enforced by
/// [`no_domain_reverse_deps_on_adb_command_helpers`] below.
#[test]
fn no_domain_reverse_deps_on_legacy_state_types() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("domain");
    // Names of the deleted state types. If any of these appear in a
    // domain source file as anything other than a doc-comment reference,
    // we have a live reverse dependency and PR-14 slipped.
    let banned = [
        "ScrcpyState",
        "ControlState",
        "MirrorState",
        "ScriptState",
        "MirrorStreamEntry",
    ];

    let mut hits: Vec<(String, u32, String)> = Vec::new();
    walk_rust_sources(&root, &mut |path, source| {
        for (lineno, line) in source.lines().enumerate() {
            let trimmed = line.trim_start();
            // Skip doc-comment mentions — they're historical narrative,
            // not live imports. Any real Rust code path that references
            // one of these names starts without `//`.
            if trimmed.starts_with("//") {
                continue;
            }
            for name in &banned {
                if line.contains(name) {
                    hits.push((
                        path.to_string_lossy().into_owned(),
                        (lineno + 1) as u32,
                        line.to_string(),
                    ));
                }
            }
        }
    });

    if !hits.is_empty() {
        let mut msg = String::from(
            "PR-14 reverse-dependency drift: `domain/` sources reference a\ndeleted legacy state type. All of these must move to `DeviceRegistry`\nor `crate::domain::scripts::state::ScriptRuns`:\n\n",
        );
        for (path, line, text) in &hits {
            msg.push_str(&format!("  {path}:{line}\n    {}\n", text.trim()));
        }
        panic!("{msg}");
    }
}

/// PR-11a: adb helper-function back-edges (`create_command("adb"...)`,
/// `create_std_command("adb"...)`, `commands::adb::screencap_device`,
/// `commands::create_command`, `commands::create_std_command`,
/// `commands::get_binary_path`) are severed from `src/domain/`.
///
/// PR-11b: extends scope from `src/domain/` to the whole `src/` tree,
/// so `src/commands/mirror.rs` (previously the biggest raw-adb caller
/// outside `commands/adb.rs`) is now covered. Exemptions:
///
/// - `src/commands/mod.rs` — DEFINES `create_command` and helpers.
/// - `src/domain/adb.rs` — DEFINES `SystemAdb::cmd()`, the sole
///   legitimate `TokioCommand::new` in production.
/// - Files matched by the sentinel comment scheme
///   `// PR-11B-LINT-EXEMPT-BEGIN: <reason>` … `// PR-11B-LINT-EXEMPT-END`.
///   Currently: 4 handlers in `commands/adb.rs` (`get_devices`,
///   `get_mdns_devices`, `run_terminal_command`) plus the
///   taskkill/pkill fallback block inside `kill_adb`.
///
/// Non-adb back-edges (`send_hid_*`, `ensure_control_alive_with_app`,
/// `run_control_op`) are deliberately NOT banned here — they need
/// their own trait seams (`ControlChannel`, `ScrcpyServer`) to be
/// severed cleanly, and forbidding them now would break the build.
#[test]
fn no_domain_reverse_deps_on_adb_command_helpers() {
    let src_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");

    // Substrings that indicate a raw adb spawn or a reach-in on the
    // pre-PR-11a helper functions. Matched line-wise, excluding doc
    // comments (`//`-prefixed lines).
    let banned: &[&str] = &[
        // Raw adb spawn patterns.
        "create_command(\"adb\"",
        "create_command(&adb",
        "create_std_command(\"adb\"",
        "create_std_command(&adb",
        // Direct reach-in on the command layer's helpers.
        "commands::adb::screencap_device",
        "crate::commands::adb::",
        "crate::commands::create_command",
        "crate::commands::create_std_command",
        "crate::commands::get_binary_path",
    ];

    // Files where these patterns DEFINE the very helpers we ban — not
    // reverse-deps. Skipped wholesale.
    let file_allowlist: &[&str] = &[
        // `create_command` / `create_std_command` / `get_binary_path`
        // are defined here.
        "commands/mod.rs",
        // `SystemAdb::cmd()` is the one legitimate `TokioCommand::new`
        // and defines the trait; every match here is intentional.
        "domain/adb.rs",
    ];

    let begin_sentinel = "PR-11B-LINT-EXEMPT-BEGIN";
    let end_sentinel = "PR-11B-LINT-EXEMPT-END";

    let mut hits: Vec<(String, u32, String)> = Vec::new();
    walk_rust_sources(&src_root, &mut |path, source| {
        // Normalise the file path to forward-slash suffix for
        // cross-platform comparison against `file_allowlist`.
        let path_str = path.to_string_lossy().replace('\\', "/");
        if file_allowlist
            .iter()
            .any(|suffix| path_str.ends_with(suffix))
        {
            return;
        }
        let mut inside_sentinel = false;
        for (lineno, line) in source.lines().enumerate() {
            if line.contains(begin_sentinel) {
                inside_sentinel = true;
                continue;
            }
            if line.contains(end_sentinel) {
                inside_sentinel = false;
                continue;
            }
            if inside_sentinel {
                continue;
            }
            let trimmed = line.trim_start();
            // Skip doc-comment mentions — they're historical narrative.
            if trimmed.starts_with("//") {
                continue;
            }
            for pat in banned {
                if line.contains(pat) {
                    hits.push((
                        path.to_string_lossy().into_owned(),
                        (lineno + 1) as u32,
                        line.to_string(),
                    ));
                }
            }
        }
    });

    if !hits.is_empty() {
        let mut msg = String::from(
            "PR-11b reverse-dependency drift: `src/` sources reference a\nraw adb spawn or a `commands::` helper that was severed in PR-11a/b.\nAll of these must route through `AdbBridge` via Tauri State\n(`app.state::<AdbState>()`). See `docs/adr/ADR-008-adb-bridge-trait.md`\n§'Amendment: PR-11a/PR-11b'.\n\nIf a raw spawn is intentional (e.g. a user-CLI passthrough that\ncan't route through the bridge), wrap it in\n`// PR-11B-LINT-EXEMPT-BEGIN: <reason>` … `// PR-11B-LINT-EXEMPT-END`\nsentinels — the lint will then skip those lines.\n\n",
        );
        for (path, line, text) in &hits {
            msg.push_str(&format!("  {path}:{line}\n    {}\n", text.trim()));
        }
        panic!("{msg}");
    }
}

/// PR-18: enforces the AppError migration. Every `#[tauri::command]`
/// in `src-tauri/src/` must return `AppResult<T>` (or a Style-N
/// signature without an error component — `String`, `()`, `(u32,u32)`).
/// The legacy stringly-typed / raw-`Value` return types are banned.
///
/// This test walks each `#[tauri::command]` attribute and checks the
/// signature line that follows. Legitimate exemptions:
///
/// - `String` — infallible return (`get_app_version`).
/// - `()` unit — infallible fire-and-forget (`close_splashscreen`).
/// - `(u32, u32)` — tuple return (`get_stream_size`, treats missing
///   device as a `(0, 0)` sentinel rather than an error).
///
/// Any other non-`AppResult` return type — `serde_json::Value`,
/// `Result<T, String>`, `Result<serde_json::Value, String>` — is a
/// legacy envelope that PR-18 was supposed to eliminate.
#[test]
fn every_tauri_command_returns_appresult_or_style_n() {
    let src_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");

    // Style-N exemptions: infallible or tuple-return commands.
    // Match the FULL return-type substring so we don't accidentally
    // pass `-> Stringly` etc.
    let style_n_return_types = &[
        "-> String",
        "-> (u32, u32)",
        // The two `lib.rs` inline commands: `get_app_version` returns
        // `String` (already covered above); `close_splashscreen` has no
        // `->` (unit return). Match by the fn header instead.
    ];

    // Commands with no `->` at all (unit return). Match by fn name.
    let unit_return_commands = &["close_splashscreen"];

    let mut violations: Vec<(String, u32, String)> = Vec::new();

    walk_rust_sources(&src_root, &mut |path, source| {
        let path_str = path.to_string_lossy().replace('\\', "/");
        // Only scan files under commands/ or lib.rs itself.
        if !path_str.contains("/commands/") && !path_str.ends_with("/lib.rs") {
            return;
        }

        let lines: Vec<&str> = source.lines().collect();
        for (idx, line) in lines.iter().enumerate() {
            if line.trim() != "#[tauri::command]" {
                continue;
            }
            // Find the `pub ... fn NAME(...) -> ...` signature. It may span
            // multiple lines when args wrap. Concatenate until we hit a
            // `{` or `;` — but only when those appear in CODE, not in a
            // trailing line comment. mirror.rs::start_mirror_stream has
            // an argument-line comment reading "…passes it here; Rust …"
            // which used to terminate the walker prematurely.
            let mut sig = String::new();
            let mut j = idx + 1;
            while j < lines.len() {
                sig.push_str(lines[j]);
                sig.push(' ');
                // Strip a `//`-tail before checking for `{` / `;`.
                let code = match lines[j].find("//") {
                    Some(pos) => &lines[j][..pos],
                    None => lines[j],
                };
                if code.contains('{') || code.contains(';') {
                    break;
                }
                j += 1;
            }

            // Unit-return commands: check the fn name and pass if listed.
            let is_unit_return = unit_return_commands
                .iter()
                .any(|name| sig.contains(&format!("fn {}(", name)));

            let has_appresult = sig.contains("-> AppResult<");
            let has_style_n = style_n_return_types.iter().any(|ret| sig.contains(ret));

            if !has_appresult && !has_style_n && !is_unit_return {
                let name_start = sig.find("fn ").map(|i| i + 3).unwrap_or(0);
                let name_end = sig[name_start..]
                    .find('(')
                    .map(|i| name_start + i)
                    .unwrap_or(name_start);
                let fn_name = sig[name_start..name_end].trim().to_string();
                violations.push((
                    path.to_string_lossy().into_owned(),
                    (idx + 1) as u32,
                    format!("{}: {}", fn_name, sig.trim()),
                ));
            }
        }
    });

    if !violations.is_empty() {
        let mut msg = String::from(
            "PR-18 drift: `#[tauri::command]` functions that don't return\n`AppResult<T>` (or a Style-N exemption).\n\nAll IPC commands must return `AppResult<T>` where `T` is a domain\ntype (typically a struct in `commands/wire.rs`). Err = AppError,\nserialised as `{kind, message}` — see docs/adr/ADR-005 with the\nPR-18 Amendment.\n\n",
        );
        for (path, line, sig) in &violations {
            msg.push_str(&format!("  {path}:{line}\n    {sig}\n"));
        }
        panic!("{msg}");
    }
}

/// PR-18: `.map_err(|e| e.to_string())` was the sentinel of legacy
/// stringly-typed error propagation. After the migration, no
/// `#[tauri::command]` body should contain it — every `?` in a
/// command body should either route through a `From<E> for AppError`
/// impl or use `.map_err(AppError::X)` with a specific variant.
///
/// # Scope
///
/// This lint is scoped to `#[tauri::command]` function bodies only.
/// Private helpers under `commands/*.rs` that return `Result<T, String>`
/// for Rhai-boundary reasons (Rhai's `Box<rhai::EvalAltResult>`
/// implements `From<String>`) are exempt:
///
/// - `commands/input.rs`: `find_free_port`, `send_hid_tap`,
///   `send_hid_swipe`, `get_control_tx`
/// - `commands/mirror.rs`: `find_free_port`, `start_server_and_connect`,
///   `ensure_control_alive_with_app`
/// - `commands/script.rs`: `run_control_op`
///
/// These are called from Rhai bindings under `domain/scripts/bindings/`
/// and forcing them to `AppResult` would ripple across ~30 binding
/// closures. The command-layer wrappers convert at the seam.
#[test]
fn no_stringly_error_erasure_in_command_bodies() {
    let commands_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("commands");

    // Match the canonical erasure pattern only. Anything more exotic
    // (`.map_err(|e| format!("...: {}", e))`) is not banned here —
    // those are often intentional context-adding wrappers that should
    // migrate to specific AppError variants as follow-up work.
    let banned = ".map_err(|e| e.to_string())";

    let mut hits: Vec<(String, u32, String)> = Vec::new();
    walk_rust_sources(&commands_root, &mut |path, source| {
        // Track whether we're currently inside a #[tauri::command] fn.
        // Simple brace-depth tracker: enter on `{` following the fn
        // signature after a `#[tauri::command]` attribute; exit when
        // the depth returns to zero.
        let lines: Vec<&str> = source.lines().collect();
        let mut i = 0;
        while i < lines.len() {
            if lines[i].trim() != "#[tauri::command]" {
                i += 1;
                continue;
            }
            // Skip forward to the opening `{`.
            let mut j = i + 1;
            while j < lines.len() && !lines[j].contains('{') {
                j += 1;
            }
            if j >= lines.len() {
                break;
            }
            // Now scan from `j` until brace depth returns to 0.
            let mut depth: i32 = 0;
            let mut k = j;
            while k < lines.len() {
                for ch in lines[k].chars() {
                    match ch {
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => {}
                    }
                }
                let trimmed = lines[k].trim_start();
                if !trimmed.starts_with("//") && lines[k].contains(banned) {
                    hits.push((
                        path.to_string_lossy().into_owned(),
                        (k + 1) as u32,
                        lines[k].to_string(),
                    ));
                }
                if depth <= 0 {
                    break;
                }
                k += 1;
            }
            i = k + 1;
        }
    });

    if !hits.is_empty() {
        let mut msg = String::from(
            "PR-18 drift: `.map_err(|e| e.to_string())` inside a\n`#[tauri::command]` body.\n\nEvery `?` in a command body must route through a `From<E> for AppError`\nimpl (io / reqwest / zip / broadcast / tokio-timeout / tauri) or use\n`.map_err(AppError::X)` with a specific variant. Private helpers can\nkeep the String surface for Rhai-boundary reasons — see this test's\ndocstring for the exempted names.\n\n",
        );
        for (path, line, text) in &hits {
            msg.push_str(&format!("  {path}:{line}\n    {}\n", text.trim()));
        }
        panic!("{msg}");
    }
}

/// Recursively walk `.rs` files under `root`, calling `f(path, source)`.
fn walk_rust_sources(root: &std::path::Path, f: &mut dyn FnMut(&std::path::Path, &str)) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_rust_sources(&path, f);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            let Ok(source) = std::fs::read_to_string(&path) else {
                continue;
            };
            f(&path, &source);
        }
    }
}

/// Coordinated API key contract: Rust-only endpoint and injected window authority.
#[test]
fn user_api_key_commands_have_safe_argument_surface() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let source = std::fs::read_to_string(root.join("src/commands/api_key.rs")).unwrap();
    for command in [
        "get_api_key_status",
        "set_api_key",
        "validate_api_key",
        "validate_api_key_candidate",
        "delete_api_key",
    ] {
        assert!(commands_from_lib_rs().contains(command));
        assert!(commands_from_ipc_surface_md().contains(command));
        let signature = source
            .split(&format!("pub async fn {command}("))
            .nth(1)
            .unwrap()
            .split('{')
            .next()
            .unwrap();
        assert!(signature.contains("WebviewWindow"));
        assert!(signature.contains("State<'_, ApiKeyService>"));
        assert!(!signature.contains("url:"));
        assert_eq!(
            signature.contains("api_key: String"),
            command == "set_api_key" || command == "validate_api_key_candidate"
        );
    }
    assert_eq!(source.matches("require_main(window.label())?;").count(), 5);
    let legacy = std::fs::read_to_string(root.join("src/commands/adb.rs")).unwrap();
    assert!(!legacy.contains("fn validate_api_key"));
}

#[test]
fn api_key_domain_has_no_body_read_or_logging_paths() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for file in ["src/domain/api_key.rs", "src/commands/api_key.rs"] {
        let source = std::fs::read_to_string(root.join(file)).unwrap();
        for forbidden in [
            ".text()",
            "response.bytes()",
            "println!",
            "eprintln!",
            "dbg!",
            "log::",
            "tracing::",
        ] {
            assert!(
                !source.contains(forbidden),
                "unsafe API key path: {file}: {forbidden}"
            );
        }
    }
}

// ─── Emitted event payload contract ──────────────────────────────────────────
//
// `ipc_surface_matches_handler_table` freezes the *command* surface but
// only parses `### ` headings, so the "Emitted events" table had no test
// at all — and drifted in six rows at once. This test makes the table,
// the Rust `emit(...)` payloads, and the TS `listen<...>` generics agree
// on one golden description of each event.
//
// Deliberately textual, like the rest of this file: no Tauri runtime, no
// TypeScript parser, no extra dependencies.

#[derive(Clone, Copy, PartialEq, Eq)]
enum PayloadKind {
    Unit,
    Str,
    Obj(&'static [&'static str]),
}

struct EventRow {
    name: &'static str,
    kind: PayloadKind,
    doc_cell: &'static str,
}

fn expected_events() -> Vec<EventRow> {
    vec![
        EventRow {
            name: "scrcpy-log",
            kind: PayloadKind::Str,
            doc_cell: "`string` (newline-separated lines OK)",
        },
        EventRow {
            name: "device-list-changed",
            kind: PayloadKind::Unit,
            doc_cell: "`null` / unit `()`",
        },
        EventRow {
            name: "stream-died",
            kind: PayloadKind::Str,
            doc_cell: "`string` (device serial)",
        },
        EventRow {
            name: "stream-released",
            kind: PayloadKind::Str,
            doc_cell: "`string` (device serial)",
        },
        EventRow {
            name: "script-log",
            kind: PayloadKind::Obj(&["id", "line", "stream"]),
            doc_cell: "`{ id: string, line: string, stream: 'stdout' | 'stderr' }`",
        },
        EventRow {
            name: "script-stopped",
            kind: PayloadKind::Obj(&["id"]),
            doc_cell: "`{ id: string }`",
        },
    ]
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root")
        .to_path_buf()
}

/// Split a Markdown table row, turning `\|` back into a literal `|`.
fn md_cells(line: &str) -> Vec<String> {
    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.peek() == Some(&'|') {
            cur.push('|');
            chars.next();
        } else if c == '|' {
            cells.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    cells.push(cur.trim().to_string());
    cells
}

/// Event name → payload cell, read from the "Emitted events" section.
fn events_from_doc() -> std::collections::BTreeMap<String, String> {
    let md = repo_root().join("docs").join("ipc-surface.md");
    let src = std::fs::read_to_string(&md)
        .unwrap_or_else(|e| panic!("cannot read {}: {}", md.display(), e));

    let mut out = std::collections::BTreeMap::new();
    let mut in_section = false;
    for line in src.lines() {
        if line.starts_with("## ") {
            in_section = line.starts_with("## Emitted events");
            continue;
        }
        if !in_section {
            continue;
        }
        assert!(
            !line.starts_with("### "),
            "a `### ` heading inside the events table would be parsed as a \
             Tauri command by commands_from_ipc_surface_md()"
        );
        if line.starts_with("---") {
            break;
        }
        if !line.trim_start().starts_with('|') {
            continue;
        }
        let cells = md_cells(line);
        if cells.len() < 3 {
            continue;
        }
        // Skip the `|---|:---|` alignment row (and empty first cells).
        if cells[1].chars().all(|c| matches!(c, '-' | ':' | ' ')) {
            continue;
        }
        let name = cells[1].trim_matches('`').trim();
        if name.is_empty()
            || name == "Event"
            || !name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            continue;
        }
        out.insert(name.to_string(), cells[2].clone());
    }
    out
}

/// Text following each `emit("<event>", ...)` first argument in Rust sources.
fn rust_emit_windows(event: &str) -> Vec<String> {
    let needle = format!("\"{event}\"");
    let mut out = Vec::new();
    walk_rust_sources(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut |_path, source| {
            let mut offset = 0usize;
            while let Some(rel) = source[offset..].find(&needle) {
                let at = offset + rel;
                // The literal must be the first argument of `emit(`.
                if source[..at].trim_end().ends_with("emit(") {
                    let start = at + needle.len();
                    let mut end = (start + 1200).min(source.len());
                    while end > start && !source.is_char_boundary(end) {
                        end -= 1;
                    }
                    out.push(source[start..end].to_string());
                }
                offset = at + needle.len();
            }
        },
    );
    out
}

/// Top-level keys of the first `json!({ ... })` object in `window`.
fn json_object_keys(window: &str) -> Vec<String> {
    let Some(rel) = window.find("json!({") else {
        return Vec::new();
    };
    let open = rel + "json!({".len() - 1;
    let b = window.as_bytes();
    let mut keys = Vec::new();
    let mut depth = 0i32;
    let mut in_string = false;
    let mut string_start = 0usize;
    let mut i = open;
    while i < b.len() {
        let c = b[i];
        if in_string {
            if c == b'\\' {
                i += 2;
                continue;
            }
            if c == b'"' {
                in_string = false;
                if depth == 1 {
                    let mut j = i + 1;
                    while j < b.len() && b[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < b.len() && b[j] == b':' {
                        keys.push(window[string_start..i].to_string());
                    }
                }
            }
            i += 1;
            continue;
        }
        match c {
            b'"' => {
                in_string = true;
                string_start = i + 1;
            }
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            _ => {}
        }
        i += 1;
    }
    keys
}

fn walk_ts_sources(root: &std::path::Path, f: &mut dyn FnMut(&std::path::Path, &str)) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_ts_sources(&path, f);
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("ts") | Some("tsx")
        ) {
            if let Ok(source) = std::fs::read_to_string(&path) {
                f(&path, &source);
            }
        }
    }
}

/// Windows around each `'<event>'` string that appears near a `listen(`.
fn ts_listen_windows(event: &str) -> Vec<String> {
    let needle = format!("'{event}'");
    let mut out = Vec::new();
    walk_ts_sources(&repo_root().join("src"), &mut |_path, source| {
        let mut offset = 0usize;
        while let Some(rel) = source[offset..].find(&needle) {
            let at = offset + rel;
            let mut start = at.saturating_sub(350);
            while start > 0 && !source.is_char_boundary(start) {
                start -= 1;
            }
            let mut end = (at + needle.len() + 120).min(source.len());
            while end > at && !source.is_char_boundary(end) {
                end -= 1;
            }
            let window = &source[start..end];
            // `subscribeShared('event', …)` is the DeviceStream cards'
            // single-listener wrapper around Tauri's `listen`; it is a
            // real frontend subscription site too.
            if window.contains("listen") || window.contains("subscribeShared") {
                out.push(window.to_string());
            }
            offset = at + needle.len();
        }
    });
    out
}

#[test]
fn emitted_event_payloads_match_rust_ts_and_docs() {
    use std::collections::BTreeSet;

    let expected = expected_events();
    let documented = events_from_doc();

    let expected_names: BTreeSet<&str> = expected.iter().map(|e| e.name).collect();
    let documented_names: BTreeSet<&str> = documented.keys().map(String::as_str).collect();
    assert_eq!(
        expected_names, documented_names,
        "docs/ipc-surface.md emitted-events table is out of sync with the golden list"
    );

    for row in &expected {
        // (1) doc payload cell
        assert_eq!(
            documented.get(row.name).map(String::as_str),
            Some(row.doc_cell),
            "wrong payload shape documented for `{}`",
            row.name
        );

        // (2) Rust emit sites
        let windows = rust_emit_windows(row.name);
        assert!(
            !windows.is_empty(),
            "no Rust `emit(\"{}\", ...)` site found — a documented event must be emitted",
            row.name
        );
        if let PayloadKind::Obj(keys) = row.kind {
            let mut got = BTreeSet::new();
            for window in &windows {
                for key in json_object_keys(window) {
                    got.insert(key);
                }
            }
            let want: BTreeSet<String> = keys.iter().map(|k| k.to_string()).collect();
            assert_eq!(
                got, want,
                "Rust `{}` emit payload keys drifted from the golden set",
                row.name
            );
        }

        // (3) TS listen sites
        let listeners = ts_listen_windows(row.name);
        assert!(
            !listeners.is_empty(),
            "no frontend `listen('{}')` site found",
            row.name
        );
        if let PayloadKind::Obj(keys) = row.kind {
            let joined = listeners.join("\n");
            for key in keys {
                assert!(
                    joined.contains(key),
                    "TS listener for `{}` does not mention key `{}`",
                    row.name,
                    key
                );
            }
        }
    }

    // `scrcpy-status` is a zombie row: no Rust emitter exists.
    assert!(
        rust_emit_windows("scrcpy-status").is_empty(),
        "scrcpy-status is now emitted; add it back to the events table + golden list"
    );
}

#[test]
fn http_binding_uses_explicit_timeouts() {
    let src = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/domain/scripts/bindings/http.rs"),
    )
    .unwrap();
    assert!(
        src.contains(".connect_timeout("),
        "http binding must set an explicit connect timeout (blocking calls bypass on_progress)"
    );
    assert!(
        src.contains(".timeout("),
        "http binding must set an explicit total timeout"
    );
    assert!(
        !src.contains("Client::new()"),
        "Client::new() has only an implicit 30s total timeout and no connect timeout"
    );
}

#[test]
fn sleep_binding_validates_finite_secs() {
    let src = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/domain/scripts/bindings/device.rs"),
    )
    .unwrap();
    assert!(src.contains("MAX_SLEEP_SECS"));
    assert!(src.contains("validate_sleep_secs"));
    assert!(
        !src.contains("secs.max(0.0)"),
        "sleep must reject non-finite seconds before Duration::from_secs_f64 (release panic=abort)"
    );
}
