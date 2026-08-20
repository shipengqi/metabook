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
    let lib_rs = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src").join("lib.rs");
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
            msg.push_str("→ Either add the handler via generate_handler! or remove the doc entry.\n");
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
        if file_allowlist.iter().any(|suffix| path_str.ends_with(suffix)) {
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
