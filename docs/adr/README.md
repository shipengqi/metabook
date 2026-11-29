# Architecture Decision Records

Numbered, dated records of decisions that shape the codebase.
Each ADR is short and self-contained: **Context** → **Decision**
→ **Consequences**. Part of the [documentation map](../README.md).

**Keep this index in sync**: adding an ADR file also means adding its row below.

- ADR-001 — Introduce a `TauriClient` seam on the frontend
- ADR-002 — Introduce an `AdbClient` façade on the backend *(superseded by ADR-008)*
- ADR-003 — `scrcpy_server` jar locator is a function, not a trait *(Amendment PR-12: `ScrcpyServer` struct promotion, same module)*
- ADR-004 — Defer `DeviceRegistry` state consolidation *(superseded by ADR-007)*
- ADR-005 — Introduce `AppError` while freezing the IPC contract *(Amendment PR-18: full migration)*
- ADR-006 — Rhai bindings use a helper function, not a `bind_control_op!` macro
- ADR-007 — `DeviceRegistry` consolidation (PR-14)
- ADR-008 — `AdbBridge` trait + `MockAdb` test adapter (PR-11; supersedes ADR-002)
- ADR-009 — `domain/scripts/bindings/*` retains three `commands::` back-edges by design
- ADR-010 — End-to-end testing with WebdriverIO + tauri-driver
- ADR-011 — User API key in the system credential store *(accepted; real endpoint integration/release configuration blocked)*
- ADR-012 — Persist the client id in the native credential store
- ADR-013 — Keep livesrv Script capabilities in Script modules

## When to add an ADR

- A change adds a new port, seam, or module boundary.
- A change touches naming (e.g. renaming a legacy concept).
- A change **defers** a plan item (like ADR-004 for `DeviceRegistry`).
- Anything a future contributor would ask "why did we do it this way?" about.

## Format

```
# ADR-NNN — Title

Status: Accepted | Superseded by ADR-XXX | Deprecated
Date: YYYY-MM-DD

## Context
What was the situation before? What forces are at play?

## Decision
What did we decide, in one paragraph?

## Consequences
What follows from the decision? Positive, negative, and neutral.
```

Keep them under 300 lines. If it takes longer, the decision probably
needs breaking into pieces.
