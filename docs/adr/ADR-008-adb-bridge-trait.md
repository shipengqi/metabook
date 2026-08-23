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

---

## Amendment — PR-11a (2026-08-19)

PR-11a delivered the four `domain/` reach-in severances the "Neutral"
clause above listed as PR-11a's job:

### What changed

1. **`AdbState` type alias** (`domain/adb.rs`): `pub type AdbState = Arc<dyn AdbBridge>`. Every retrieval site uses `app.state::<AdbState>()` — a type alias makes the "compiles-but-panics" pitfall of typo'd type parameters syntactically impossible.
2. **`forward_remove` trait method** — the second trait method, added because `DeviceRegistry::evict_and_shutdown` (via the free `remove_forward` helper in `control_cleanup.rs`) was the only remaining `domain/` caller of a raw `create_command("adb"...)`. Signature: `async fn forward_remove(&self, device: &str, host_port: u16) -> std::io::Result<()>`. Non-zero exits are folded into `Ok(())` matching the pre-refactor "swallow, device may be gone" contract.
3. **State registration**: `lib.rs::setup` now `app.manage(Arc::new(SystemAdb::new(...)) as AdbState)` after `init_resource_dir`. The registered bridge uses `get_binary_path("adb", None)` because all four `domain/` consumers already discarded `custom_path`. Non-batch `commands/adb.rs` handlers continue per-call construction to honour `custom_path` — those handlers stay for PR-11b.
4. **Pure `_impl` extraction pattern**: The Windows RUN_CTX linker bug (`engine.rs:113-138`) makes any test binary that reaches through `RunContext` fail to load with `STATUS_ENTRYPOINT_NOT_FOUND (0xc0000139)`. To keep the migrated bindings unit-testable, each Rhai `register_fn` closure's adb-touching body was extracted into a pure `async fn <verb>_impl(bridge: &Arc<dyn AdbBridge>, device: &str, ...)`. The Rhai closure is now a one-line adapter: `with_run_ctx` to fetch `device` + `app`, `app.state::<AdbState>()` for the bridge, `Handle::current().block_on(<verb>_impl(...))`. This is the **general pattern** for future Rhai-touching seam migrations — document it here so PR-11b onwards doesn't rediscover it.
5. **Migrated call sites** (all in `src/domain/`):
   - `bindings/device.rs::start_app_impl` and `::shell_impl`
   - `bindings/screenshot.rs::screencap_impl` (used by both `screenshot_save` and `capture_burst`)
   - `util.rs::resolve_coord` — bridge fetched from `app: &AppHandle` internally, signature unchanged (7 callers)
   - `control_cleanup.rs::remove_forward` — signature changed from `(adb_path: &str, ...)` to `(bridge: &Arc<dyn AdbBridge>, ...)`
   - `registry.rs::DeviceRegistry::evict_and_shutdown` — signature gained `bridge: &Arc<dyn AdbBridge>` as first parameter after `&self`. Five external call sites updated (`commands/mirror.rs` × 4, `domain/scripts/runner.rs::cleanup_headless_session`).
6. **Enforcement**: `tests/command_surface.rs::no_domain_reverse_deps_on_adb_command_helpers` forbids `create_command("adb"...)` / `create_std_command("adb"...)` / `commands::adb::screencap_device` / `crate::commands::{create_command, create_std_command, get_binary_path}` in any `src/domain/*.rs` file (non-comment lines).

### What did NOT change

