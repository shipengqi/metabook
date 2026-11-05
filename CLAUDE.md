# CLAUDE.md — Metabook

Agent-facing conventions for a **Tauri v2 desktop GUI** wrapping [scrcpy](https://github.com/Genymobile/scrcpy)
(React 19 + Rust). Three pillars: mirroring/input, device management, embedded Rhai script engine.

See also: [docs/README.md](docs/README.md) (documentation map), [GUIDE.md](GUIDE.md) (users), [CONTEXT.md](CONTEXT.md) (domain vocab), [docs/adr/](docs/adr/) (decisions + rationale).

---

## Exploring the codebase (MUST)

This repo is indexed by CodeGraph (`.codegraph/`) and graft (`graft/`).
**You MUST consult the index before grep/find or Read** for any "how does X work" /
"where is X" / "what calls X" question, and before editing a symbol whose blast
radius you don't already know.

- MCP: `codegraph_explore` or `graft_find_code` — one call returns line-numbered
  source + call paths (including dynamic-dispatch hops grep can't follow). Treat
  results as already Read; do NOT re-open those files.
- Shell fallback: `codegraph explore "<...>"` or `graft ask "<...>" --source`.

**Skip only when you already know the exact file:line** (e.g. bumping a version
string in `package.json`).

---

## Invariants (MUST NOT change without a coordinated commit)

### 1. Version alignment
`package.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` MUST carry
the same version, bumped in the **same commit** — release CI diffs them.

### 2. Tauri crate ↔ npm major.minor lockstep
Rust `tauri` and npm `@tauri-apps/api` / `@tauri-apps/cli` MUST share
major.minor. See [README §Upgrading Tauri](README.md#upgrading-tauri).
Dependabot is deliberately restricted on `@tauri-apps/*` — don't "fix" it.

### 3. IPC surface is frozen (post-PR-18)
See [ADR-005](docs/adr/ADR-005-app-error-with-ipc-freeze.md). Catalogue:
`docs/ipc-surface.md`. **A refactor commit with a non-empty
`docs/ipc-surface.md` diff must be reviewed as a breaking change.**

Contract:
- Every `#[tauri::command]` returns `AppResult<T>` (`T` = struct in
  `commands/wire.rs`, or Style-N primitive: `String`, `()`, `(u32,u32)`,
  `Vec<u8>`, `Vec<BatchResult>`).
- Err serialises to `{ kind, message }` via `AppError`. `kind` vocabulary locked
  by `tests/error_wire.rs` (Rust) + `src/services/appError.ts::AppErrorKind` (TS)
  — change both together.
- `.success: bool` in an Ok payload = business-success, NOT IPC-success. Spawn
  failure / 5s timeout MUST reject with `AppError::SpawnFailed` / `Timeout`.
  `useDeviceRegistry`'s retry heuristic depends on this.

Enforced by `tests/command_surface.rs` (3 tests) + `tests/error_wire.rs`.

### 4. Vite 8 / rolldown / oxc quirks (don't revert)
See inline comments in [`vite.config.ts`](vite.config.ts):
- Bundler is **rolldown**; `manualChunks` MUST use **function form**.
- Minifier is **oxc**: `minify: "oxc"` + `oxc: { drop: [...] }`. Do NOT set
  `minify: "esbuild"` or a top-level `esbuild:` block.
- `oxc` field is runtime-valid but not on `UserConfig`'s TS type — preserve the
  `as any` cast.
- Target `chrome120`; vendor chunks split `react` / `tauri`.
- `console` + `debugger` stripped from prod — don't rely on `console.log` in prod.

### 5. Rust release profile is aggressive
`src-tauri/Cargo.toml`:
```toml
[profile.release]
lto = "thin"
codegen-units = 1
strip = "symbols"
panic = "abort"
opt-level = 3
```
Justify new Rust deps by weight; prefer `default-features = false`.

---

## Layout

Frontend: `src/` — `App.tsx`, `main.tsx`, `components/` (feature-grouped; `multi/`
is group-control), `contexts/`, `hooks/`, `i18n/`, `services/` (TauriClient IPC
layer — see [ADR-001](docs/adr/ADR-001-tauri-client-seam.md)), `types/`,
`windows/` (standalone Tauri window entries),
`test/setup.ts` (Vitest jsdom).

Backend: `src-tauri/src/` — `main.rs` (shim), `lib.rs` (builder + invoke_handler),
`commands/` (thin `#[tauri::command]` adapters), `scrcpy/` (wire protocol), plus
`tests/` for integration.

Runtime vs build:
- `automation/` — **runtime** Rhai scripts + configs (`configs/`, `dy/`,
  `examples/`, `screenshots/`); configs are gitignored; users point `scriptsDir`
  here.
- `scripts/` — **build** tooling (Node), currently `prepare-binaries.mjs`.

Docs: [docs/README.md](docs/README.md) is the map. Normative: `docs/ipc-surface.md`
(authoritative Tauri command list) and `docs/api-key-spec.md` (API key contract).
Operational: `docs/e2e.md`. Decisions: `docs/adr/`. Historical, non-normative:
`docs/archive/`.

**Don't confuse `scripts/` with `automation/`.**

---

## Coding conventions

### Frontend
- TypeScript strict is on; `npm run lint` = `tsc --noEmit`.
- All Tauri IPC MUST go through `src/services/tauriClient.ts` — direct
  `invoke("...")` in components is a code smell.
- Cross-cutting state → hook in `src/hooks/`, not `useState` in `App.tsx`.
- Every user-visible string (including log strings) goes through `useI18n().t(...)`.
- localStorage keys prefixed `scrcpy_` (legacy compat — don't rename).

### Rust
- Every `#[tauri::command]` is a thin adapter (5–15 lines): parse, call one
  domain method, wrap. Business logic in `src-tauri/src/domain/`.
- Every command returns `AppResult<T>`. Pick a specific `AppError` variant; add
  a new one rather than using `AppError::Other` (reserved as a safety valve —
  prefer a specific variant).
- **No `.map_err(|e| e.to_string())` in command bodies.** `From<E> for AppError`
  covers `io`, `reqwest`, `serde_json`, `zip`, `broadcast::SendError`, `tauri`,
  `tokio::time::error::Elapsed` — `?` just works. Rhai binding helpers
  (`send_hid_*`, `run_control_op`, …) keep `Result<_, String>` because
  `Box<EvalAltResult>: From<String>`; exempted set lives in
  `tests/command_surface.rs::no_stringly_error_erasure_in_command_bodies`.
- **No `.unwrap()` in command paths.**
- Never hold `parking_lot::Mutex` across `.await` (clippy: `await_holding_lock`).
- Windows subprocess spawns MUST route through `commands/mod.rs::create_command`
  so `CREATE_NO_WINDOW` is applied. Adb-specific spawns can go through
  `SystemAdb` / `AdbBridge` (see [ADR-008](docs/adr/ADR-008-adb-bridge-trait.md))
  instead — those wrap `create_command`.
- Don't invent a fourth JSON envelope shape — return `AppResult<T>` and let
  serde handle it.

---

## Testing

- Frontend: `npm test` (Vitest + jsdom); mock `@tauri-apps/api/core#invoke`.
- Rust: `cargo test --manifest-path src-tauri/Cargo.toml`.
  `tests/command_surface.rs` enforces the `docs/ipc-surface.md` contract.
- Manual smoke: `npm run tauri dev` + verify the three pillars per
  `docs/ipc-surface.md`.
- **E2E**: `npm run e2e` — WebdriverIO + `tauri-driver` against the release
  binary; `adb`/`scrcpy` swapped for fakes in `e2e/fake-bins/`. Day-to-day
  operational guide (fixtures, PageObject rules, CI artifact reading) in
  [`docs/e2e.md`](docs/e2e.md); rationale and operational gotchas in
  [ADR-010](docs/adr/ADR-010-e2e-with-tauri-driver.md).
  Key rules:
  - `METABOOK_E2E=1` + `METABOOK_E2E_BIN_DIR=<abs>` reroutes `get_binary_path`.
  - **macOS unsupported** (no `WKWebViewDriver`); CI `e2e-windows` is the truth.
  - `data-testid` values live in **`e2e/helpers/testids.ts`** — single source
    of truth. Apply them only to nodes a spec locates; production CSS MUST NOT
    select on `data-testid`.
  - Per-instance identifiers use `data-testid="<name>-<param>"` (e.g.
    `device-card-emulator-5554`). "All instances of a widget" use the
    side-channel `data-testclass="<name>"` — see `DeviceCard.tsx`.
  - Selectors go through **Page Objects** in `e2e/pageobjects/` (e.g.
    `DeviceGridPage.ts`, `HeaderPage.ts`) — specs MUST NOT call
    `$('[data-testid=...]')` directly.
  - New feature PRs SHOULD include at least one e2e spec touching the new
    flow, or explain in the PR description why it's covered elsewhere.

---

## Housekeeping

- **Root Markdown is closed**: only `README.md`, `GUIDE.md`, `CLAUDE.md`,
  `CONTEXT.md`. Living docs go in `docs/`; one-off agent reports, design drafts
  and delivery logs go in `docs/archive/` with a `YYYY-MM-DD-` prefix and a
  "historical, not normative" banner. See [docs/README.md](docs/README.md).
- Delete dead code — don't comment it out (`#[allow(dead_code)]` on genuine WIP
  is fine).
- New crate/npm dep: justify weight in the commit message (see Invariant #5).
- README stays factually accurate — update it in the same commit that changed
  the behaviour it describes.
- ADRs go in `docs/adr/`, one decision per file, numbered sequentially — **and
  add the matching row to `docs/adr/README.md` in the same commit**.
