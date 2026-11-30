/**
 * WebdriverIO configuration for Metabook e2e tests.
 *
 * Runs the built Tauri app (`src-tauri/target/release/metabook[.exe]`)
 * under `tauri-driver`, which proxies W3C WebDriver to the native
 * webview driver (WebView2's msedgedriver on Windows,
 * WebKitWebDriver on Linux; macOS is NOT supported — see
 * docs/adr/ADR-010-e2e-with-tauri-driver.md).
 *
 * # Wiring
 *
 * We spawn `tauri-driver` ourselves in `beforeSession` and kill it in
 * `afterSession`. This is the pattern the official Tauri docs
 * demonstrate (v2.tauri.app/develop/tests/webdriver/example/webdriverio)
 * — it avoids the `@wdio/tauri-service` third-party service and
 * gives us full control over the child process lifecycle.
 *
 * # E2E fake binaries
 *
 * The Tauri app is launched with `METABOOK_E2E=1` +
 * `METABOOK_E2E_BIN_DIR=<abs path to e2e/fake-bins/target/release>`,
 * which routes every `adb` / `scrcpy` invocation to the fake
 * binaries (see `../src-tauri/src/commands/mod.rs::get_binary_path`).
 */
import { randomUUID } from 'node:crypto';
import { apiKeyServer } from './helpers/apiKeyServer';
import ApiKeySettingsPage from './pageobjects/ApiKeySettingsPage';
import { cleanDebugCredential } from './helpers/credentials';
import * as path from 'node:path';
import * as os from 'node:os';
import * as fs from 'node:fs';
import { spawn, type ChildProcess } from 'node:child_process';
import { fixtureFor, needsScrcpyServerStub } from './helpers/fixtures';
import {
    waitForRoot,
    seedE2ELocalStorage,
    readMetabookBootLog,
    slugify,
} from './helpers/browser';

const REPO_ROOT = path.resolve(__dirname, '..');
const FAKE_BIN_DIR = path.join(REPO_ROOT, 'e2e/fake-bins/target/release');
const FIXTURES_SCRIPTS_DIR = path.join(REPO_ROOT, 'e2e/fixtures/scripts');
const APP_BINARY = (() => {
    const isWin = os.platform() === 'win32';
    const name = isWin ? 'metabook.exe' : 'metabook';
    // CI builds with `--debug` (see ADR-010: release profile's
    // `panic="abort"` + `lto` leaves WebView2 stuck on about:blank
    // under msedgedriver attach mode). Prefer debug if present,
    // fall back to release for the local `--no-bundle` shortcut.
    const debugPath = path.join(REPO_ROOT, 'src-tauri/target/debug', name);
    return debugPath; // API key isolation is debug-only; never fall back to release.
})();
const TAURI_DRIVER_PATH = process.env.TAURI_DRIVER_PATH || 'tauri-driver';
// windows-latest already ships msedgedriver on the machine PATH (under
// C:\SeleniumWebDrivers\EdgeDriver). tauri-driver resolves the native
// driver with `which`, so appending our version-matched driver to PATH
// is not enough — the runner's copy can win and fail every session with
// "WebDriver only supports Edge <other version>". CI sets this to the
// exact path downloaded for the WebView2 runtime; tauri-driver's
// --native-driver bypasses PATH lookup entirely.
const NATIVE_DRIVER_PATH = process.env.METABOOK_E2E_NATIVE_DRIVER || '';
const TAURI_DRIVER_ARGS = NATIVE_DRIVER_PATH
    ? ['--native-driver', os.platform() === 'win32' ? `"${NATIVE_DRIVER_PATH}"` : NATIVE_DRIVER_PATH]
    : [];

if (!fs.existsSync(APP_BINARY)) {
    // Better to fail fast than to hand `tauri-driver` a bad path and
    // watch it print an opaque "session not created" error.
    throw new Error(
        `Metabook debug E2E binary not found at ${APP_BINARY}. ` +
        `Run \`npm run tauri build -- --no-bundle\` (or \`npm run e2e:build\` from the repo root) first.`
    );
}
if (!fs.existsSync(FAKE_BIN_DIR)) {
    throw new Error(
        `fake-bins target dir not found at ${FAKE_BIN_DIR}. ` +
        `Run \`npm --prefix e2e run fake-bins\` from the repo root first.`
    );
}

let tauriDriver: ChildProcess | null = null;
let credentialNamespace = '';
let uiCleaned = false;

