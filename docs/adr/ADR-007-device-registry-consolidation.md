# ADR-007 — `DeviceRegistry` consolidation (PR-14)

Status: Accepted
Date: 2026-08
Supersedes: ADR-004 (which deferred this refactor)

## Context

Before PR-14 the backend held four separate Tauri-managed
`parking_lot::Mutex<HashMap<Serial, T>>` states, each describing one
aspect of an active Device Session:

| State | Value | Key convention |
|---|---|---|
| `ScrcpyState.processes` | `tokio::process::Child` | `__mirror__<serial>` / `__headless__<serial>` prefix strings |
| `ControlState.sockets` | `ControlSocket` | bare serial |
| `MirrorState.streams` | `MirrorStreamEntry` | bare serial |
| `ScriptState.runs` | `CancellationToken` | `run_id` (script-lifecycle, not device-lifecycle) |

ADR-004 recorded the decision to **defer** consolidating these, on
three grounds: blast radius (every `tauri::State<'_, ...>` signature
would change at once), deadlock risk (merging four mutexes into one
enlarges the critical section), and diminishing returns after PR-13's
cleanup helpers absorbed 80% of the deduplication win.

PR-14 revisited the defer decision after PR-16-A..D collapsed
`commands/script.rs` (998 → 167 lines). Two triggers had arrived:

1. `domain/scripts/{bindings, runner}` had accumulated a
   documented-but-uncomfortable domain → commands back-edge (reaching
   into `commands::ScrcpyState` / `ControlState`). Any further
   `domain/scripts/` growth would multiply the debt.
2. The `__mirror__` / `__headless__` prefix-string scheme had become
   a load-bearing implementation detail that new contributors
   consistently misread as "one child per device" (it's two: one for
   the video Session, one for the control-only Session).

## Decision

Introduce `DeviceRegistry` in `src-tauri/src/domain/registry.rs` as
the single owner of every per-Device Session artifact, and delete the
four legacy states. Ship as five sequential sub-PRs (14a–14e), each
independently revertible and each with `docs/ipc-surface.md` diff = 0.

The target types (verbatim, with methods elided):

```rust
pub struct DeviceRegistry {
    inner: Arc<parking_lot::Mutex<HashMap<String, DeviceSlot>>>,
}

#[derive(Default)]
pub struct DeviceSlot {
    pub mirror_server:   Option<tokio::process::Child>,
    pub headless_server: Option<tokio::process::Child>,
    pub control:         Option<ControlSocket>,
    pub stream:          Option<MirrorSlotEntry>,
}

pub struct MirrorSlotEntry {
    pub token: CancellationToken,
    pub notify_preempted: Option<Box<dyn FnOnce() + Send + 'static>>,
}

bitflags::bitflags! {
    pub struct CleanupScope: u8 {
        const CONTROL         = 0b0001;
        const MIRROR_SERVER   = 0b0010;
        const HEADLESS_SERVER = 0b0100;
        const STREAM          = 0b1000;
        const ALL             = 0b1111;
    }
}
```

Composite teardown collapses into one method:

```rust
async fn evict_and_shutdown(&self, serial: &str, scope: CleanupScope) -> CleanupReport
```

whose critical section is short (take the requested items under one
lock, drop the guard, then `.await` on the owned values). Internally
it uses `ControlSocket.adb_path` for `remove_forward` and the two
`Child`s for `kill_scrcpy_child`, both from
`domain/control_cleanup.rs` (PR-13 helpers). No `&dyn AdbBridge` is
required — the socket's cached `adb_path` string is sufficient.

`ScriptState` is renamed `ScriptRuns` and moved to
`domain/scripts/state.rs`. It stays outside `DeviceRegistry` because
one `run_id` fans out across N devices with a shared cancel token —
folding it into per-slot state would either duplicate the token
(defeating the shared-cancel semantics) or introduce cross-slot
references (defeating the ownership model).

### `bitflags` for scope selection, not per-slot method calls

`evict_and_shutdown(serial, scope)` composes what to tear down at
each call site. Alternatives considered:

1. **One method per teardown shape** (`shutdown_control_and_headless`,
   `shutdown_mirror_stream`, `shutdown_everything`, …). Rejected:
   every call site knows exactly which slots it wants; naming them
   just adds indirection.
2. **Struct of `bool` flags**. Rejected: fields don't compose with
   `|`, and default-values are noisy.
3. **`CleanupScope` bitflags**. Chosen: composable, one line per call
   site, cheap to pattern-match inside the registry.

### Lock discipline enforced by lint

`clippy.toml` broadens `await-holding-invalid-types` to include
`parking_lot::Mutex` and `parking_lot::RwLock`; `Cargo.toml`
promotes `clippy::await_holding_lock` to `warn` (denied by CI via
`-D warnings`). Without this, the built-in lint only catches
`std::sync::Mutex` — a subtle footgun given every state in this
codebase used `parking_lot`.

### 5-sub-PR sequencing

