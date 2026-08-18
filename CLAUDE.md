# CLAUDE.md — Metabook

Agent-facing project conventions. Human contributors should read this too; the
audience is anyone (or anything) about to edit code in this repo.

Metabook is a **Tauri v2 desktop GUI** wrapping [scrcpy](https://github.com/Genymobile/scrcpy) —
React 19 + Rust backend. Three functional pillars: mirroring/input, device
management, and an embedded Rhai script engine for automation.

For end-user features and workflow, see [GUIDE.md](GUIDE.md).
For domain vocabulary (Device, Session, Coord, TauriClient, …), see
[CONTEXT.md](CONTEXT.md).
For decisions and their rationale, see [docs/adr/](docs/adr/).
For the invariants that must survive every refactor, keep reading.

---

## Invariants (things that MUST NOT change without a coordinated commit)

### 1. Version alignment across three files

`package.json`, `src-tauri/tauri.conf.json`, and `src-tauri/Cargo.toml` MUST
carry the same version string. Bump all three in the **same commit** — the
release CI diffs them and fails otherwise.

### 2. Tauri crate ↔ npm package major.minor lockstep

The Rust crate `tauri` and the npm packages `@tauri-apps/api` /
`@tauri-apps/cli` MUST share the same **major.minor**. See
[README §Upgrading Tauri](README.md#upgrading-tauri) for the exact recipe.
Dependabot is deliberately restricted on `@tauri-apps/*` in
`.github/dependabot.yml` — do not "fix" that restriction.

### 3. IPC surface is frozen

Every `#[tauri::command]` name, parameter list, and return-value shape is a
contract with the frontend. The catalogue lives at `docs/ipc-surface.md`.
**A refactor commit whose `docs/ipc-surface.md` diff is non-empty must be
reviewed as a breaking change, not a refactor.** Rust-side `AppError`
serialization (once introduced) must preserve legacy envelope shapes such as
`{success: bool, message: string}` and `{error: string}`. The Rust test
`src-tauri/tests/command_surface.rs` cross-checks the doc against the runtime
handler table.

### 4. Vite 8 / rolldown / oxc quirks (don't revert)

Documented inline in [`vite.config.ts`](vite.config.ts). Key points:

- Vite 8's bundler is **rolldown**; `manualChunks` must use the **function
  form** — object form throws at build time.
- Vite 8 replaced esbuild with **oxc**. Use `minify: "oxc"` and
  `oxc: { drop: [...] }`, NOT `minify: "esbuild"` or a top-level `esbuild:`
  block (the latter triggers the deprecated `transformWithEsbuild` path).
- The `oxc` top-level field is valid at runtime but not yet on `UserConfig`'s
  TS type — the config uses an `as any` cast around that block. Preserve it.
- Build target: `chrome120` (Tauri's WebView2/WebKitGTK is recent enough).
- Vendor chunks split into `react` and `tauri`.
- `console` and `debugger` are stripped from production builds by
  `oxc.drop: ["console", "debugger"]`. Do not add `console.log` and assume it
  survives to production.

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

Binary size and startup latency matter. New Rust dependencies should justify
their weight; prefer default-features = false when reasonable.

---

## Layout

```
metabook/
├── src/                       React 19 + TypeScript frontend
│   ├── App.tsx                Top-level layout & providers
│   ├── main.tsx               React entry
│   ├── components/            UI (grouped by feature; multi/ is the group-control mode)
│   ├── contexts/              React contexts (MultiDeviceContext, ...)
│   ├── hooks/                 useScrcpy, useMultiDevice, useDeviceConfigs, ...
│   ├── i18n/                  Locales (zh-CN, en) + provider
│   ├── services/              (to be added) TauriClient IPC layer
│   ├── test/setup.ts          Vitest jsdom setup
│   ├── types/                 Cross-module TS types
│   └── windows/               Standalone Tauri window entrypoints (e.g. DeviceControlWindow)
├── src-tauri/                 Rust backend
│   ├── src/
│   │   ├── main.rs            6-line shim → metabook_lib::run()
│   │   ├── lib.rs             Tauri builder + State registrations + invoke_handler!
│   │   ├── commands/          #[tauri::command] functions (adb, mirror, script, input, setup)
│   │   └── scrcpy/            scrcpy wire protocol (constants, control_msg, control_socket)
│   ├── tests/                 Rust integration tests
│   └── Cargo.toml
├── automation/                RUNTIME data — sample Rhai scripts + configs
│   ├── configs/               ui_coords.json, backend.json, oss.json (all gitignored)
│   ├── dy/                    Sample scripts
│   ├── examples/              Reference scripts
│   └── screenshots/           Capture output directory
├── scripts/                   BUILD tooling (Node) — prepare-binaries.mjs
├── docs/
│   ├── ipc-surface.md         Authoritative list of every Tauri command + signature
│   └── adr/                   Architecture decision records
├── README.md
├── GUIDE.md                   End-user guide (zh + en)
└── CLAUDE.md                  ← you are here
```

**Do not confuse `scripts/` with `automation/`.** `scripts/` is build tooling
(currently one Node script that downloads and unpacks scrcpy binaries).
`automation/` is where the app's runtime Rhai scripts and their configs live —
users point the app at this directory (or a copy) via `scriptsDir`.

---

## Coding conventions

### Frontend

- **TypeScript strict is on.** `npm run lint` runs `tsc --noEmit`.
- **All Tauri IPC MUST go through `src/services/tauriClient.ts`** (once
  introduced by PR-1 of the architecture plan). Direct `invoke("...")` from
  components is a code smell — the string is the contract; a typed method is
  the interface.
- **Hooks are the seam for React state.** New cross-cutting state gets a hook
  in `src/hooks/`, not a random top-level `useState` in `App.tsx`.
- **i18n**: any user-visible string goes through `useI18n().t(...)`. Log
  strings (`setLogs(prev => [..., t('logs.foo')])`) count.
- **localStorage keys** are prefixed `scrcpy_` for legacy compatibility with
  older Metabook builds. New keys should also use this prefix so a downgrade
  doesn't lose settings.

### Rust

- **Every `#[tauri::command]` is a thin adapter.** Business logic belongs in
  `src-tauri/src/domain/` (to be introduced by PR-8..PR-16). Commands should
  be 5–15 lines: parse args, call one domain method, wrap the result.
- **Errors are typed.** New code returns `AppResult<T>` (once `error.rs`
  lands). Legacy commands still returning `{success, message}` envelopes must
  keep that shape at the IPC boundary — see Invariant #3.
- **No `.unwrap()` in command paths.** Use `?` with `AppError` (or
  `.map_err(|e| e.to_string())` for legacy code paths that already return
  `Result<T, String>`).
- **Locks are short.** Never hold a `parking_lot::Mutex` across an `.await`.
  Clippy will yell (`clippy::await_holding_lock`) once enabled.
- **Windows subprocess flag** `CREATE_NO_WINDOW` must be set on every
  external process spawn on Windows — otherwise a console window flashes.
  Route all spawns through the domain layer's helper (currently
  `commands/mod.rs::create_command`, later `AdbClient::spawn_cmd`).
- **JSON envelope shape** (`{success, message}` vs `{error, ...}`) is
  determined by legacy contract; do not introduce a fourth style. New
  commands should return `AppResult<T>` and let serde handle it.

---

## Testing

- **Frontend**: `npm test` runs Vitest (jsdom). Existing coverage is thin;
  the plan calls for render smoke tests on `App`, `Header`, `MultiDeviceView`,
  `DeviceGroupPanel`, `MultiToolbar`, `ThemedModal` — mock
  `@tauri-apps/api/core#invoke`.
- **Rust**: `cargo test --manifest-path src-tauri/Cargo.toml`. The
  `tests/command_surface.rs` integration test enforces the `docs/ipc-surface.md`
  contract; if it fails, either the doc or the handler table drifted.
- **Manual smoke** (before every non-trivial PR): `npm run tauri dev`, then
  exercise the three pillars — see `docs/ipc-surface.md` verification section.

---

## Housekeeping rules

- **Delete dead code, don't comment it out.** Rust's
  `#[allow(dead_code)]` on genuine WIP is fine; commented-out blocks aren't.
- **New crate/npm dependency**: justify it in the commit message. Weight
  matters (see Invariant #5).
- **README stays factually accurate.** If a section describes behaviour that
  no longer exists (e.g. Python script support supplanted by the Rhai
  engine), update it in the same commit that changed the behaviour.
- **ADRs go in `docs/adr/`.** One decision per file, numbered sequentially.
  See the "Architecture decision records" section of the plan file at
  `.claude/plans/mattpocock-skills-improve-codebase-arch-lexical-blossom.md`
  for the initial six.
