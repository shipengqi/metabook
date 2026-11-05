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
//! - {@link util} (PR-C): shared helpers used across bindings —
//!   `resolve_coord`, `rhai_to_json` / `json_to_rhai`, `rand_f64`.
//! - {@link bindings} (PR-C): 36 Rhai `register_fn`s grouped into five
//!   semantic files (device / coord / input / screenshot / http) plus the
//!   `register_all` entry point.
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
//! - `run_control_op` — bridges to `commands::mirror::ensure_control_alive_with_app`,
//!   so it stays in `commands/script.rs` (individual bindings still call
//!   `commands::*` — see the layering note in `bindings/mod.rs`).
//! - `#[tauri::command]` adapters (`run_script` / `stop_script` /
//!   `list_scripts` / `check_runtime` / `open_in_finder`) — those wrap
//!   `runner::launch` and cousins with the Tauri argument-unpacking
//!   boilerplate, and stay in `commands/script.rs` as thin shims.

pub mod bindings;
pub mod engine;
pub mod oss;
pub mod runner;
pub mod state;
pub(crate) mod supervisor;
pub mod util;
