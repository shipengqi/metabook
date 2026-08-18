//! Script-runtime domain layer.
//!
//! Scaffolding for the eventual `ScriptRuntime` deep module (plan §Phase 2 B8).
//! Only OSS upload + JPEG re-encoding lives here today (PR-A of the multi-step
//! ScriptRuntime split). Future PRs will land `engine.rs`, `bindings/*`, and
//! `runner.rs` alongside `oss.rs` so `commands/script.rs` can shrink to a thin
//! adapter.
//!
//! # What lives here
//!
//! - {@link oss}: Aliyun OSS upload — HMAC-SHA1 auth + `PUT` — plus PNG → JPEG
//!   re-encoding. Pure signing and image helpers are separately exported so
//!   they can be unit-tested without the network.
//!
//! # What does NOT live here (yet)
//!
//! - The Rhai engine, its bindings, and `RunContext` — those stay inline in
//!   `commands/script.rs` until PR-B/C/D.

pub mod oss;
