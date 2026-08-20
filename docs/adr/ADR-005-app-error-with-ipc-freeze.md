# ADR-005 — Introduce `AppError` while freezing the IPC contract

Status: Accepted
Date: 2026-08

## Context

Before this refactor, three inconsistent error styles coexisted
across ~44 `#[tauri::command]` functions:

1. **`serde_json::Value` envelopes** — `{ success: bool, message: string }`
   or `{ error: string }`. Most legacy ADB commands. From Tauri's
   perspective, these commands never fail.
2. **`Result<T, String>`** — modern commands (mirror, input, script,
   batch, save_report, etc.). Rejection surfaces as a JS-side
   Promise reject with the string.
3. **`Result<serde_json::Value, String>`** — hybrid; `adb_connect`,
   `adb_pair`, `adb_disconnect`, `kill_adb`, `batch_*`.

The frontend cannot discriminate "device offline" from "IO error"
from "protocol violation" — every failure looks the same. There
are 85+ `.map_err(|e| e.to_string())` sites; the type is lost at
every one.

The natural fix would be `Result<T, AppError>` everywhere. But
that changes the JSON on the wire for every legacy command
simultaneously — a breaking change disguised as a refactor.

## Decision

Introduce `AppError` (in `src-tauri/src/error.rs`) additively and
freeze the IPC contract:

- `AppError` variants each map to one failure domain (device
  offline, IO, network, script, etc.). Serialises as
  `{ kind, message }` with `kind` in camelCase.
- **New code** returns `AppResult<T>`. When Tauri serialises
  `Err(AppError::...)`, the frontend sees `{ kind, message }`.
- **Legacy commands** keep their current envelope. `AppError`
  hasn't touched them.
- **`docs/ipc-surface.md`** is the authoritative catalogue.
  Every refactor commit MUST leave its diff empty. The test
  `src-tauri/tests/command_surface.rs` enforces name-set
  consistency; error-shape enforcement is manual today and could
  become a per-command golden test in a future PR.
- When a command **is** migrated to `AppResult`, its serialisation
  must produce **byte-identical JSON** to what it produced before,
  which usually means writing a custom `serde` shim for that
  command's return type — not a blanket change.

## Consequences

**Positive**:
- New commands land with typed errors from day one.
- The 10 `AppError` variants form a vocabulary future migrations
  can slot into. `Other(String)` is the escape hatch for
  stringly-typed legacy sites during transitional PRs.
- `From<io::Error>`, `From<reqwest::Error>`, `From<serde_json::Error>`,
  and `From<String>` let `?` work through all the common failure
  sources — new code is `AppResult` throughout without ceremony.
- Snapshot test: `serialises_to_kind_and_message` locks the wire
  shape. If someone accidentally changes the serde attributes,
  a red test rings the alarm before it hits the frontend.

**Negative**:
- Two error paradigms coexist indefinitely. A new contributor
  reading two adjacent commands might see `.map_err(|e|
  e.to_string())` and `AppError::AdbCli(...)` in the same file.
- `Other(String)` is a live temptation. Discipline (or a
  future clippy lint) needed to keep it from becoming the
  catch-all every future variant should have been.

**Neutral**:
- Full migration is out of scope for this refactor. Each command's
  migration is its own PR, with a diff-clean `docs/ipc-surface.md`
  as the acceptance criterion.
- Deleting `Other(String)` and dropping `From<String>` is a
  future signal that migration is complete.

---

## Amendment (PR-18): Full migration complete, freeze redefined

Status: Accepted
Date: 2026-08

### What changed

PR-18 migrated **every** `#[tauri::command]` to `AppResult<T>` where `T`
is a struct in `src-tauri/src/commands/wire.rs` (or a primitive
/ tuple / unit for Style-N commands). The three legacy envelope styles
(A, B, C) are gone at the command boundary. The IPC contract now has a
**single** error shape on the wire — `{ kind, message }`.

Additions to `AppError`:

- `Timeout(String)` — wall-clock timeouts (adb-connect 5s, control-socket
  read, session-header read, etc.). Distinct from `ScrcpyStartTimeout(u16)`
  which carries a port number.
- `SpawnFailed(String)` — process spawn failures, distinct from `AdbCli`
  (which is "adb ran but exited non-zero").

Additions to the `From` impl set:

- `From<zip::result::ZipError> → Io`
- `From<broadcast::error::SendError<T>> → DeviceNotConnected`
- `From<tauri::Error> → Other` (transitional; a specific variant should
  emerge when a second call site needs it)
- `From<tokio::time::error::Elapsed> → Timeout`

`AppError::Other` is now `#[deprecated]` — its presence in a new PR is a
signal that a proper variant should be added. Existing uses are gated
behind `#[allow(deprecated)]` at the module and test scope.

