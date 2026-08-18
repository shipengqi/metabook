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
