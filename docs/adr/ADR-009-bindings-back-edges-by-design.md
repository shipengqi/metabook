# ADR-009 — `domain/scripts/bindings/*` retains three `commands::` back-edges by design

Status: Accepted
Date: 2026-08

## Context

The `domain/` tree is nominally the pure-business layer — no
`tauri::AppHandle`, no `State`, no `#[tauri::command]`, and (post
PR-11a/b + ADR-008) no direct adb spawning. Reverse dependencies from
`domain/` back into `crate::commands::*` are held under the lint
`tests/command_surface.rs::no_domain_reverse_deps_on_adb_command_helpers`,
which currently bans the adb-adjacent ones.

After PR-16-A..D collapsed `commands/script.rs` (998 → 167 lines) by
moving the Rhai engine, its bindings, and the run lifecycle into
`domain/scripts/{engine, oss, util, runner, bindings/*}`, three
back-edges remained wired *from* the domain layer *back into* the
command layer:

1. **`mirror::ensure_control_alive_with_app(app, serial)`** — called
   from `domain/scripts/bindings/input.rs` (every HID binding) and
   from `domain/scripts/runner.rs`. Ensures a control socket exists
   for the device before an HID event goes out; starts a headless
   scrcpy-server on demand.

2. **`input::send_hid_tap(_)` / `send_hid_swipe(_)`** — private
   helpers in `commands/input.rs`, called from
   `domain/scripts/bindings/input.rs`. Encode a `tap` / `swipe` into
   a `ScrcpyControlMsg` sequence and push it through the device's
   control-socket broadcast channel.

3. **`script::run_control_op(app, serial, op)`** — a thin
   composition of the two above; called from ~11 Rhai binding sites
   as their common preamble ("ensure alive; then run this control
   op").

The 2026-08 iteration of PR-11a severed **four** adb-related
back-edges the same shape had before:

- `bindings/device.rs::start_app` / `::shell` — previously used
  `commands::create_std_command("adb"...)` inline.
- `bindings/screenshot.rs::screenshot_save` / `::capture_burst` —
  previously called `commands::adb::screencap_device`.
- `util.rs::resolve_coord` (its `getprop ro.product.model` probe) —
  previously a raw adb spawn.
- `control_cleanup.rs::remove_forward` — previously `adb forward
  --remove` inline.

Each of those was severed by adding a method to `AdbBridge` (`push`,
`shell_output`, `screencap_png`, `forward_remove`) and reaching for
it through the injected `Arc<dyn AdbBridge>` on the Tauri State.
That worked because adb-adjacency is a coherent seam — `AdbBridge`
answers "please run adb for me". By late 2026-08 the four
back-edges were gone.

The remaining three are **not** adb-adjacent. They're
scrcpy-control-adjacent (send an HID event through the running
scrcpy-server's control socket) and lifecycle-adjacent (make sure
that control socket exists). Severing them would require different
seams:

| Back-edge | Would need | Deferred until |
|-----------|------------|-----------------|
| `send_hid_tap` / `send_hid_swipe` | `ControlChannel` trait or similar | Plan §B3 — PR-13+ |
| `ensure_control_alive_with_app` | Moving control-socket lifecycle into a domain module | PR-12 shipped a `ScrcpyServer` deep module (Amendment PR-12 on ADR-003), but that only extracts the *start* pipeline; the "check-if-alive-else-start" wrapper is still a command-layer concern because it composes `DeviceRegistry::has_control` + `start_server_and_connect`, both of which live in the command layer at present. Moving it would ripple further than the value justifies today. |
| `run_control_op` | Deletable once both above are done — it's a thin composition. | With PR-13+ |

The lint `no_domain_reverse_deps_on_adb_command_helpers` deliberately
scopes only to the adb-shaped names (`create_command("adb"...)`,
`crate::commands::adb::*`, `crate::commands::get_binary_path`, etc.).
It does **not** cover `crate::commands::mirror::*` or
`crate::commands::input::send_hid_*` — those are permitted so long as
they remain documented and few.

## Decision

Accept the three remaining back-edges as **by-design technical
debt**, with an explicit exit criterion:

- They are documented at the top of
  `src-tauri/src/domain/scripts/bindings/mod.rs` (§"Layering note").
- They are counted here so a future contributor doesn't cargo-cult
  "add another one" without noticing the pattern is a debt, not a
  norm.
- They will be severed when the corresponding trait seams appear:

  1. `ControlChannel` port (or equivalent) — severs the
     `send_hid_*` pair. Adding it prematurely would create a
     `MockControlChannel` with zero live consumers, i.e. a
     hypothetical seam ADR-002 forbids. The trigger is *"we want
     to write an integration test for a Rhai binding that fires
     HID events, and we need to assert on the wire bytes"* — a
     real second implementation.

  2. Moving `ensure_control_alive_with_app` into the domain layer
     — waits on (1), because "check-if-alive" reads
     `DeviceRegistry::with_control` (already in domain) and "start
     if not" is the just-shipped `ScrcpyServer::start` (already in
     domain). The remaining glue is the `AppHandle` reach-in for
     state lookup, which the ADR-008 `AdbState` pattern
     (`app.state::<AdbBridge>().inner().clone()`) can be adapted
     for once (1) has landed.

  3. `run_control_op` deletes itself when (1) and (2) are done.
     No new seam is needed for this step.

**Do not add a fourth back-edge without either (a) an existing
domain-layer seam to route through, or (b) filing the equivalent of
PR-11a for the new kind of operation.**

## Consequences

**Positive**:

- The debt is inventoried in one place. New contributors reading
  `bindings/mod.rs` see the list; new contributors reading
  `docs/adr/` see the rationale. Neither can silently grow the
  list without ADR / doc drift.
- No hypothetical seams. `ControlChannel` and its future mock will
  exist when a real test consumes them; not before. ADR-002 and
  ADR-008's "wait for the second consumer to appear" discipline is
  preserved.
- The `no_domain_reverse_deps_on_adb_command_helpers` lint stays
  narrow and lie-free. Extending it to blanket-ban all
  `crate::commands::*` mentions from `domain/` would either force
  fake seams into the codebase today, or force `PR-11B-LINT-EXEMPT`
  sentinels around all three back-edges — either way, more noise
  than signal.

**Negative**:

- `domain/scripts/bindings/*` is not a *pure* domain module. A
  reader who expects that guarantee will be surprised. This ADR
  and `bindings/mod.rs` §"Layering note" are the mitigation, but
  they only work if read.
- The severance-plan depends on PR-13+ (or its successor)
  actually happening. If it doesn't, this debt persists
  indefinitely — a real cost when writing tests for the affected
  bindings.

**Neutral**:

- The specific back-edges are stable in shape. Each is a single
  named function called from a small, enumerable set of sites (11
  for `run_control_op`, ~10 for the two HID helpers, and 1 for
  `ensure_control_alive_with_app`). They're findable by grep
  today and will be findable by grep when it's time to sever them.
