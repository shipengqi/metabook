# ADR-001 — Introduce a `TauriClient` seam on the frontend

Status: Accepted
Date: 2026-08

## Context

Before this refactor, ~30 call sites across 8 TypeScript files
invoked Tauri commands directly by bare string:

```ts
const res = await invoke('get_devices', {
  customPath: customPath || config.scrcpyPath,
});
```

That produced three cumulative problems:

1. **No compile-time protection against renames.** Command names
   were strings. Grep was the only refactor tool. Silent drift
   between the Rust `#[tauri::command]` name and the TS `invoke("...")`
   argument was possible.
2. **Repeated argument-defaulting boilerplate.** The
   `customPath: customPath || config.scrcpyPath` pattern was
   written by hand in ~15 places. Forgetting the default silently
   changed behaviour to "always use system PATH."
3. **Testing pain.** Every component or hook that touched a device
   had to individually mock `@tauri-apps/api/core#invoke`. Each
   test file re-derived the mock shape.

Two-adapter test (mattpocock deep-module rule): does the seam have
at least two real implementations? Yes — production (`invoke`) and
tests (in-memory) are both needed.

## Decision

Introduce a single `TauriClient` interface (`src/services/tauriClient.ts`)
with one method per registered command. Two adapters implement it:

- `RealTauriClient` (`tauriClient.real.ts`) — the only module in the
  codebase allowed to import from `@tauri-apps/api/core#invoke`.
- `FakeTauriClient` (`tauriClient.fake.ts`) — an in-memory stub
  whose methods return happy-path defaults. Tests override methods
  per-instance with `client.getDevices = vi.fn().mockResolvedValue(...)`.

Expose it via a React Context (`TauriClientProvider` +
`useTauriClient()`). The Provider defaults to the production
singleton if no `value` prop is passed — so components that opt into
`useTauriClient()` before `<TauriClientProvider>` is mounted still
work in production. Tests supply a `FakeTauriClient` explicitly.

## Consequences

**Positive**:
- One place to add a command (interface + Real + Fake). Compiler
  catches signature drift.
- Argument-defaulting collapses to the caller passing (or omitting)
  `customPath`. No manual `|| config.scrcpyPath` fallback.
- Component tests need one `TauriClientProvider` wrap; the FakeTauriClient
  covers every command by default.
- Sets up ADR-005's `AppError` migration: when the Rust side starts
  returning typed errors, the interface tightens its return types
  without touching call sites.

**Negative**:
- Every new command is now three files (interface + Real + Fake)
  instead of one `invoke("...")` line.
- The fallback-in-Provider (production singleton if no `value`)
  is a small footgun: an accidentally-untested code path will
  work in production but not report the missing provider.

**Neutral**:
- The `Channel<FramePayload>` binary IPC primitive stays as a
  direct `@tauri-apps/api/core` import in `DeviceStream.tsx` —
  it's a transport, not a command, so it's outside the seam.