- **`ControlSocket.adb_path` field** — still populated by `commands/mirror.rs::start_server_and_connect` for scrcpy-server startup. Post-PR-11a nothing in `domain/` reads it (the cleanup path went through the bridge), but `mirror.rs` still needs it at three other sites. Full removal is PR-11b's concern.
- **`commands/adb.rs` non-batch handlers** — `get_devices`, `adb_connect`, `adb_disconnect`, `adb_pair`, `adb_shell`, `push_file`, `install_apk`, `run_terminal_command`, `kill_adb`, `get_mdns_devices`, `screencap_device` all still construct a per-call `SystemAdb` or spawn adb inline. They honour `custom_path` from the frontend, so a single default-path bridge in State isn't drop-in. PR-11b.
- **`commands/mirror.rs` scrcpy-server startup** — 6 raw adb spawns (`push` server jar, `forward`, `shell app_process`). Needs a `ScrcpyServer` deep module + additional trait methods; deferred.
- **`MockAdb` remaining `todo!()`s** — `connect`, `disconnect`, `pair`. No `domain/` consumer needs them yet.

### Consequences of PR-11a

**Positive**:
- Script binding + registry cleanup are now testable end-to-end with `MockAdb` — enables the tests that ADR-008 promised would follow.
- The pure-`_impl`-fn pattern is the general Windows-safe way to unit-test Rhai bindings — future binding migrations reuse it.
- `evict_and_shutdown` gained an explicit dependency; readers no longer have to trace `ControlSocket.adb_path` through the cleanup path.
- `bindings/mod.rs`'s "domain → commands back-edge" ADR-style comment shrunk from 24 lines to a documented list of what remains, with a specific PR ticket for each.

**Negative**:
- `evict_and_shutdown` signature grew by one parameter. Five external + four internal-test callers updated. This is the ripple cost of a good decoupling; a `RegistryContext` bundle struct was considered and rejected as premature (one parameter isn't "many").
- `ControlSocket.adb_path` half-life — populated but no longer read for cleanup. Documented technical debt; PR-11b closes it.

### Design note for future ports

If a port trait's consumers need to be unit-testable AND live inside a Rhai binding (which cannot access `RUN_CTX` from test code on Windows), extract the trait-touching body into a pure `async fn` that takes `&Arc<dyn Port>` and other primitives directly. Test the pure function; leave the Rhai closure as a thin adapter. This pattern is the canonical answer to "how do I unit-test a Rhai binding that touches Tauri State" — it's not scaffolding, it's the structure.

### Known-issues surfaced later (2026-08-23)

Debugging a "comment.rhai hangs on the first `coord()` call" report against a wireless-ADB device on Windows exposed two bugs that PR-11a's migration introduced together and that hid each other for four days:

1. **`Handle::current().block_on(<tokio::process::Command>)` on a `spawn_blocking` thread can stall unpredictably.** The pre-PR-11a `resolve_coord` used `std::process::Command` (kernel `wait()` — no tokio machinery), which is immune to tokio runtime state. Post-PR-11a it uses `AdbBridge::shell_output`, a `tokio::process::Command` under the hood, invoked via `Handle::current().block_on(...)` from `spawn_blocking`. On Windows + wireless-ADB the child-reaper notification path through the runtime's I/O driver would sometimes miss the completion event; the same `adb shell getprop` from a terminal returned instantly. Symptom: `resolve_coord` blocks forever with no timeout. Mitigation: `probe_model_impl` in `domain/scripts/util.rs` wraps the call in `tokio::time::timeout(MODEL_PROBE_TIMEOUT = 3s, ...)`; on timeout the caller caches an empty model string and `resolve_coord` falls through to the `default` section (matching the pre-PR-11a "silent failure → empty string" contract). Regression test: `probe_model_impl_times_out_and_returns_empty_when_shell_output_hangs` uses `MockAdb::with_hanging_shell_output()` which drives `std::future::pending()` for `shell_output`.

2. **Same-thread `parking_lot::Mutex` double-lock via Rust's temporary-lifetime rules.** The PR-11a diff also refactored `MODEL_CACHE` access into this shape:

   ```rust
   let model = if let Some(m) = model_cache().lock().get(device).cloned() {
       m
   } else {
       let m = /* getprop probe */;
       model_cache().lock().insert(device.to_string(), m.clone());  // ← deadlock
       m
   };
   ```

   Rust keeps the scrutinee's temporaries (including the first `.lock()`'s `MutexGuard`) alive for the whole `if let` block. `parking_lot::Mutex` is non-reentrant and does not panic on same-thread reacquire — it deadlocks silently. This bug shipped in PR-11a but was masked for four days because bug #1's `block_on` hang always fired before control reached the second `.lock()`; only after adding a timeout to `probe_model_impl` did the deadlock surface.

   **Fix** (`resolve_coord`): bind the lookup to a `let` before the `if let`:

   ```rust
   let cached: Option<String> = model_cache().lock().get(device).cloned();
   let model = if let Some(m) = cached { m } else { /* insert */ m };
   ```

   **Sweep**: the same footgun was pre-emptively fixed in `commands/script.rs::stop_script` and `domain/binary.rs::BinaryResolver::resolve`. Neither actually deadlocks today (control flow drops the guard before the second lock), but the shape is a landmine — future edits that add a `.lock()` inside the branch would deadlock, and the compiler can't warn on it. `clippy::significant_drop_in_scrutinee` (pedantic-tier) recognises the pattern; enabling it project-wide is a separate follow-up.

   Regression tests: `fixed_pattern_survives_cache_miss_then_insert` runs the corrected shape under a 2 s join timeout; `broken_pattern_deadlocks_on_cache_miss` is `#[ignore]`-gated executable documentation of the original bug (run with `cargo test -- --ignored` to reproduce). Both live in `domain::scripts::util::tests`.