### What "frozen" means now

The pre-PR-18 rule "each command's wire shape is frozen" is replaced by:

1. **Ok payload shape is frozen.** Every field name in `commands/wire.rs`
   is authoritative and locked by `docs/ipc-surface.md`. Adding a field is
   a breaking change (frontend may not expect it); renaming is a breaking
   change; removing is a breaking change.
2. **`AppError` kind vocabulary is frozen.** Renaming a variant, changing
   its `serde` attributes, or adding a variant without a matching frontend
   `AppErrorKind` update is broken. Two tests catch drift:
   - `src-tauri/tests/error_wire.rs::kind_values_are_stable_camel_case`
   - `src/services/__tests__/appError.test.ts`
3. **`{ kind, message }` object shape is frozen.** Adding a third key to
   the serialised `AppError` breaks the frontend `isAppError` discriminator.
   `tests/error_wire.rs::every_wire_object_has_exactly_kind_and_message_keys`
   catches this.

### Business-success `.success: bool` semantics

A handful of Ok payloads still carry a `success: bool` field:

- `AdbOk.success` (on `adb_connect`, `adb_pair`, `push_file`, etc.) —
  encodes **business** success. `success: false` means "adb ran and told
  us the operation failed" (e.g. "cannot connect to X").
- `AdbShellOk.success` — `adb shell` exit code.
- `ScrcpyOptionsOk.success` — scrcpy `--list-*` exit code.
- `TerminalOk.success` — freeform terminal-passthrough exit code.
- `BinaryStatus.found` — scrcpy installation status (also
  business-encoded).

**These are Ok, not Err.** IPC-layer failures (spawn, timeout, io) always
reject with an `AppError`. The load-bearing distinction lives in
`useDeviceRegistry.ts::connectDevice`, which:

- inspects `AdbOk.message` for `"failed to connect"` / `"cannot connect"`
  substrings to trigger a disconnect-and-reconnect retry (business-failure
  path — adb returned but the device refused);
- **and** catches `AppError::Timeout` via `isAppErrorOfKind(e, 'timeout')`
  to trigger the same retry (IPC-failure path — adb never returned in 5s).

### Enforcement

Rust test suite:

- `tests/command_surface.rs::every_tauri_command_returns_appresult_or_style_n`
  — lints every `#[tauri::command]` for the return type.
- `tests/command_surface.rs::no_stringly_error_erasure_in_command_bodies`
  — lints every command body for `.map_err(|e| e.to_string())`.
- `tests/error_wire.rs::all_variants_have_stable_wire_shape` — table-based
  snapshot of every `AppError` variant's JSON.

Frontend:

- `src/services/appError.ts` — the type mirror + `isAppError` /
  `appErrorMessage` / `isAppErrorOfKind` helpers.
- `src/services/__tests__/appError.test.ts` — pins the load-bearing
  `'timeout'` / `'adbCli'` kind strings that `useDeviceRegistry` relies on.

### Follow-up work (completed)

The three follow-ups originally listed here — landed together in the
PR-18 follow-up commit:

- **`classify_mirror_error` prefix-matching removed.** `find_free_port`,
  `start_server_and_connect`, `start_mirror_stream`, and
  `ensure_control_alive_with_app` now return `AppResult<T>` directly.
  Each error site constructs its variant explicitly — port-specific
  scrcpy-server timeouts route to `ScrcpyStartTimeout(u16)`,
  adb non-zero exits to `AdbCli`, adb spawn failures to `SpawnFailed`,
  session-header / codec-id read failures to `ScrcpyProtocol`,
  missing `scrcpy-server.jar` to `BinaryNotFound`.
- **`AppError::Other` no longer has production callers.** Two new
  variants introduced: `PathResolve(String)` for
  `Manager::path().video_dir()` / `.download_dir()` failures
  (used by `save_report` / `get_videos_dir`), and `WindowInit(String)`
  for `WebviewWindowBuilder::build` (used by `open_device_window`).
  `Other` remains in the enum, undeprecated, as a safety valve for
  future one-off variants that don't yet warrant their own kind.
- **`From<String>` / `From<&str>` for `AppError` deleted.** The blanket
  `From<tauri::Error> for AppError → Other` impl also deleted — both
  the domain layer's `Result<T, String>` seam (Rhai bindings) and the
  Tauri plumbing errors now stringify or classify explicitly at their
  boundary via `.map_err(AppError::X)`.

Variant count: **14** (was 12 pre-follow-up). Frontend
`AppErrorKind` union updated to match; both
`tests/error_wire.rs::all_variants_have_stable_wire_shape` (Rust)
and `appError.test.ts` (TS) lock the new vocabulary.
