# E2E — how to run, extend, and read failures

Operational guide for Metabook's WebdriverIO + tauri-driver suite. The
**why** lives in [ADR-010](adr/ADR-010-e2e-with-tauri-driver.md); the
**operational gotchas** table is in the same ADR under
§"Operational gotchas". This file is the day-to-day cheatsheet.

**Windows-only.** macOS has no `WKWebViewDriver`; local dev on macOS
must fall back to Vitest + `npm run tauri dev`. See ADR-010 §macOS.

---

## Running

```bash
# Full loop (fake-bins → e2e build → wdio)
npm run e2e

# Individual steps
npm run e2e:fake-bins   # cargo build the two Rust fake CLIs
npm run e2e:build       # tauri build --debug --no-bundle with e2e overlay
npm --prefix e2e run test               # wdio only (needs the above two)
npm --prefix e2e run test:boot          # single-spec smoke
```

Under-the-hood env vars (set automatically by `wdio.conf.ts::beforeSession`):

- `METABOOK_E2E=1` — flips `commands/mod.rs::get_binary_path` to the
  shim
- `METABOOK_E2E_BIN_DIR=<abs>` — where fake `adb.exe` / `scrcpy.exe`
  live
- `METABOOK_E2E_FIXTURE=<name>` — argv-scoped fake-adb behaviour;
  see the fixture table below

---

## API key flow and isolation

Optional standalone harness tests on Node 24+: node --experimental-strip-types --test e2e/helpers/apiKeyServer.test.mjs. These cover HTTP fixtures and unsafe cleanup namespace rejection, not IPC or Credential Manager.

The harness requires the debug binary; it never falls back to release. beforeSession starts a Node HTTP server on a random loopback port and provides METABOOK_E2E_VALIDATE_URL and a unique METABOOK_E2E_CREDENTIAL_NAMESPACE (wdio-UUID). Rust only enables these settings in debug builds with METABOOK_E2E present. The server accepts public, worthless fixture keys entered through the password UI, returns 204/401/429/500, and supports disconnects and delays. It never records request headers or response bodies. No key is supplied through environment variables or build configuration.

All existing specs configure their fixture through ApiKeySettingsPage using real UI/IPC. localStorage still supplies the scripts-directory fixture and first-use UI preference; it contains no key or API-valid override. api-key.spec.ts covers unconfigured → save → gate enabled → rejected replacements preserve the original → successful replacement → native process restart → current 401/network failure and retry → deletion → native restart remains unconfigured. reloadSession creates a new native session; the restart helper also verifies Windows debug application PIDs changed. The same driver retains the isolated namespace and service URL across restarts; a page reload alone is not persistence acceptance.

Cleanup runs through the settings UI in finally and the WDIO after hook. If the native UI/session is unavailable, afterSession deletes only the exact Windows generic credential target for its validated wdio namespace using CredDeleteW, treating NoEntry as success, and stops the server. It never enumerates credentials or touches the production service. A runner forcibly terminated before hooks complete may require cleanup of its isolated test item; do not delete production credentials.

WDIO logLevel is silent and native driver protocol output is drained without being persisted, so setValue/elementSendKeys arguments cannot appear in routine logs. Do not enable debug/trace logging for key tests. Failure screenshots first clear password DOM properties; diagnostic HTML is collected from a clone with password inputs removed, never raw getPageSource. Assertions return only a boolean for password clearing and do not return or snapshot its value.

Windows Credential Manager acceptance requires running npm run e2e on Windows with tauri-driver and msedgedriver installed. macOS has no WKWebViewDriver; manually smoke-test the UI, actual Keychain authorization and process restart. Linux requires checking unlocked, locked, and absent Secret Service states. Vitest fake-client coverage and harness type-checking do not establish those platform flows.

For normal development, put the public METABOOK_VALIDATE_URL in the gitignored repo-root
`.env`; `src-tauri/build.rs` loads it at compile time, so no shell export is needed.
Production/CI exports `vars.METABOOK_VALIDATE_URL` in the build step instead, and that
exported value takes precedence over `.env`. Both http and https are accepted; a
deployment-confirmed address is still required for real-service acceptance, since the
local harness does not validate the deployed service.

---

## Fixture table

`fake-adb` reads `METABOOK_E2E_FIXTURE` on every invocation (each
`adb …` shell-out is a new process). Per-spec mapping lives in
`e2e/helpers/fixtures.ts::SPEC_FIXTURE_MAP`. Fixtures currently
implemented in fake-adb:

| Fixture | Effect | Used by |
|---|---|---|
| `default` | 2 online devices; pair / connect / kill / forward all succeed | boot, mirror, multi-script, kill-adb, terminal-cmd, pair-success, stop-script |
| `empty` | 0 devices | empty-grid |
| `one_offline` | `emulator-5554=device`, `emulator-5556=offline` | mixed-devices |
| `connect_fail` | `adb connect <ip>` prints `cannot connect (fake)` | connect-fail |
| `pair_fail` | `adb pair <ip> <code>` prints `Failed: could not pair` | pair-fail |

Adding a new fixture needs BOTH:
1. A match arm in `e2e/fake-bins/fake-adb/src/main.rs::devices_stdout`
   (or the argv-specific branch it should shape)
2. An entry in `SPEC_FIXTURE_MAP` mapping the spec basename to the
   fixture

WDIO's `beforeSession(config, capabilities, specs, cid)` receives the
current spec file as `specs[0]` (works because
`maxInstances: 1` → one spec per session), so per-spec fixture
injection needs no runtime import from the spec module itself.

---

## Per-session `scrcpy-server` sibling toggle

