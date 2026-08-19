//! Domain layer — pure Rust modules that hold the app's business
//! logic, independent of Tauri's `#[tauri::command]` boundary.
//!
//! Each submodule here presents a small interface backed by a
//! substantial implementation. The `commands/*` files sit on top as
//! thin adapters that unpack Tauri IPC args, call one domain method,
//! and repackage the result.
//!
//! # What lives here
//!
//! - {@link binary}: the 5-tier binary-resolution fallback for
//!   `adb`, `scrcpy`, and related executables.
//! - {@link adb}: `AdbClient` — the typed façade over the `adb` CLI.
//! - {@link scrcpy_server}: locate the `scrcpy-server` jar given a
//!   `scrcpy` binary path.
//! - {@link control_cleanup}: shared `adb forward --remove` and
//!   `kill child` primitives used by the four control-socket
//!   teardown paths.
//! - {@link scrcpy_installer}: GitHub release-metadata probing +
//!   version comparison for the scrcpy auto-installer.
//! - {@link scripts}: scaffolding for the eventual `ScriptRuntime`
//!   deep module (plan §Phase 2 B8). Currently only holds OSS upload
//!   + JPEG re-encoding; the Rhai engine + bindings + runner will
//!   land in follow-up PRs.
//! - {@link registry}: `DeviceRegistry` — the merged per-device state
//!   store (plan §B4, ADR-004). **Dormant in PR-14a** — the type is
//!   defined and unit-tested, but no command uses it yet.
//!
//! # What does NOT live here
//!
//! - Anything that touches `tauri::AppHandle` / `tauri::State` /
//!   `#[tauri::command]`. Those are the command adapter layer's
//!   business.
//! - The scrcpy wire protocol — that stays in `crate::scrcpy` (byte
//!   encoding is not domain logic, it's transport).

pub mod adb;
pub mod binary;
pub mod control_cleanup;
// PR-14b: registered via `app.manage(DeviceRegistry::new())` in lib.rs.
// Methods stay `#[allow(dead_code)]` at the call site until PR-14c
// migrates the first command file (mirror.rs).
pub mod registry;
pub mod scrcpy_installer;
pub mod scrcpy_server;
pub mod scripts;