**Meta-lesson**: PR-11a's `_impl` extraction pattern was correct for testability (see "Design note for future ports"), but the *unit test* the pattern enables tests the pure trait-touching function in isolation — it can't catch cache-locking bugs in the surrounding synchronous wrapper. When a migration crosses both a runtime boundary (sync → async) AND a state-access shape (direct → guarded), design tests for BOTH surfaces, not just the extracted `_impl`. Missing this cost four days.

---

## Amendment — PR-11b (2026-08-19)

PR-11b migrated the last raw adb spawns out of `commands/*` (with a
small allowlist for irreducibly-raw handlers) and deleted the
now-unused `ControlSocket.adb_path` field. This closes the
architecture-improvement plan's original PR-11 line item.

### What changed

1. **Two new trait methods**:
   - `AdbBridge::forward_tcp(&self, device, host_port, remote_socket) -> io::Result<Output>` — for `commands/mirror.rs`'s scrcpy-server setup (used at 2 sites).
   - `AdbBridge::kill_server(&self) -> io::Result<Output>` — for the adb portion of `commands/adb.rs::kill_adb`.
2. **One new inherent method (NOT on trait)** `SystemAdb::spawn_shell(&self, device, argv) -> io::Result<Child>`. Returns `tokio::process::Child` so the caller can `.kill().wait()` later. Deliberately off the trait — a `Box<dyn ChildLike>` port would be the exact "hypothetical seam" ADR-002 forbids. mirror.rs is production-only; concrete `SystemAdb` dispatch is fine.
3. **Migrated `commands/adb.rs`** — 7 handlers now route through `SystemAdb` + trait methods: `adb_disconnect`, `adb_connect`, `adb_pair`, `adb_shell`, `push_file`, `install_apk`, `screencap_device`, plus the `adb kill-server` portion of `kill_adb`. The `screencap_device` migration deleted ~60 lines of inline CRLF-strip that duplicated `SystemAdb::screencap_png`.
4. **Migrated `commands/mirror.rs`** — 6 spawn sites (2 × push, 2 × forward, 2 × spawn_shell for `app_process`) + `get_device_size` all go through `SystemAdb`. `start_server_and_connect`'s signature changed from `(registry, device, adb_path, headless)` to `(registry, adb: &SystemAdb, device, headless)`.
5. **Deleted `ControlSocket.adb_path` field** — 2 writer sites in mirror.rs updated; zero readers post-PR-11a. Also removed the corresponding line from `dummy_control_socket()` in registry tests.
6. **Reverse-dep lint extended** — `no_domain_reverse_deps_on_adb_command_helpers` now scans the whole `src/` tree, not just `src/domain/`. Two files are wholesale allowlisted (they DEFINE the helpers): `commands/mod.rs`, `domain/adb.rs`. The 4 legitimately-raw handlers in `commands/adb.rs` are protected by inline `// PR-11B-LINT-EXEMPT-BEGIN` / `// PR-11B-LINT-EXEMPT-END` sentinel comments.

