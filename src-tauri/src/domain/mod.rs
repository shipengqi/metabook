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
//! - {@link adb}: `AdbBridge` port trait + `SystemAdb` production
//!   adapter (PR-11, ADR-008). The `MockAdb` test adapter lives in
//!   `crate::testing::mock_adb`.
//! - {@link scrcpy_server}: locate the `scrcpy-server` jar given a
//!   `scrcpy` binary path.
//! - {@link control_cleanup}: shared `adb forward --remove` and
//!   `kill child` primitives used by the four control-socket
//!   teardown paths.
//! - {@link scrcpy_installer}: GitHub release-metadata probing +
//!   version comparison for the scrcpy auto-installer.
//! - {@link scripts}: `ScriptRuntime` — Rhai engine + bindings +
//!   runner + OSS upload (PR-16-A..D).
//! - {@link registry}: `DeviceRegistry` — the merged per-device state
//!   store (PR-14, ADR-007).
//!
//! # What does NOT live here
//!
//! - Anything that touches `tauri::AppHandle` / `tauri::State` /
//!   `#[tauri::command]`. Those are the command adapter layer's
//!   business.
//! - The scrcpy wire protocol — that stays in `crate::scrcpy` (byte
//!   encoding is not domain logic, it's transport).

pub mod adb;
pub mod api_key;
pub mod binary;
pub mod control_cleanup;
// PR-14b: registered via `app.manage(DeviceRegistry::new())` in lib.rs.
// Methods stay `#[allow(dead_code)]` at the call site until PR-14c
// migrates the first command file (mirror.rs).
pub mod registry;
pub mod scrcpy_installer;
pub mod scrcpy_server;
pub mod scripts;
