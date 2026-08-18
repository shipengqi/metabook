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