### Allowlisted raw handlers (rationale)

- **`get_devices`** — parses `adb devices` stdout. Trait-ifying now would be a hypothetical seam (no second consumer). Stays raw.
- **`get_mdns_devices`** — parses `adb mdns services` stdout. Same rationale.
- **`run_terminal_command`** — user CLI passthrough for BOTH `adb` and `scrcpy`. The scrcpy branch can never route through `AdbBridge`; the adb branch's argv is dynamic. An `AdbBridge::raw_argv(&[&str])` escape hatch would partly defeat the trait's purpose (each verb explicit). Stays raw.
- **`kill_adb` — taskkill/pkill fallback lines** — `taskkill.exe` and `pkill` are OS-level fallbacks, NOT adb operations. Cannot route through `AdbBridge`. The `adb kill-server` portion of this handler DOES route through `AdbBridge::kill_server`.

### Accepted behavioural drifts (user-approved)

- **`install_apk` success message** changed from adb stdout (`"Success"` etc.) to hard-coded `"Installed"` — mirrors `push_file`'s existing hard-coded `"File pushed to Downloads"` pattern. UI log shows `[ADB] Installed`. Rhai script API untouched (bindings don't call `commands::adb::install_apk`).
- **`adb_shell` command whitespace-split** — `SystemAdb::shell_output` splits `cmd` on whitespace before passing to `adb shell`. Equivalent to previous behaviour for typical commands (`adb shell` re-joins argv device-side); only exotic quoting differs. This handler has no live frontend consumer (verified via grep).

### Frontend impact

- **`MdnsResponse` type introduced** — replaces the drifted `DevicesResponse` type for `getMdnsDevices`. Runtime shape was always `{ error, services }`, TS type said `{ devices, offline_devices }`. Type-only fix; zero runtime behaviour change (no consumer destructures the field). All other command return shapes unchanged.

### Consequences

**Positive**:
- `AdbBridge` now covers 11 methods (`push`, `install_apk`, `shell`, `shell_output`, `connect`, `disconnect`, `pair`, `screencap_png`, `forward_remove`, `forward_tcp`, `kill_server`) + one inherent `SystemAdb::spawn_shell`. Trait method count matches its consumer surface — no dead speculative methods.
- The reverse-dep lint's whole-tree scope means any future accidental `create_command("adb")` — anywhere in `src/` — fails CI, not just in `domain/`.
- `commands/adb.rs::screencap_device` shed ~60 lines of duplicate CRLF-strip.
- `ControlSocket` shape is now purely runtime state (broadcast channel + geometry + tokens); the "cached binary path" concern is gone.

**Negative**:
- `SystemAdb::spawn_shell` inherent means mirror.rs must hold a concrete `SystemAdb`, not just `Arc<dyn AdbBridge>`. Two-line ceremony (`SystemAdb::new(get_binary_path("adb", None))`) at each mirror.rs entry point. Trade-off vs. inventing a `ChildLike` port for a zero-mockability method.
- Sentinel-based allowlist depends on developer discipline: moving code past a sentinel could silently allow a fresh violation. Mitigation: tight sentinels (one per exempt block), self-documenting reason strings.

**Neutral**:
- The pre-PR-11 architecture-improvement plan's PR-11 line item is complete. `commands/adb.rs` still has 3 raw-adb handlers (`get_devices` / `get_mdns_devices` / `run_terminal_command`) but they're intentional allowlist entries, not oversight.
- `AppError` full migration remains explicitly out of scope (deferred to PR-18). Every handler in `commands/adb.rs` still returns `serde_json::Value` with legacy envelopes.
