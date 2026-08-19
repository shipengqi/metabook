//! Test-only adapters, compiled unconditionally.
//!
//! # Why not `#[cfg(test)]`?
//!
//! Rust's `#[cfg(test)]` items are only visible during `cargo test`
//! of the crate that declared them — integration tests under
//! `src-tauri/tests/*.rs` build against the library as an external
//! crate and do NOT see `#[cfg(test)]` items. To keep the door open
//! for future integration tests that consume `MockAdb`, this module
//! is compiled into the production binary but marked as test-only
//! by convention:
//!
//! - Do NOT import from `commands/` or use anything here from
//!   production code.
//! - The runtime cost of unused `MockAdb` in a release binary is
//!   nil (dead-code elimination removes it if nothing links it).
//!
//! See docs/adr/ADR-008-adb-bridge-trait.md for the rationale.

pub mod mock_adb;
