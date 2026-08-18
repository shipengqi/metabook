//! Script-runtime domain layer.
//!
//! Scaffolding for the eventual `ScriptRuntime` deep module (plan §Phase 2 B8).
//! Two modules live here today; future PRs will add `bindings/*` (36
//! `register_fn`s) and `runner.rs` (the `run_script` inner logic) so
//! `commands/script.rs` can shrink to a thin adapter.
//!
//! # What lives here
//!
//! - {@link oss} (PR-A): Aliyun OSS upload — HMAC-SHA1 auth + `PUT` — plus
//!   PNG → JPEG re-encoding. Pure signing and image helpers are separately
//!   exported so they can be unit-tested without the network.
//! - {@link engine} (PR-B): `RunContext` + `RunCtxGuard` + `with_run_ctx` —
//!   the thread-local plumbing that lets shared Rhai bindings reach per-run
//!   state (device serial, scripts_dir, cancel token) without capturing it.
//!
//! # What does NOT live here (yet)
//!
//! - `run_control_op` — bridges to `commands::mirror::ensure_control_alive_with_app`,
//!   so it stays in `commands/script.rs` to avoid a domain → commands
//!   back-edge (see engine.rs docs).
//! - The 36 Rhai `register_fn` bindings — inlined in `commands/script.rs`
//!   until PR-C.
//! - The `run_script` `#[tauri::command]` inner logic — inlined until PR-D.

pub mod engine;
pub mod oss;