/**
 * mocha (via `mochaOpts.retries`) re-runs a failed `it` in the SAME
 * session. The spec reporter prints only the LAST attempt's error, and
 * `afterTest` used to overwrite screenshot / page-source files under a
 * slug derived from the test title — so the first, usually most
 * informative failure was invisible in CI. Keyed by that slug, this
 * counter lets `afterTest` number every failed attempt and keep all of
 * them.
 */
const failedAttempts = new Map<string, number>();

export const config: WebdriverIO.Config = {
    runner: 'local',
    tsConfigPath: './tsconfig.json',

    specs: ['./specs/**/*.spec.ts'],
    maxInstances: 1, // Tauri opens one webview per session; serialize.

    hostname: '127.0.0.1',
    port: 4444,

    capabilities: [
        {
            // `tauri-driver` recognises this browserName and forwards
            // W3C commands to the native driver (msedgedriver on
            // Windows).
            browserName: 'wry',
            'tauri:options': {
                application: APP_BINARY,
                env: {
                    METABOOK_E2E: '1',
                    METABOOK_E2E_BIN_DIR: FAKE_BIN_DIR,
                    // Force UTC + English so no locale-dependent
                    // strings creep into assertions.
                    LANG: 'C.UTF-8',
                    TZ: 'UTC',
                },
            },
        } as unknown as WebdriverIO.Capabilities,
    ],

    // Never record password WebDriver command arguments.
    logLevel: 'silent',
    bail: 0,
    baseUrl: '',
    // Bumped from 15s → 30s to give the Windows CI runner headroom on
    // the msedgedriver + WebView2 attach path. Manual sampling on
    // feat/e2e showed 5/5 green at 15s, but Windows GHA runners
    // occasionally spike >15s on cold boot. Cost of a false-positive
    // failure is bounded to 15s extra wait, which is acceptable.
    waitforTimeout: 30_000,
    connectionRetryTimeout: 120_000,
    connectionRetryCount: 3,

    framework: 'mocha',
    reporters: ['spec'],

    mochaOpts: {
        ui: 'bdd',
        timeout: 90_000,
        // Per-spec retry for msedgedriver / WebView2 session-churn flake.
        //
        // Observed symptom (see `docs/e2e.md::Flake sampling` for how
        // to sample this): 1 spec in ~10 wedges on
        // `BIDI RESULT ... "no such frame"` partway through
        // waitForRoot / findElement, then times out at
        // the 90s mocha budget. The failure signature is always the
        // same "Browsing context is gone" error from the previous
        // session's teardown racing the new session's BIDI subscribe.
        //
        // With `retries: 1`, mocha re-invokes the failed `it(...)`
        // body inside the SAME wdio session. That doesn't re-spawn
        // tauri-driver, so if the flake is truly session-scoped
        // (driver's already in a bad state) the retry can still
        // fail — but empirically the "no such frame" error clears
        // once the previous browsing context's BIDI subscription is
        // GC'd (~sub-second), so a single re-run inside the same
        // session picks up a healthy context most of the time.
        //
        // Caveat: the spec reporter itself prints only the FINAL
        // attempt's error, and a retry often fails at a different
        // line because the first attempt left dirty app state. That
        // is what made the stop-script CI failure look like a
        // `script-run-btn` problem. `afterTest` now numbers every
        // failed attempt and logs its full stack (plus per-attempt
        // screenshot / page-source artifacts), so the first error —
        // the one with the real root cause — is always preserved.
        retries: 1,
    },

    // ── tauri-driver lifecycle ────────────────────────────────────
    // Spawn on `beforeSession`, kill on `afterSession`. Split from
    // `onPrepare` so multi-spec runs get a fresh driver per session
    // (the driver is stateful — leaking it across sessions leaves
    // stale WebDriver processes behind).
    //
    // # Env-var propagation
    //
    // `tauri:options.env` in the capabilities block is NOT reliably
    // forwarded to the launched app on Windows — tauri-driver hands
    // the app path to msedgedriver, which CreateProcess's the app
    // and by default inherits msedgedriver's own env (not the wdio
    // caps). We work around this by setting the two shim vars on the
    // *tauri-driver child's* env, so the inheritance chain
    // (tauri-driver → msedgedriver → metabook.exe) sees them.
    //
    // # Per-spec fixture (PR-G1)
    //
    // The `specs` array is populated by WDIO per session — with
    // `maxInstances: 1`, one spec file per session, so `specs[0]` is
    // the current spec file's absolute path. `fixtureFor()` maps the
    // basename to a fake-adb fixture name and we inject it as
    // `METABOOK_E2E_FIXTURE`. fake-adb re-reads this env on every
    // invocation (each `adb …` is a new tokio Command), so any spec
    // that adds an entry to `SPEC_FIXTURE_MAP` gets its fixture
    // without further plumbing.
    async beforeSession(_config, _capabilities, specs: string[]) {
        credentialNamespace = 'wdio-' + randomUUID();
        uiCleaned = false;
        failedAttempts.clear();
        await apiKeyServer.start();
        const apiKeyEnv = {
            METABOOK_E2E_VALIDATE_URL: apiKeyServer.url,
            METABOOK_E2E_CREDENTIAL_NAMESPACE: credentialNamespace,
        };
        const options = (_capabilities as Record<string, any>)['tauri:options'];
        if (options) options.env = { ...options.env, ...apiKeyEnv };
        const specPath = specs?.[0] ?? '';
        const fixture = fixtureFor(specPath);
        const childEnv = {
            ...process.env,
            ...apiKeyEnv,
            METABOOK_E2E: '1',
            METABOOK_E2E_BIN_DIR: FAKE_BIN_DIR,
            METABOOK_E2E_FIXTURE: fixture,
            LANG: 'C.UTF-8',
            TZ: 'UTC',
        };

        // Per-spec `scrcpy-server` sibling toggle.
        //
        // Metabook's `ScrcpyServer::locate` looks for a file named
        // `scrcpy-server` next to the resolved `scrcpy[.exe]`
        // (`domain/scrcpy_server.rs::jar_next_to`). Two specs in this
        // suite disagree on whether that file should exist:
        //   - `mirror.spec.ts` asserts `data-error-kind="binaryNotFound"`
        //     → sibling MUST be absent.
        //   - `stop-script.spec.ts` needs the mirror pipeline to
        //     progress past locate so a Rhai `sleep(...)` can run
        //     → sibling MUST exist.
        //
        // Managing the file per-session (rather than shipping it as a
        // build.rs artifact) keeps every spec's expectations authoritative
        // without cross-spec coupling. The file is empty on disk;
        // Metabook only stats it (see `locate_server_jar` — the file's
        // contents are never read on the host side).
        const siblingPath = path.join(FAKE_BIN_DIR, 'scrcpy-server');
        if (needsScrcpyServerStub(specPath)) {
            fs.writeFileSync(siblingPath, '');
        } else {
            try {
                fs.unlinkSync(siblingPath);
            } catch (e: unknown) {
                // ENOENT is fine — the file wasn't there. Anything
                // else is a real problem (permission, path invalid),
                // surface it so we don't silently ship a broken
                // negative-path test.
                const code = (e as NodeJS.ErrnoException).code;
                if (code !== 'ENOENT') throw e;
            }
        }

        // Tee tauri-driver stdout/stderr to both the console and a
        // per-spec log file. Local Windows runs succeed but the
        // GHA windows-latest job fails with
        // "DevToolsActivePort file doesn't exist" at session creation
        // — capturing tauri-driver's log makes the root cause visible
        // via the CI artifact upload.
        const logDir = path.join(__dirname, 'logs');
        fs.mkdirSync(logDir, { recursive: true });
        const logPath = path.join(logDir, `tauri-driver-${Date.now()}.log`);
        const logStream = fs.createWriteStream(logPath, { flags: 'a' });
        logStream.write(
            `[e2e] tauri-driver spawn @ ${new Date().toISOString()}\n` +
            `[e2e]   TAURI_DRIVER_PATH=${TAURI_DRIVER_PATH}\n` +
            `[e2e]   NATIVE_DRIVER_PATH=${NATIVE_DRIVER_PATH || '(PATH lookup)'}\n` +
            `[e2e]   APP_BINARY=${APP_BINARY}\n` +
            `[e2e]   FAKE_BIN_DIR=${FAKE_BIN_DIR}\n` +
            `[e2e]   METABOOK_E2E_FIXTURE=${fixture}\n` +
            `[e2e]   scrcpy-server sibling=${fs.existsSync(siblingPath) ? 'present' : 'absent'}\n\n`
        );

        tauriDriver = spawn(TAURI_DRIVER_PATH, TAURI_DRIVER_ARGS, {
            stdio: ['ignore', 'pipe', 'pipe'],
            env: childEnv,
            // `shell: true` on Windows lets PATH lookups resolve
            // `tauri-driver.exe` without us having to `.exe`-suffix
            // ourselves. Ignored on POSIX.
            shell: os.platform() === 'win32',
        });
        // Tee *diagnostic* lines only. The driver / app stderr carries
        // the Rust-side `[scrcpy-server]`, `[fake-adb]`, `[group]` and
        // fake-scrcpy bind messages that tell us exactly where the
        // headless mirror preflight stalls — the one signal missing
        // from the stop-script CI artifacts. Everything else is
        // dropped so WebDriver protocol payloads (including setValue
        // with credentials) are never written to disk.
        const diagnosticLine =
            /\[(fake-adb|fake-scrcpy|scrcpy-server|group|sleep|e2e)\]|ScrcpyStartTimeout|spawn failed|--listen bind|--listen bound|push ok/i;
        const teeDiagnostics = (chunk: Buffer) => {
            for (const line of chunk.toString('utf8').split(/\r?\n/)) {
                if (diagnosticLine.test(line)) logStream.write(line + '\n');
            }
        };
        tauriDriver.stdout?.on('data', teeDiagnostics);
        tauriDriver.stderr?.on('data', teeDiagnostics);
        tauriDriver.on('error', (err) => {
            console.error('[e2e] tauri-driver spawn error:', err);
            logStream.write(`[e2e] spawn error: ${err.stack || String(err)}\n`);
        });
        tauriDriver.on('exit', (code, signal) => {
            const msg = `[e2e] tauri-driver exit (code=${code}, signal=${signal})\n`;
            logStream.write(msg);
            if (code !== 0 && signal !== 'SIGTERM' && signal !== 'SIGKILL') {
                console.error(msg.trim());
            }
        });
    },

    async afterSession() {
        let cleanupError: unknown;
        try { if (!uiCleaned && credentialNamespace) cleanDebugCredential(credentialNamespace); }
        catch (error) { cleanupError = error; }
        finally { try { await apiKeyServer.stop(); } catch (error) { cleanupError ??= error; } }
        if (!tauriDriver || tauriDriver.killed) {
            tauriDriver = null;
            if (cleanupError) throw cleanupError;
            return;
        }
        const pid = tauriDriver.pid;
        // On Windows `child.kill('SIGTERM')` maps to TerminateProcess
        // on the tauri-driver PID only. Its spawned msedgedriver +
        // Edge/WebView2 stay alive, wedging port 4444 for the next
        // spec ("can not listen to address: 127.0.0.1:4444" in the CI
        // log). taskkill /T /F walks and terminates the full child
        // tree.
        if (os.platform() === 'win32' && pid) {
            const cp = require('node:child_process') as typeof import('node:child_process');
            const res = cp.spawnSync('taskkill', ['/PID', String(pid), '/T', '/F'], {
                stdio: 'inherit',
            });
            if (res.status !== 0) {
                console.error(
                    `[e2e] taskkill exited ${res.status}; tauri-driver PID ${pid} may leak`
                );
            }
        } else {
            tauriDriver.kill('SIGTERM');
        }
        tauriDriver = null;
        if (cleanupError) throw cleanupError;
    },

    // Session-open workaround for windows-latest.
    //
    // Symptom: after `POST /session` returns, wdio's browser is bound
    // to a WebView2 that never navigated off `about:blank`, even
    // though Metabook has been running for tens of seconds with a
    // valid frontendDist embedded. `browser.getUrl()` at 30s+ still
    // returns `about:blank`, `document.body` is empty.
    //
    // Explanation (empirical): msedgedriver, in its WebView2 attach
    // mode, sets initial URL to `about:blank` for the session it
    // hands out — even when the app already has its real URL in
    // another top-level browsing context. Tauri's official api-e2e
    // does not hit this because their example app has no separate
    // startup navigation to compete against; ours does. Forcing an
    // explicit `browser.url(...)` here reattaches the driver to the
    // Metabook page.
    //
    // If Metabook grows more than one webview (e.g. the
    // DeviceControlWindow route), this will need to become
    // window-aware.
    before: async (_capabilities, _specs, b) => {
        try {
            const currentUrl = await b.getUrl();
            if (!currentUrl || currentUrl === 'about:blank' || currentUrl.startsWith('data:')) {
                // `tauri.localhost` is the custom scheme the WebView2
                // custom protocol handler registers for the embedded
                // frontendDist. The trailing slash matters — without it,
                // wry's protocol resolver returns 404 on some builds.
                console.log('[e2e] driver bound to about:blank; navigating to http://tauri.localhost/');
                await b.url('http://tauri.localhost/');
            }
        } catch (e) {
            console.error('[e2e] pre-nav failed:', e);
        }

        // Wait for React to mount the FIRST time. See
        // `helpers/browser.ts::waitForRoot` for why we poll #root
        // rather than trusting `browser.url(...)`'s resolution.
        await waitForRoot(b);

        // Inject e2e seam values (localStorage — survives reload).
        // Forward slashes are cross-platform; Rust `Path::new` accepts
        // either separator. Seam contract lives in
        // `src/services/e2e.ts` — see ADR-010 §"Frontend e2e branches".
        const scriptsDirForwardSlash = FIXTURES_SCRIPTS_DIR.replace(/\\/g, '/');
        await seedE2ELocalStorage(b, scriptsDirForwardSlash);

        // Wait for React to mount the SECOND time. This mount observes
        // the seeded localStorage values.
        await waitForRoot(b);
        // Gated specs configure a fixture through real UI + IPC.
        if (!_specs.some(spec => path.basename(spec) === 'api-key.spec.ts')) {
            await ApiKeySettingsPage.configureFixture();
        }
    },

    after: async () => {
        try {
            await ApiKeySettingsPage.deleteIfConfigured();
            uiCleaned = true;
        } catch { /* afterSession cleans only this debug namespace if UI cleanup fails. */ }
    },

    afterTest: async function (test, _ctx, { passed, error }) {
        if (passed) return;
        const screenshotDir = path.join(__dirname, 'screenshots');
        const logsDir = path.join(__dirname, 'logs');
        fs.mkdirSync(screenshotDir, { recursive: true });
        fs.mkdirSync(logsDir, { recursive: true });
        const name = slugify(test.parent, test.title);
        const attempt = (failedAttempts.get(name) ?? 0) + 1;
        failedAttempts.set(name, attempt);
        const tag = `${name}__attempt${attempt}`;

        // The spec reporter shows only the FINAL attempt's error. Emit
        // every attempt to the CI log and append to a per-test file, so
        // the first failure (the one with the real root cause) is never
        // hidden by `mochaOpts.retries`. A retried attempt usually dies
        // on dirty leftover state at a completely different line.
        const detail = error?.stack || (error ? String(error) : '(no error payload)');
        console.error(`\n[e2e] FAILED attempt ${attempt}: ${name}\n${detail}\n`);
        fs.appendFileSync(
            path.join(logsDir, `${name}__attempts.log`),
            `=== attempt ${attempt} @ ${new Date().toISOString()} ===\n${detail}\n\n`
        );

        try {
            // Clear password DOM properties before collecting failed-test artifacts.
            await browser.execute(() => { document.querySelectorAll<HTMLInputElement>('input[type="password"]').forEach(input => { input.value = ''; input.removeAttribute('value'); }); });
            await browser.saveScreenshot(path.join(screenshotDir, `${tag}.png`));
            // Keep the historical un-suffixed path pointing at the last
            // attempt for anyone grepping ${name}.png.
            fs.copyFileSync(
                path.join(screenshotDir, `${tag}.png`),
                path.join(screenshotDir, `${name}.png`)
            );
        } catch (e) {
            console.error('[e2e] saveScreenshot failed:', e);
        }

        // Diagnostic dump: copy Metabook's boot snapshot (Rust setup
        // block writes it under %TEMP% when METABOOK_E2E=1) plus
        // record what wdio sees (URL + first 64KB page source). Both
        // are the go-to artifacts when a CI run fails with "url
        // stays about:blank". Artifacts are attempt-scoped so a retry
        // cannot overwrite the first attempt's DOM state.
        readMetabookBootLog(logsDir, tag);

        try {
            const url = await browser.getUrl();
            const source = await browser.execute(() => {
                const clone = document.documentElement.cloneNode(true) as HTMLElement;
                clone.querySelectorAll('input[type="password"]').forEach(input => input.remove());
                return clone.outerHTML;
            });
            // 64 KiB is enough to include the BottomPanel + ScriptPanel
            // subtree so failure snapshots contain the script-log
            // area. Local dev artifact only; CI upload is bounded
            // elsewhere.
            const dump = `url=${url}\n\n=== pageSource (first 64KB) ===\n${source.slice(0, 65536)}\n`;
            fs.writeFileSync(path.join(logsDir, `${tag}__wdio-view.log`), dump);
            fs.writeFileSync(path.join(logsDir, `${name}__wdio-view.log`), dump);
        } catch (e) {
            console.error('[e2e] wdio-view dump failed:', e);
        }
    },
};
