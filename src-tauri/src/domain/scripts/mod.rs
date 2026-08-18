//! Script-runtime domain layer.
//!
//! Scaffolding for the eventual `ScriptRuntime` deep module (plan §Phase 2 B8).
//! Four modules live here today; PR-D will add `runner.rs` (the `run_script`
//! inner logic) so `commands/script.rs` can shrink to a thin adapter.
//!
//! # What lives here
//!
//! - {@link oss} (PR-A): Aliyun OSS upload — HMAC-SHA1 auth + `PUT` — plus
//!   PNG → JPEG re-encoding. Pure signing and image helpers are separately
//!   exported so they can be unit-tested without the network.
//! - {@link engine} (PR-B): `RunContext` + `RunCtxGuard` + `with_run_ctx` —
//!   the thread-local plumbing that lets shared Rhai bindings reach per-run
//!   state (device serial, scripts_dir, cancel token) without capturing it.
//! - {@link util} (PR-C): shared helpers used across bindings —
//!   `resolve_coord`, `rhai_to_json` / `json_to_rhai`, `rand_f64`.
//! - {@link bindings} (PR-C): 36 Rhai `register_fn`s grouped into five
//!   semantic files (device / coord / input / screenshot / http) plus the
//!   `register_all` entry point.
//!
//! # What does NOT live here (yet)
//!
//! - `run_control_op` — bridges to `commands::mirror::ensure_control_alive_with_app`,
//!   so it stays in `commands/script.rs` to avoid a domain → commands
//!   back-edge in *that* helper's declaration. (Individual bindings still
//!   call `commands::*` — see the layering note in `bindings/mod.rs`.)
//! - The `run_script` `#[tauri::command]` inner logic — inlined until PR-D.

pub mod bindings;
pub mod engine;
pub mod oss;
pub mod util;
