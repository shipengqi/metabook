# ADR-008 — `AdbBridge` trait + `MockAdb` test adapter (PR-11)

Status: Accepted
Date: 2026-08-19
Supersedes: [ADR-002](ADR-002-adb-client-facade.md) (which deferred this split)

## Context

ADR-002 introduced `AdbClient` — a concrete `pub struct` façade over
the `adb` CLI — and explicitly deferred trait-ification with the rule
*"one adapter is a hypothetical seam"*. The Neutral clause of ADR-002
named the future trait `AdbBridge` and enumerated the trigger: when a
second consumer (a mock adapter for tests) genuinely appears.

By late Phase 2 that trigger arrived. Two pressures had accumulated:

1. **Script-binding integration tests were blocked.** After PR-16-A..D
   collapsed `commands/script.rs` (998 → 167 lines), `domain/scripts/
   {bindings, runner}` acquired documented-but-uncomfortable back-edges
   into `commands::` (see ADR-007 "Consequences → Negative"). The
   natural way to lift those back-edges is to inject an `Arc<dyn
   AdbBridge>` (and later `Arc<dyn ...>` for scrcpy control and hid),
   which requires the trait to exist first.

2. **Coverage of the un-mocked verbs was structurally impossible.**
   `AdbClient`'s existing unit tests used the "unresolvable path → every
   spawn errors" trick — enough to lock the argv/error shape for
   spawn-failure but blind to "adb was called with argv X" and "adb
   returned stdout Y". Any test asking those questions needed a mock.

## Decision

Introduce `AdbBridge` as an `#[async_trait]` port in
`src-tauri/src/domain/adb.rs`, and split `AdbClient` into two
adapters:

```rust
#[async_trait]
pub trait AdbBridge: Send + Sync {
    async fn push(&self, device: &str, local: &Path, remote: &str) -> BatchResult;
    async fn install_apk(&self, device: &str, apk: &Path) -> BatchResult;
    async fn shell(&self, device: &str, cmd: &str) -> BatchResult;
    async fn shell_output(&self, device: &str, cmd: &str) -> io::Result<Output>;
    async fn connect(&self, ip: &str, timeout_secs: u64) -> io::Result<Option<Output>>;
    async fn disconnect(&self, ip: &str) -> io::Result<Output>;
    async fn pair(&self, ip: &str, code: &str) -> io::Result<Output>;
    async fn screencap_png(&self, device: &str) -> Result<Vec<u8>, String>;
}

pub struct SystemAdb { path: Arc<str> }        // production adapter
impl AdbBridge for SystemAdb { ... }

// In crate::testing::mock_adb
pub struct MockAdb { calls: Arc<Mutex<Vec<AdbCall>>>, default_response: ... }
impl AdbBridge for MockAdb { ... }             // test adapter
```

`fanout` becomes a free function generic over any
`A: AdbBridge + Clone + Send + Sync + 'static`, not a method on the
trait — it's a concurrency helper, not an adb verb, and object-safety
of the trait is easier to preserve when the fan-out primitive is
external. `SystemAdb` and `MockAdb` are both cheap to `Clone` (Arc
refcount bumps), so `fanout` composes with either.

### Async trait shape

**`async-trait = "0.1"`** rather than Rust 2024's native `async fn in
trait` (RPITIT). Rationale:

- The project's edition is `2021`; RPITIT stabilised in Rust 1.75 but
  the shape still requires `#[trait_variant::make(Send)]` or manual
  `impl Future` returns to be `dyn`-safe.
- Every method already awaits `tokio::process::Command` (~1 ms per
  spawn); `async_trait`'s boxed-future overhead (~40 ns) is invisible
  next to that.
- `async_trait` produces `Pin<Box<dyn Future>>`, which keeps
  `AdbBridge` naturally `dyn`-safe with zero further work.

Invariant #5 of `CLAUDE.md` requires justifying new deps: `async-trait`
is a proc-macro (no runtime binary-size cost) and is a de facto
standard across the tokio/axum/tower ecosystem.

### `MockAdb` location

`src-tauri/src/testing/mock_adb.rs`, compiled **unconditionally** (not
`#[cfg(test)]`). Reason: `#[cfg(test)]` items are only visible during
the crate's own `cargo test` — integration tests under
`src-tauri/tests/*.rs` build against the library as an external crate
and cannot see them. Compiling `MockAdb` always keeps the door open
for `tests/*.rs` files that consume it. Dead-code elimination removes
`MockAdb` from release binaries if nothing links it.

### `MockAdb` API surface

Intentionally minimal:

- `MockAdb::new()` — default returns success.
- `.with_default_response(BatchResult)` — one global override.
- `.calls() -> Vec<AdbCall>` — snapshot of recorded invocations.
- `shell_output`, `connect`, `disconnect`, `pair` — `todo!()` today
  (no consumer needs them). The next test that reaches for them adds
  an `AdbCall` variant and the recording body.

YAGNI: no `expect_*` DSL, no per-device routing, no ordered-call
verification. Grow when a real integration test demands it.

### Return types unchanged

- `push` / `install_apk` / `shell` still return `BatchResult` (the
  frozen IPC-surface type).
- `shell_output` / `connect` / `disconnect` / `pair` still return
  `std::io::Result<Output>` — the callers in `commands/adb.rs::
  adb_connect` etc. parse stderr themselves, so normalising to
  `BatchResult` would drift the IPC surface.

## Consequences

**Positive**:

- Script binding / runner integration tests are now expressible.
  `Arc<dyn AdbBridge>` can flow through `ScriptContext` when
  PR-11a wires it in.
- The `fanout` generic proves the trait works for both adapters — one
  acceptance test in `mock_adb.rs::mock_tests` exercises trait
  dispatch AND `fanout` composition end-to-end.
- Object safety is preserved and canary'd
  (`fn _assert_object_safe(_: &dyn AdbBridge) {}` in `adb.rs`).
- `SystemAdb` is unchanged in behaviour — every method body is a
  direct move from the pre-PR-11 inherent method.

**Negative**:

- +1 crate dep (`async-trait`). Justified above; monitored by
  Invariant #5.
- Two names for what used to be one thing: `AdbBridge` (port) vs
  `SystemAdb` (adapter). Slightly more to hold in head — but standard
  ports-and-adapters vocabulary and mirrors the frontend's
  `TauriClient` port / `RealTauriClient` + `FakeTauriClient`
  adapters (ADR-001).
- The `todo!()` stubs on four `MockAdb` methods will panic if a test
  reaches them prematurely. Deliberate — the panic message names the
  method and points at this ADR. Growing the mock is a two-line edit.

**Neutral**:

- PR-11 migrates only the three `batch_*` handlers to the new API
  (they already used `AdbClient::fanout`, so the edit is mechanical).
  Migrating the ~10 remaining `create_command("adb")` sites in
  `commands/adb.rs`, `commands/mirror.rs`, `commands/script.rs`, and
  `domain/scripts/bindings/*` is scoped to **PR-11a**. This ADR does
  not attempt that migration.
- `bindings/screenshot.rs` still calls `commands::adb::screencap_device`
  (the documented back-edge from ADR-007). PR-11 does not add a
  reverse-dep lint forbidding raw `create_command("adb")` in
  `domain/`, because that lint would break the existing back-edge.
  Adding it is part of PR-11a.
