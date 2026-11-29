//! Script-runtime domain layer.
//!
//! Complete ScriptRuntime deep module (plan §Phase 2 B8). Five submodules
//! now hold what used to be 1000+ inline lines in `commands/script.rs`;
//! the command file is a thin adapter (~40 non-boilerplate lines).
//!
//! # What lives here
//!
//! - {@link oss} (PR-A): Aliyun OSS upload — HMAC-SHA1 auth + `PUT` — plus
//!   PNG → JPEG re-encoding. Pure signing and image helpers are separately
//!   exported so they can be unit-tested without the network.
//! - {@link engine} (PR-B): `RunContext` + `RunCtxGuard` + `with_run_ctx` —
//!   the thread-local plumbing that lets shared Rhai bindings reach per-run
//!   state (device serial, scripts_dir, cancel token) without capturing it.
//! - {@link module_resolver} (ADR-013): generic Rhai `import` resolution
//!   rooted at the current run's scripts dir. No livesrv/Task knowledge.
//! - {@link util} (PR-C): shared helpers used across bindings —
//!   `resolve_coord`, `rhai_to_json` / `json_to_rhai`, `rand_f64`.
//! - {@link bindings} (PR-C): 30 Rhai `register_fn`s grouped into six
//!   semantic files (device / coord / input / screenshot / http / oss) plus
//!   the `register_all` entry point.
//! - {@link runner} (PR-D): `launch(app, script_path, devices, scripts_dir)`
//!   — reads the source, mints a `run_id`, and fans out one
//!   `spawn_blocking` task per device.
//! - {@link supervisor}: the per-run barrier that awaits every device
//!   task before the run is deregistered; keeps per-run vs per-device
//!   cleanup responsibilities separate.
//! - {@link state}: `ScriptRuns`, the shared cancel-token registry.
//!
//! # What does NOT live here
//!
//! - The control-socket preflight implementation — it still owns the
//!   headless scrcpy startup chain in `commands::mirror`. `bindings/runtime.rs`
//!   reaches it only through an injected `Preflight` fn pointer registered
//!   by `commands::script::build_rhai_engine`, so the dependency stays
//!   `commands -> domain` (see ADR-009).
//! - `#[tauri::command]` adapters (`run_script` / `stop_script` /
//!   `list_scripts` / `check_runtime` / `open_in_finder`) — those wrap
//!   `runner::launch` and cousins with the Tauri argument-unpacking
//!   boilerplate, and stay in `commands/script.rs` as thin shims.

pub mod bindings;
pub mod engine;
pub mod module_resolver;
pub mod oss;
pub mod runner;
pub mod state;
pub(crate) mod supervisor;
pub mod util;