| PR | Change | Reverts to |
|---|---|---|
| 14a | Introduce `DeviceRegistry` module + `clippy.toml` + 15 unit tests. Dormant. | before PR-14 |
| 14b | `app.manage(DeviceRegistry::new())` + `on_window_event` shadow drain with `debug_assert!(registry.is_empty())` | 14a |
| 14c+d (merged) | Migrate `mirror.rs` + `scripts/{runner, bindings, util, coord}` + `commands/input.rs` all at once; delete `ScrcpyState` / `ControlState` / `MirrorState`. **Also** close 3 pre-existing CREATE_NO_WINDOW hazards by introducing `commands/mod.rs::create_std_command` and routing `bindings/device.rs::{start_app, shell}` + `util.rs::resolve_coord` through it. | 14b |
| 14e | Rename `ScriptState` → `ScriptRuns`, move to `domain/scripts/state.rs`; delete `ScriptState` from `lib.rs`; add `no_domain_reverse_deps_on_legacy_state_types` grep test to `command_surface.rs`. | 14c+d |

14c and 14d were originally planned as separate PRs. They were
merged after 14c's first commit exposed a runtime failure ("Device
not connected") — `mirror.rs::ensure_control_alive_with_app` was
writing to `DeviceRegistry` while `commands/input.rs` and
`domain/scripts/bindings/input.rs` were still reading from
`ControlState`. Splitting them across two commits would have left
one commit in a state where script `tap` throws at runtime.
Landing them together preserves the "each commit independently
runnable" invariant.

## Consequences

### Positive

- **`__mirror__` / `__headless__` prefix keys deleted.** The two-slot
  invariant is now expressed in the type system as two `Option<Child>`
  fields on `DeviceSlot`.
- **One `HashMap::lock()` per cleanup path** (down from three or four
  serial locks).
- **`domain/scripts/*` no longer imports the legacy state types.**
  A regression grep test (`command_surface.rs`) locks this in.
- **3 pre-existing CREATE_NO_WINDOW hazards closed** (`start_app`,
  `shell`, `resolve_coord`) — every `spawn_blocking`-context adb
  invocation now routes through `create_std_command`, which sets
  `CREATE_NO_WINDOW` on Windows.
- **`clippy::await_holding_lock` now covers `parking_lot::Mutex`**,
  catching a class of bug the built-in lint silently missed.
- **`docs/ipc-surface.md` diff = 0 across every sub-PR.** Frontend
  IPC surface unchanged; only `tauri::State<'_, T>` parameter types
  swapped (which are tauri-injected and not part of the wire
  contract).

### Negative

- **Merging PR-14c+d bloats one commit.** The revert unit is coarser
  than planned — reverting mirror.rs's migration also reverts
  input.rs. Mitigated by (a) still shipping 14a and 14b independently
  earlier, and (b) 14e being trivially separable.
- **`DeviceSlot` now owns four kinds of resource under one lock.**
  Deadlock discipline is stricter: every method must drop its guard
  before any `.await`. Enforced by the promoted clippy lint plus a
  hand-verified audit at PR-14a landing.

### Neutral

- **`AppError` full migration is still out of scope.** Legacy
  envelopes (`Result<(), String>`, `serde_json::Value` shapes)
  preserved byte-identically. ADR-005's IPC-freeze rule holds.
- **`AdbBridge` trait / `MockAdb` (PR-11) is still deferred.**
  `DeviceSlot::shutdown` uses `ControlSocket.adb_path` directly to
  drive `remove_forward`; no `&dyn AdbBridge` argument was needed.
  PR-11 becomes hypothetical seam territory again — revive it only
  if a specific caller demands adb mocking.
- **Helper reverse dependencies remain**: `domain/scripts/bindings/*`
  still imports `commands::input::send_hid_*`,
  `commands::mirror::ensure_control_alive_with_app`,
  `commands::script::run_control_op`. `domain/control_cleanup`
  imports `commands::create_command`. `domain/scripts/util` imports
  `commands::create_std_command` + `get_binary_path`. These are
  function-level back-edges, not state-level; untangling them needs
  more helper-lifting (`create_command` into `domain/`,
  `send_hid_*` into a dedicated `domain/scripts/input_ops`), which
  is a separate future task with its own trigger condition (the
  "two adapters" rule from ADR-001 / ADR-002). PR-14 is scoped to
  state consolidation only.
- **`Serial` newtype is still deferred.** `String` keys throughout.

## Related

- **Supersedes** ADR-004 (defer decision).
- **Complements** ADR-005 (`AppError` + IPC freeze — preserved).
- **Complements** ADR-002 (`AdbClient` façade — still concrete, no
  trait needed).
- Plan file: `.claude/plans/pr-14-partitioned-acorn.md` for the
  sub-PR sequence and completion checklist.
- Master plan:
  `.claude/plans/mattpocock-skills-improve-codebase-arch-lexical-blossom.md`
  §🅰️ PR-14 (moved from "Unfinished" to "Completed" by the same
  session that landed this ADR).
