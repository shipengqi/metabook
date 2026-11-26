//! Rhai bindings organised by semantic group.
//!
//! Each submodule owns a coherent set of `register_fn` calls; the top-level
//! [`register_all`] wires them onto a freshly-built engine + installs the
//! per-run hooks (`on_progress` / `on_print` / `on_debug`) that turn Rhai
//! script output into `script-log` events.
//!
//! # Groups
//!
//! - {@link client}      — client_id (stable Windows installation ID)
//! - {@link credential} — api_key (read-only, from the OS credential store)
//! - {@link device}     — device_serial, scripts_dir, sleep, rand_float,
//!   start_app, shell, screen_size, load_json
//! - {@link coord}      — coord(key), scroll_up, scroll_down
//! - {@link input}      — tap / human_tap / swipe / press / type_text /
//!   clear_and_type (all overloads)
//! - {@link screenshot} — screenshot_save, capture_burst
//! - {@link http}       — http (single 4-arg fn)
//! - {@link oss}        — oss_upload_file, oss_safe_key (capability only;
//!   credentials / bucket / endpoint are supplied by the script)
//! - {@link runtime}    — per-run context, timeouts, cancellation, injected
//!   control preflight; registers no functions of its own
//!
//! # Layering note (`domain → commands` back-edges — remaining)
//!
//! PR-11a severed the four adb-related back-edges from this module tree:
//!
//! - `bindings/device.rs::start_app` and `::shell` — previously used
//!   `commands::create_std_command("adb"...)` inline; now route through
//!   `AdbBridge::shell_output` via State.
//! - `bindings/screenshot.rs::screenshot_save` and `::capture_burst`
//!   — previously called `commands::adb::screencap_device`; now route
//!   through `AdbBridge::screencap_png` via State.
//! - `util.rs::resolve_coord` (the `getprop ro.product.model` probe)
//!   — now via `AdbBridge::shell_output`.
//! - `control_cleanup.rs::remove_forward` — now via
//!   `AdbBridge::forward_remove` (added by PR-11a as the trait's second
//!   consumer-driven method). Enforced by
//!   `tests/command_surface.rs::no_domain_reverse_deps_on_adb_command_helpers`.
//!
//! The **remaining** back-edges are non-adb concerns, intentionally
//! left in place until their own trait seams appear. See
//! [ADR-009](../../../../../docs/adr/ADR-009-bindings-back-edges-by-design.md)
//! for the full rationale and severance plan:
//!
//! - `mirror::ensure_control_alive_with_app` — control-socket
//!   liveness check + on-demand headless server start. PR-12 shipped
//!   `ScrcpyServer::start` in the domain layer, but this back-edge
//!   still exists because "check `DeviceRegistry` first, then call
//!   `start_server_and_connect`" composes state-lookup with a
//!   command-layer helper. Waits on a `ControlChannel` seam (plan
//!   §B3, tentatively PR-13+) before it can be moved into `domain/`.
//! - `input::send_hid_*` — HID events over the scrcpy control socket,
//!   need a `ControlChannel` port (plan §B3) before they can be severed.
//!   Belongs to a future PR-13+.
//! - `script::run_control_op` — MOVED into `bindings/runtime.rs`. The
//!   `ensure_control_alive_with_app` dependency is now injected via
//!   `runtime::set_control_preflight`, so the control-startup
//!   `domain -> commands` back-edge is gone. Only the two `send_hid_*`
//!   back-edges above remain.
//!
//! Do not add new back-edges without either (a) an existing trait seam
//! to route through or (b) filing the equivalent of PR-11a for the new
//! kind of operation.

pub mod client;
pub mod coord;
pub mod credential;
pub mod device;
pub mod http;
pub mod input;
pub mod oss;
pub mod runtime;
pub mod screenshot;

use rhai::{Dynamic, Engine};
use tauri::Emitter;

use crate::domain::scripts::engine::with_run_ctx;

/// Register every binding + the three run-scoped hooks onto `engine`.
///
/// Called once from `build_rhai_engine` at app startup — the resulting
/// engine is shared as `Arc<Engine>` across all script runs. All hooks
/// resolve per-run state (device serial, cancel token, run id) from
/// the thread-local `RunContext`; nothing per-run is captured here.
pub fn register_all(
    engine: &mut Engine,
    store: std::sync::Arc<dyn crate::domain::api_key::CredentialStore>,
    client_id: std::sync::Arc<String>,
) {
    // ── Cancellation hook: fires on every Rhai op (≈each VM instruction).
    // Returning `Some(err_msg)` aborts the current eval.
    engine.on_progress(|_ops| {
        with_run_ctx(|ctx| {
            if ctx.cancel.is_cancelled() {
                Some(Dynamic::from("脚本已停止"))
            } else {
                None
            }
        })
    });

    // ── print / debug → script-log events (both stdout stream).
    engine.on_print(|msg| {
        with_run_ctx(|ctx| {
            let _ = ctx.app.emit(
                "script-log",
                serde_json::json!({
                    "id": ctx.run_id, "line": msg, "stream": "stdout"
                }),
            );
        });
    });
    engine.on_debug(|msg, _, _| {
        with_run_ctx(|ctx| {
            let _ = ctx.app.emit(
                "script-log",
                serde_json::json!({
                    "id": ctx.run_id, "line": msg, "stream": "stdout"
                }),
            );
        });
    });

    // ── Fan out to the semantic groups.
    client::register(engine, client_id.clone());
    credential::register(engine, store.clone());
    device::register(engine);
    coord::register(engine);
    input::register(engine);
    screenshot::register(engine);
    http::register(engine);
    oss::register(engine, store, client_id);
}

