# ADR-010: End-to-end testing with WebdriverIO + tauri-driver, and a PATH-shim harness for external CLI stubs

- Status: Accepted
- Date: 2026-09-17
- Deciders: @shipengqi (project owner)
- Related invariants: Invariant #3 (IPC surface freeze), Invariant #4 (Vite build quirks)
- Related ADRs: ADR-008 (adb bridge trait)

## Context

Metabook shipped its three functional pillars (mirror/input, device
management, Rhai script engine) without an end-to-end regression net.
The existing testing stack is:

- **Frontend**: Vitest + jsdom + Testing Library, 8 component-level
  specs (~53 tests). No boot/smoke coverage; every spec stubs the
  `TauriClient` at the seam, so nothing exercises the real
  `invoke` → Rust command → serde → frontend deserialization path.
- **Rust**: `src-tauri/tests/{command_surface,error_wire,adb_bridge_wired_into_domain}.rs`
  — pre-existing but NOT wired into CI.

Two things made this painful:

1. Refactors that changed how Rust commands are wired had no
   automated safety net beyond `command_surface.rs`'s name/signature
   check.
2. Every new feature grew a component test at the wrong altitude
   (jsdom render + FakeTauriClient), leaving whole flows unverified
   until manual `tauri dev` smoke testing.

## Decision

Adopt **WebdriverIO + `tauri-driver`** — the officially documented
Tauri v2 e2e path — with a **PATH-shim harness** (`e2e/fake-bins/`)
that stands in for `adb` and `scrcpy` when the app runs under
`METABOOK_E2E=1` + `METABOOK_E2E_BIN_DIR=<dir>`.

The e2e suite lives at repo-root `e2e/` as an independent npm
package (its dev-dependencies stay out of the root `node_modules`).

### PATH-shim harness — why not mock at another layer

The two rejected alternatives:

- **`MockAdb` via `AdbState = Arc<dyn AdbBridge>` swap (ADR-008).**
  Only a subset of Metabook's Rust commands go through the trait
  (Rhai bindings, `evict_and_shutdown`, `fanout` batch ops). Direct
  spawn call sites — `check_scrcpy`, `get_devices`, `get_mdns_devices`,
  `start_mirror_stream`, `stop_mirror_stream`, most of
  `commands/setup.rs` — construct a `SystemAdb` inline off
  `get_binary_path("adb", ...)` or spawn `create_command(&scrcpy_path)`
  directly. Swapping only the trait-side leaves the majority of
  the boot spec's targets untouched.
- **`if e2e_mode() { return fixture; }` short-circuits inside each
  command.** ~8 production-code intrusion points, and each one skips
  the real stdout-parsing / argv-passing logic — the reason for
  choosing "real IPC" e2e in the first place.

