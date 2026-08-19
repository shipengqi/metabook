# ADR-004 — Defer `DeviceRegistry` state consolidation

Status: Superseded by ADR-007
Date: 2026-08

## Context

The current backend holds four separate `Mutex<HashMap<Serial, T>>`
managed states, each keyed by device serial:

- `ScrcpyState.processes` — `Child` processes (mirror + headless
  scrcpy-server), keyed by prefixed string (`__mirror__<serial>`
  or `__headless__<serial>`).
- `ControlState.sockets` — `ControlSocket` values (broadcast
  channel + dimensions + `adb_path` + `session_id`).
- `MirrorState.streams` — `MirrorStreamEntry` values (cancellation
  token + preemption callback).
- `ScriptState.runs` — `CancellationToken` per Rhai run.

The four maps together describe "everything the app knows about a
given Device," but access is fragmented: cleanup paths lock four
mutexes serially, and the prefixed-string keys (`__mirror__`,
`__headless__`) are a load-bearing implementation detail.

The plan (`.claude/plans/mattpocock-skills-improve-codebase-arch-lexical-blossom.md`
PR-14) called for folding all four into one:

```rust
pub struct DeviceRegistry { inner: Mutex<HashMap<Serial, DeviceSlot>> }
pub struct DeviceSlot {
    pub control: Option<ControlChannel>,
    pub mirror: Option<MirrorStreamEntry>,
    pub headless_server: Option<Child>,
    pub mirror_server: Option<Child>,
    pub script_run: Option<CancellationToken>,
}
```

## Decision

**Defer** this refactor to a future dedicated milestone. Do not
land it as part of the current pass.

The rationale:

1. **Blast radius.** Every `tauri::State<'_, ScrcpyState>` and
   `tauri::State<'_, ControlState>` signature across
   `commands/mirror.rs`, `commands/input.rs`, `commands/script.rs`
   would change simultaneously — a change touching all four modules
   at once is the opposite of the "each PR independently
   revertible" property this refactor set out to preserve.
2. **Deadlock surface area.** Merging four mutexes into one
   changes the lock-ordering discipline. The current pattern
   (short critical section, drop lock, `.await`) works because
   each map is small. A `DeviceSlot` that owns child processes
   *and* the socket is easier to accidentally `.await` inside.
   Clippy's `await_holding_lock` lint helps but doesn't cover
   every case.
3. **PR-13 already got the deduplication win.** Cleanup calls
   `remove_forward` + `kill_scrcpy_child` in the four call sites
   that pick different subsets of ops. Those helpers give ~80%
   of the reduction a full `DeviceSlot::shutdown` would.

## Consequences

**Positive**:
- Current refactor pass stays reversible per-PR.
- Deadlock risk stays contained: each of the four mutexes is
  independently reviewable.
- `MockAdb` (PR-11) can wait for the `DeviceRegistry` PR that
  eventually consumes it, so we don't accumulate abstraction
  without a consumer.

**Negative**:
- The `__mirror__` / `__headless__` string-key pattern remains.
  New contributors will encounter it before they encounter the
  intended-future typed-slot design.
- Cleanup logic still spans four `HashMap` accesses at each teardown
  site. `PR-13`'s helpers hide most of the mechanical repetition,
  but the "four independent facts about a device" model is still
  visible.

**Neutral**:
- When `DeviceRegistry` does land, it should ship as its own
  self-contained refactor: one PR to introduce `DeviceRegistry`
  alongside the four existing states with tests, one PR per
  command file to migrate. Each of those must land with an IPC
  surface diff of zero.