#[cfg(test)]
mod tests {
    use rhai::Engine;
    use std::path::{Path, PathBuf};

    /// Shipped example scripts must at least parse. Function names are
    /// resolved at runtime, so compile-only cannot catch a missing binding
    /// — but it does catch syntax drift (malformed `try/catch`, template
    /// strings, loops) the moment someone edits an example.
    ///
    /// Deliberately uses a bare `Engine::new()` instead of `register_all`:
    /// calling `register_all` from a `#[cfg(test)]` module pulls in the
    /// `RunContext` thread-local and makes the whole test binary fail to
    /// load on Windows with STATUS_ENTRYPOINT_NOT_FOUND (see
    /// `domain/scripts/engine.rs`'s test note). Syntax checking does not
    /// need any registered function.
    ///
    /// `automation/dy/` is gitignored in some checkouts, so a missing file
    /// there is skipped rather than failing CI.
    #[test]
    fn shipped_examples_compile() {
        let engine = Engine::new();

        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let scripts = [
            "automation/examples/screenshot_test.rhai",
            "automation/dy/comment.rhai",
            "automation/dy/star.rhai",
            "automation/douyin/comment.rhai",
        ];

        let mut checked = 0;
        for rel in scripts {
            let path: PathBuf = root.join(rel);
            if !path.exists() {
                continue;
            }
            let src = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("cannot read {}: {}", path.display(), e));
            engine
                .compile(&src)
                .unwrap_or_else(|e| panic!("{} does not parse: {}", rel, e));
            checked += 1;
        }
        assert!(checked > 0, "no example scripts found to check");
    }

    /// Collect every name passed to `register_fn` in the binding files
    /// (excluding `mod.rs`, which holds this test's own source text).
    ///
    /// Parsing source text rather than calling `register_all` is
    /// intentional: referencing `RunContext` from a Windows test binary
    /// makes it fail to load with STATUS_ENTRYPOINT_NOT_FOUND.
    fn registered_fn_names() -> std::collections::BTreeSet<String> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/domain/scripts/bindings");
        let needle = ["register", "_fn"].concat();
        let mut names = std::collections::BTreeSet::new();

        for entry in std::fs::read_dir(&dir).expect("bindings dir must exist") {
            let path = entry.expect("dir entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            if path.file_name().and_then(|n| n.to_str()) == Some("mod.rs") {
                continue;
            }
            let src = std::fs::read_to_string(&path).unwrap();
            let mut rest = src.as_str();
            while let Some(pos) = rest.find(&needle) {
                let after = &rest[pos + needle.len()..];
                // Only `register_fn("name", ...)` counts. Prose in module
                // docs also mentions `register_fn`; require the opening
                // paren and an identifier-shaped first string so comments
                // like `"launch failed"` cannot masquerade as a binding.
                let trimmed = after.trim_start();
                if trimmed.starts_with('(') {
                    let after_paren = &trimmed[1..];
                    if let Some(open) = after_paren.find('"') {
                        let s = &after_paren[open + 1..];
                        if let Some(close) = s.find('"') {
                            let candidate = &s[..close];
                            if !candidate.is_empty()
                                && candidate
                                    .bytes()
                                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                            {
                                names.insert(candidate.to_string());
                            }
                        }
                    }
                }
                rest = after;
            }
        }
        names
    }

    /// Every built-in we register must have a row in GUIDE.md's
    /// "内置函数参考" table. This is the drift check that catches stale
    /// signatures (`scroll_up(dist?)`), invented built-ins
    /// (`comment_sleep`) and undocumented bindings (`http`, `load_json`).
    #[test]
    fn every_registered_fn_is_documented_in_guide() {
        let guide_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../GUIDE.md");
        let guide = std::fs::read_to_string(&guide_path).expect("GUIDE.md must exist");

        let names = registered_fn_names();
        assert!(names.len() >= 20, "only found {} registered names", names.len());

        let missing: Vec<String> = names
            .into_iter()
            .filter(|name| !guide.contains(&format!("`{}(", name)))
            .collect();
        assert!(
            missing.is_empty(),
            "GUIDE.md is missing rows for these registered functions: {:?}",
            missing
        );
    }
}