The chosen approach — one 5-line branch in `get_binary_path` that
returns a caller-controlled binary path when both env vars are set
— is the minimum surface area that still exercises argv passing,
subprocess spawn, and stdout parsing end-to-end. It's the Rust CLI
testing idiom (`assert_cmd` + PATH-shim; see e.g.
<https://mattgathu.dev/2017/10/01/testing-rust-cli-apps.html>)
adapted for a Tauri app's internal path resolver.

### Frontend e2e branches — the `src/services/e2e.ts` seam

The frontend has ONE seam where e2e-injected state alters behaviour:
`src/services/e2e.ts`. Two branches route through it today:

- **`e2eScriptsDir()`** — `MultiDeviceProvider`'s `scriptsDir`
  `useState` initialiser falls back to
  `localStorage['__metabook_e2e_scripts_dir__']` before its regular
  `scriptsDir` localStorage key. The multi-script spec
  (`e2e/specs/multi-script.spec.ts`) uses this to point ScriptPanel
  at `e2e/fixtures/scripts/` without triggering the native
  folder-picker dialog.
- **`isE2E()`** — `MultiDeviceProvider` OR-derives
  `apiKeyValid = apiKeyValid || isE2E()` so the Run-script gate
  clears without requiring a configured validation service or making
  a live HTTP request. `useApiKeyValidation` itself is untouched.
  *(Historical note: this originally read "without requiring
  `VITE_API_KEY` / `VITE_VALIDATE_URL` secrets". Those variables are
  obsolete; the only configuration variable is now
  `METABOOK_VALIDATE_URL`. The E2E gate bypass was later removed in
  favour of the real IPC/credential-store flow — see `docs/e2e.md`.)*

The seam is deliberately narrow: NEW e2e-only frontend branches MUST
go through helpers in `src/services/e2e.ts`, not inline
`localStorage.getItem(...)` checks scattered at call sites. When a
helper needs a semantic change (e.g. the future move of API-key
config from build-time env to user-configured runtime storage) the
audit is one file.

**Why localStorage and not `window.*`.** An earlier iteration set
`window.__METABOOK_E2E__` from wdio's `before` hook via
`browser.execute(...)`. That relied on the injection running BEFORE
React's first commit, but msedgedriver's WebView2 attach path
sometimes resolves `browser.url(...)` after React has already
mounted — so `MultiDeviceProvider`'s `useState` initialiser read
pre-injection `undefined` and the spec saw an empty script list.
localStorage survives a subsequent `location.reload()`; the wdio
`before` hook now waits for the first mount, seeds localStorage,
reloads, and waits for the second mount to observe the seeded
values.

### Scope of the two fake binaries

- **`fake-adb`** — matches on argv patterns Metabook actually issues
  (`devices`, `mdns services`, `-s <serial> shell <cmd>`, `connect`,
  `pair`, `disconnect`, `push`, `install`, `forward`, `exec-out
  screencap -p`, `kill-server`, `start-server`). Fixture selection
  via `METABOOK_E2E_FIXTURE=<name>` (currently `default`,
  `connect_fail`, `pair_fail`, `empty`, `one_offline`).
- **`fake-scrcpy`** — MVP. `--version` returns success + a plausible
  version line; every other invocation sleeps for an hour so it
  behaves as a long-lived child (matching how `start_mirror_stream`
  spawns scrcpy-server). **Control-socket protocol implementation is
  not planned**. scrcpy upstream evolves its wire format across
  releases (`send_dummy_byte` / `send_device_meta` toggles, new
  ControlMsg variants); a fake that replicates the protocol would
  either lag upstream or drift silently — "e2e green" would not imply
  "will work against real scrcpy". Instead, the control-socket
  contract is locked in Rust:
    - Byte-for-byte encoding of `ScrcpyControlMsg::InjectTouchEvent`
      lives in `src-tauri/tests/scrcpy_control_wire.rs` — asserts the
      exact 32-byte big-endian frame layout scrcpy expects. Any
      upstream wire change breaks this test with a precise offset
      diff instead of a webdriver timeout.
    - `send_touch` command semantics (DOWN → 50 ms → UP with correct
      pointer_id, button flags, coordinate propagation) live in
      `commands/input.rs`'s inline `#[cfg(test)] mod tests` around
      an extracted `send_touch_impl(&DeviceRegistry, ...)` seam.
  Real end-to-end verification is manual — `npm run tauri dev` +
  physical device — the same way scrcpy protocol changes get spotted
  in normal use.

### What the e2e harness does NOT cover

- **`spawn_adb_device_tracker`.** It speaks the adb server protocol
  over TCP 127.0.0.1:5037 rather than spawning the `adb` binary, so
  it silently fails to connect in e2e mode and retries every 2 s.
  Device-list-changed events don't fire; specs rely on the explicit
  `refreshDevices()` call in `AppInner`'s mount effect. If a future
  spec needs push notifications, extend `fake-adb` with a `daemon`
  subcommand that listens on 5037.
- **Mirror / input round trips through the scrcpy control socket.**
  Not covered here by design — see §"Scope of the two fake binaries"
  above. Covered by `src-tauri/tests/scrcpy_control_wire.rs` +
  `commands/input.rs::tests::send_touch_impl_*` at the Rust integration
  layer, where the assertion is on real code paths rather than on a
  fake we'd have to keep in sync with upstream scrcpy.
- **File dialogs.** `@tauri-apps/plugin-dialog::open` is imported
  directly by `useScrcpyPathSelector` and `ScriptPanel`. Specs
  avoid triggering these; a future PR should mock the dialog plugin
  at the frontend seam.

### macOS

`tauri-driver` does not support macOS (Apple ships no
`WKWebViewDriver`; tracker <https://github.com/tauri-apps/tauri/issues/7068>
is still open in Sept 2026). Local development on macOS runs
Vitest + `tauri dev` smoke tests; e2e runs on the `windows-latest`
CI job only.

An earlier iteration considered `@wdio/tauri-service`'s "embedded"
provider (in-process WebDriver, cross-platform) but ruled it out for
first delivery — it requires a Rust-side plugin
(`tauri-plugin-wdio-webdriver`) shipped in the app binary. Revisit
if macOS coverage becomes critical.

### Windows: integrity de-elevation required in CI

`windows-latest` GitHub Actions runners execute all workflow steps
at **HIGH integrity** by default. `msedgedriver` communicates the
`--remote-debugging-port` to WebView2 via the
`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` environment variable, but
**WebView2 ignores that variable in an elevated process**. Result:
the DevTools port never binds, the `DevToolsActivePort` file is
never written, and every session-creation POST times out with
`session not created: DevToolsActivePort file doesn't exist`. This
is why our local Windows dev runs succeed (Medium integrity by
default) but CI runs fail, and why the official
[`tauri-apps/webdriver-example`](https://github.com/tauri-apps/webdriver-example)
CI has been red on `windows-latest` for months.

The fix — lifted from the Tauri monorepo's own [`test-api-e2e.yml`](https://github.com/tauri-apps/tauri/blob/dev/.github/workflows/test-api-e2e.yml):

```pwsh
winget install gerardog.gsudo ...
icacls "$env:GITHUB_WORKSPACE" /grant "Everyone:(OI)(CI)F"
sudo --integrity Medium <cmd>
```

Note the counter-intuitive verb: `sudo --integrity Medium`
**de-elevates**, it does not elevate — the runner already IS
elevated. `icacls` widens workspace ACLs so the de-elevated process
can still read/write it.

Upstream tracking:
- <https://github.com/tauri-apps/wry/issues/1782>
- <https://github.com/MicrosoftEdge/WebView2Feedback/issues/5645>

### Windows: config overlay to drop the splashscreen for the e2e build

Even after de-elevation, the WebView2 host under `msedgedriver` attach
mode would keep the main context stuck on `about:blank` — the app's
splashscreen was the first Wry web context created, `tauri-runtime-wry`
enables `set_allows_automation` on the FIRST context only
(`crates/tauri-runtime-wry/src/lib.rs`), and `msedgedriver` therefore
attached to the splashscreen rather than the main window. Closing the
splashscreen at Rust `setup()` time did not fix it — the automation
grant is already spent by then.

We ship `src-tauri/tauri.e2e.conf.json` as a build-time overlay that
overrides `app.windows` to a single `main` (visible=true, no
splashscreen). CI builds Metabook with `tauri build --config
src-tauri/tauri.e2e.conf.json` so the shipped e2e binary matches the
config the driver expects. This mirrors the pattern used by
[`tauri-apps/tauri`'s api-e2e workflow](https://github.com/tauri-apps/tauri/blob/dev/packages/api-e2e/tauri.e2e.conf.json).

### Operational gotchas (learned the hard way)

Each of these cost 2–4 hours of debug time on the initial e2e landing.
Kept here so the next person hitting the symptom can jump to the fix.

- **msedgedriver version drift.** Symptom: `session not created:
  This version of Microsoft Edge WebDriver only supports Edge version
  XXX`. Root cause: WebView2 auto-updates monthly; msedgedriver must
  match the installed WebView2 major.minor. Fix: `.github/workflows/
  pull_request.yml` reads
  `HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-...}`
  for the exact version and downloads from
  `https://msedgedriver.microsoft.com/<version>/edgedriver_win64.zip`.
  The old `msedgedriver.azureedge.net` CDN is deprecated — don't
  restore it.

- **tauri-driver child-process cleanup.** Symptom: second spec fails
  with `can not listen to address: 127.0.0.1:4444`. Root cause: on
  Windows, `child.kill('SIGTERM')` maps to `TerminateProcess` on the
  tauri-driver PID only; msedgedriver + Edge remain and hold the
  port. Fix: `taskkill /PID <pid> /T /F` in
  `wdio.conf.ts::afterSession`. `/T` recurses the process tree, `/F`
  forces termination.

- **msedgedriver session URL stuck on `about:blank`.** Symptom:
  `browser.getUrl()` returns `about:blank` even after the app has
  navigated. Root cause: msedgedriver in attach mode always hands out
  `about:blank` for the session's initial top-level browsing context,
  regardless of what the app is showing in a different context. Fix:
  `wdio.conf.ts::before` explicitly `browser.url('http://tauri.localhost/')`
  to reattach. If the app ever grows a second webview (e.g. a
  `DeviceControlWindow` route), this hook has to become window-aware.

- **fake-adb doesn't speak the 5037 daemon protocol.** Symptom:
  `[SYSTEM] spawn_adb_device_tracker` retry log every 2 s. Impact:
  `device-list-changed` push events never fire in e2e — but
  `refreshDevices()` still polls fake-adb via CLI, so specs asserting
  on the grid still pass. If a future spec needs the push channel,
  add a `daemon` subcommand to fake-adb that binds
  `127.0.0.1:5037` and speaks the transport wire format. Deferred
  until then.

- **`npm ci` in `e2e/` must pass `--ignore-scripts`.** Otherwise
  `edgedriver` / `geckodriver` postinstalls download real browser
  drivers we don't use. Applied in
  `.github/workflows/pull_request.yml`.

- **`expect-webdriverio` peer version pinning.** `@wdio/globals@9`
  requires `expect-webdriverio ^6.0.9`, not `^5.0.7` (which older
  scaffolds ship). Aligned in `e2e/package.json`; re-check on wdio
  major bumps.

- **macOS is unsupported end-to-end.** Apple has no `WKWebViewDriver`
  equivalent; `tauri-apps/tauri#7068` is the tracking issue. Local
  dev on macOS uses Vitest + manual `npm run tauri dev` smoke tests.
  Windows CI is the truth. Don't try to make tauri-driver work on
  macOS — every previous attempt has burned a full day for zero
  progress.

## Consequences

### Positive

- **One production-code edit** — `src-tauri/src/commands/mod.rs::get_binary_path`
  gains a 5-line e2e branch guarded by two env vars. Release binaries
  never take this branch.
- IPC surface (`docs/ipc-surface.md`) unchanged. `command_surface.rs`
  and `error_wire.rs` continue to protect it, and are now run in CI
  as a side effect of adding `cargo test` to the `lint-and-test` job.
- The specs exercise **real** `invoke` → Rust `#[tauri::command]` →
  serde-JSON → frontend `RealTauriClient` deserialization + `AppError`
  vocabulary — the exact chain vitest cannot reach.
- Zero new dependencies on the Rust side. `fake-adb` / `fake-scrcpy`
  are independent crates under `e2e/fake-bins/` with no third-party
  deps.

### Negative

- **No macOS coverage.** Users developing on macOS push to a branch
  and rely on CI. Acceptable trade-off; documented.
- **CI wall time** grows by ~10 min (Windows tauri build ~5–8 min +
  wdio run ~1–2 min). `swatinem/rust-cache` and the `tauri-driver`
  cache reduce warm-run cost substantially.
- **Fake-scrcpy has no control-socket implementation by design.** An
  earlier iteration (PR-F on the deleted `feat/e2e-phase2` branch)
  tried to grow one — a detached `__socket-daemon` in fake-adb that
  bound the forward port and parsed InjectTouchEvent frames into a
  jsonl for the spec to read. It stalled on Windows-specific
  detached-process timing (parent `.output().await` racing the child
  `TcpListener::bind`) and, more fundamentally, would have coupled
  the e2e green light to a fake that could drift from upstream
  scrcpy. `mirror.spec.ts` continues to guard the BinaryNotFound
  failure surface; the happy path is verified via Rust integration
  tests (see §"Scope of the two fake binaries") and manual smoke.

## Conventions established

- `data-testid` values live in **`e2e/helpers/testids.ts`** and are
  applied only to nodes a spec locates. Production CSS must not
  select on `data-testid`.
- Per-instance identifiers use `data-testid="<name>-<param>"` (e.g.
  `device-card-emulator-5554`); "all instances of a widget" use a
  side-channel attribute `data-testclass="<name>"`. See
  `DeviceCard.tsx`.
- New feature PRs SHOULD include at least one e2e spec touching the
  new flow, or explain in the PR description why it's covered
  elsewhere. Existing features gain coverage incrementally.

## References

- Official docs: <https://v2.tauri.app/develop/tests/webdriver/>
- Official CI recipe: <https://v2.tauri.app/develop/tests/webdriver/ci/>
- Rust CLI testing idioms: <https://rust-cli.github.io/book/tutorial/testing.html>
- macOS gap tracker: <https://github.com/tauri-apps/tauri/issues/7068>
