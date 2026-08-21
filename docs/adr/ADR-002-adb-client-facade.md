# ADR-002 — Introduce an `AdbClient` façade on the backend

Status: **Superseded by [ADR-008](ADR-008-adb-bridge-trait.md) (2026-08-19)**
Date: 2026-08

> **Supersession note (2026-08-19)** — PR-11 delivered the second
> consumer that this ADR called for in the "Neutral" section: the
> in-repo `MockAdb` test adapter under `src-tauri/src/testing/`.
> With that consumer in hand, `AdbClient` was split into a port
> (`AdbBridge` trait) plus two adapters (`SystemAdb` for production,
> `MockAdb` for tests). The `fanout` inherent method became a free
> function generic over `AdbBridge`. See ADR-008 for the new shape
> and rationale.

## Context

Before this refactor, the `commands/*.rs` files spawned `adb`
processes at ~24 call sites, each rebuilding the same argv shape:

```rust
let adb_path = get_binary_path("adb", custom_path);
let out = create_command(&adb_path)
    .arg("-s").arg(&device)
    .arg("push").arg(&file_path)
    .arg("/sdcard/Download/")
    .output().await;
```

That produced three problems:

1. **`_inner` twins.** `batch_push_file` couldn't reuse the
   single-device `push_file` command wrapper (since `#[tauri::command]`
   functions aren't callable from Rust code), so three
   private helpers (`push_file_inner`, `install_apk_inner`,
   `adb_command_inner`) existed purely to be shareable.
2. **Windows `CREATE_NO_WINDOW` sprawl.** Every `Command::new`
   for adb needed the console-hiding flag. Missing one = a console
   flash in production. Enforcement was by convention.
3. **CRLF-corruption handling.** The `adb exec-out screencap -p`
   command needs a byte-scan to reverse the legacy Windows CRLF
   corruption. That logic lived inside the command function,
   making it un-testable without spawning a real screencap.

## Decision

Introduce `AdbClient` in `src-tauri/src/domain/adb.rs`:

```rust
pub struct AdbClient { path: Arc<str> }

impl AdbClient {
    pub fn new(path: impl Into<Arc<str>>) -> Self;
    pub async fn push(&self, device, local, remote) -> BatchResult;
    pub async fn install_apk(&self, device, apk) -> BatchResult;
    pub async fn shell(&self, device, cmd) -> BatchResult;
    pub async fn screencap_png(&self, device) -> Result<Vec<u8>, String>;
    // + connect, disconnect, pair, shell_output, ...
    pub async fn fanout<F, Fut>(&self, devices, op) -> Vec<BatchResult>;
}
```

All argv construction, `CREATE_NO_WINDOW`, and error mapping funnel
through a single private `cmd()` method. `BatchResult` moves to the
domain layer; `commands/adb.rs` re-exports it so IPC signatures
don't change.

**Not a trait.** One-adapter-is-a-hypothetical-seam: `MockAdb`
doesn't yet have a consumer, so trait-ification is deferred (see
ADR-004's discussion of deferring PR-11).

## Consequences

**Positive**:
- The three `_inner` twins collapse to one `AdbClient::fanout` call.
  `batch_push_file` goes from ~15 lines to ~8.
- `CREATE_NO_WINDOW` is set in exactly one function (`cmd()`); no
  spawn can miss it.
- `strip_legacy_crlf` is a free function with three unit tests —
  the CRLF probe / passthrough / non-PNG branches are covered
  without needing a real device.
- Tests can construct an `AdbClient` pointed at a nonexistent
  binary to verify the error-mapping path (`BatchResult` shape,
  stderr capture) without a real adb installation.

**Negative**:
- Two ways to spawn adb now exist: the new `AdbClient` and the
  legacy `create_command(&adb_path)` pattern still used inside
  `commands/mirror.rs` and `commands/script.rs`. Migrating those
  is deferred to future PRs.
- `AdbClient::shell` returns `BatchResult` (success/error).
  Single-device commands that need raw stdout use `shell_output`
  instead — two similar methods for slightly different shapes.

**Neutral**:
- When `MockAdb` eventually gains a consumer (either a Rhai script
  test harness or a `DeviceRegistry` integration test), we add a
  `trait AdbBridge` at that point; `AdbClient` and `MockAdb` both
  implement it. Signature migration is straightforward because
  every call site already uses methods, not free functions.
