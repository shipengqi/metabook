# Architecture Decision Records

Numbered, dated records of decisions that shape the codebase.
Each ADR is short and self-contained: **Context** → **Decision**
→ **Consequences**.

- ADR-001 — Introduce a `TauriClient` seam on the frontend
- ADR-002 — Introduce an `AdbClient` façade on the backend
- ADR-003 — `scrcpy_server` jar locator is a function, not a trait
- ADR-004 — Defer `DeviceRegistry` state consolidation *(superseded by ADR-007)*
- ADR-005 — Introduce `AppError` while freezing the IPC contract
- ADR-006 — Rhai bindings use a helper function, not a `bind_control_op!` macro
- ADR-007 — `DeviceRegistry` consolidation (PR-14)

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
