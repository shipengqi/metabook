<!--
Thanks for the PR! Please skim CLAUDE.md before opening if you haven't lately —
the invariants below aren't stylistic preferences; several are enforced by tests
in `src-tauri/tests/` and will fail CI if broken.

Delete sections that don't apply. Keep it terse.
-->

## What & why

<!-- One paragraph. What does this PR change, and why now? Link the issue/ADR
     that motivated it. -->

## How

<!-- Bullet-point the approach — the reviewer's mental model, not a diff recap.
     Call out anything non-obvious. -->

-

## Testing

<!-- Delete rows that don't apply. -->

- [ ] `npm run lint` (tsc --noEmit) passes
- [ ] `npm test` (vitest) passes
- [ ] `cargo test --manifest-path src-tauri/Cargo.toml` passes
- [ ] `npm run e2e` passes locally on Windows, OR CI `e2e-windows` is green
- [ ] Manually smoke-tested via `npm run tauri dev` — verified the three
      pillars affected (mirroring/input, device management, Rhai scripts)

### E2E coverage

<!-- Per ADR-010 §Conventions established: new feature PRs SHOULD include an
     e2e spec touching the new flow. If you didn't add one, say why here
     (e.g. "covered by existing multi-script.spec.ts", "backend-only change",
     "macOS-shaped code path — see ADR-010"). -->

- New spec(s) added: <!-- e2e/specs/xxx.spec.ts, or "none" + reason below -->
- Reason for no e2e spec (if applicable):

## Invariants I checked (CLAUDE.md)

<!-- Tick the ones this PR touches; delete the rest. -->

- [ ] **#1 Version alignment** — `package.json`, `src-tauri/tauri.conf.json`,
      `src-tauri/Cargo.toml` bumped together in this commit
- [ ] **#2 Tauri crate ↔ npm lockstep** — Rust `tauri` and
      `@tauri-apps/api`/`cli` share major.minor
- [ ] **#3 IPC surface (frozen post-PR-18)** — `docs/ipc-surface.md` diff is
      empty, OR this PR is explicitly a breaking IPC change and the diff is
      called out below. `command_surface.rs` + `error_wire.rs` still pass.
- [ ] **#4 Vite / rolldown / oxc quirks** — no revert of `manualChunks`
      function form, `minify: "oxc"`, `oxc:` block, or the `as any` cast
- [ ] **#5 Rust release profile** — new Rust deps justified for weight; prefer
      `default-features = false`

### IPC surface diff (only if Invariant #3 is intentionally broken)

<!-- Paste the `docs/ipc-surface.md` diff, and note the frontend
     (`src/services/appError.ts::AppErrorKind`) + Rust (`AppError` variants)
     changes made in lockstep. -->

## Docs

- [ ] README updated in the same commit that changed the behaviour it
      describes (Housekeeping rule)
- [ ] ADR added under `docs/adr/` for any significant decision
- [ ] `data-testid` additions go through `e2e/helpers/testids.ts` (single
      source of truth) and are used via a Page Object in `e2e/pageobjects/`

## Screenshots / recordings

<!-- Optional. Especially useful for UI or mirror-pipeline changes. -->