Metabook's `ScrcpyServer::locate` requires a `scrcpy-server` file
next to the resolved `scrcpy[.exe]`. Two specs disagree on whether
it should exist:

- `mirror.spec.ts` asserts `data-error-kind="binaryNotFound"` —
  sibling MUST be absent
- `stop-script.spec.ts` needs the mirror pipeline to progress past
  `locate` — sibling MUST be present

`e2e/helpers/fixtures.ts::needsScrcpyServerStub(specPath)` lists the
specs in the second camp. `wdio.conf.ts::beforeSession` touches or
unlinks the file accordingly per session. If you write a new spec
that mirrors and needs a working scrcpy-server, add its basename to
that set.

---

## Writing a new spec

1. Pick a fixture (or add one — see above).
2. Add `<name>.spec.ts` under `e2e/specs/`. Follow the
   describe/it pattern of any existing spec.
3. **PageObject-only selectors.** Specs MUST NOT call
   `$('[data-testid=…]')` directly. Add a getter to an existing
   PageObject in `e2e/pageobjects/` (`DeviceGridPage`, `HeaderPage`,
   `AddDeviceDrawerPage`, `LogPanelPage`, `ScriptPanelPage`) or
   create a new one.
4. **testid discipline.** Add a constant to `e2e/helpers/testids.ts`
   and emit the `data-testid` attribute in `src/`, in the SAME
   commit. Kebab-case value, mirror-comment in the JSX pointing back
   to `testids.ts`. Do NOT bulk-add speculative testids — see the
   "Reserved" block in `testids.ts` for the shape of intentionally-declared-but-unemitted anchors.
5. **i18n discipline.** Never assert on translated text. Pin on
   variable substrings (IP addresses, device serials) and Rust /
   fake-adb English literals (`cannot connect`, `Failed: could not
   pair`, `Successfully paired`, etc.). If a spec depends on a
   Chinese literal, it MUST originate from Rust source (like
   `runner.rs`'s `连接设备失败: …`) — never from `i18n/*`.
6. **Retry semantics.** `mochaOpts.retries: 1` is on. Retries are
   same-assertion in the same session — they mask true flake,
   not real regressions. If your spec fails on retry too, it's a
   real problem, not a bad wait.

---

## Diagnosing a CI failure

CI uploads two artifacts per e2e job:

- `e2e-tauri-driver-logs` — `logs/*.log` files:
  - `tauri-driver-<ts>.log` — the msedgedriver / tauri-driver
    conversation, plus a header block with the env values used
    for that session (`METABOOK_E2E_FIXTURE`, `scrcpy-server sibling`
    presence, etc.)
  - `<slug>__metabook-boot.log` — Rust-side boot snapshot (argv, env,
    `main_url` after config resolution)
  - `<slug>__wdio-view.log` — wdio's observed URL + first 64 KB of
    page source
- `e2e-screenshots` — `<slug>.png` for each failing spec

Grep the job log for these keywords first:

| Keyword | Likely cause |
|---|---|
| `session not created` | integrity / msedgedriver version drift → ADR-010 §Operational gotchas |
| `DevToolsActivePort` | integrity not de-elevated → gsudo missing |
| `can not listen to address: 127.0.0.1:4444` | tauri-driver child leak → taskkill /T not firing |
| `#root never rendered` | frontend didn't mount → check `metabook-boot.log` for `main_url` |
| `no such frame` / `Browsing context is gone` | msedgedriver session-churn flake → retry should absorb; if it doesn't, spec has a race |
| `[e2e] pre-nav failed` | `tauri.localhost` didn't resolve → often follows an app-launch failure |

---

## Flake sampling

`.github/workflows/flake-check.yml` is a `workflow_dispatch` matrix
job for measuring pass rate at N iterations (1/3/5/10). Trigger from
GitHub Actions UI when:

- Upgrading tauri-driver / msedgedriver / WebView2
- Adding a new spec that touches novel infrastructure (new fixture,
  new fake-bin capability, new webview interaction pattern)
- CI shows a mysterious 1-off failure and you want to confirm it's
  flake rather than a real regression

Baseline before `mochaOpts.retries: 1` (2026-09-19): 9 / 10 on
`iterations=10`. After retry (recorded 2026-09-20): expected ≥ 95 %;
next intentional sampling will replace this line.

Artifacts per iteration are named `e2e-tauri-driver-logs-iter<N>` /
`e2e-screenshots-iter<N>` so multi-iteration runs don't collide.

---

## Decision principles (from PR-A through PR-F)

1. **Stabilise before extending.** A degraded spec is worse than no
   spec — it produces false green.
2. **Per-fixture, per-spec file.** Don't share state across specs; a
   new fixture gets its own `<name>.spec.ts`.
3. **testid follows the spec.** No speculative testids; no bulk-add.
   The Reserved block in `testids.ts` is a curated forward-declaration
   list, not a bag of guesses.
4. **Windows-only is permanent.** Do not try to make tauri-driver
   work on macOS. Local dev = Vitest + `tauri dev` smoke.
5. **Flake mitigation compounds fragility.** Retry is a bandaid.
   Fix the root cause when the mitigation stops sufficing.
6. **Every user-facing PR ships an e2e spec, or explains why not.**
   The PR template has the checkbox; enforce it in review.

---

## References

- [ADR-010](adr/ADR-010-e2e-with-tauri-driver.md) — decision + gotchas
- `e2e/helpers/testids.ts` — testid catalogue
- `e2e/helpers/fixtures.ts` — spec → fixture / sibling-stub mapping
- `.github/workflows/pull_request.yml` — CI orchestration
- `.github/workflows/flake-check.yml` — sampling workflow
