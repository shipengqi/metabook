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
import * as path from 'node:path';
import * as os from 'node:os';
import * as fs from 'node:fs';
import { spawn, type ChildProcess } from 'node:child_process';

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
    const releasePath = path.join(REPO_ROOT, 'src-tauri/target/release', name);
    return fs.existsSync(debugPath) ? debugPath : releasePath;
})();
const TAURI_DRIVER_PATH = process.env.TAURI_DRIVER_PATH || 'tauri-driver';

if (!fs.existsSync(APP_BINARY)) {
    // Better to fail fast than to hand `tauri-driver` a bad path and
    // watch it print an opaque "session not created" error.
    throw new Error(
        `Metabook release binary not found at ${APP_BINARY}. ` +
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

    logLevel: 'info',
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
    beforeSession() {
        const childEnv = {
            ...process.env,
            METABOOK_E2E: '1',
            METABOOK_E2E_BIN_DIR: FAKE_BIN_DIR,
            LANG: 'C.UTF-8',
            TZ: 'UTC',
        };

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
            `[e2e]   APP_BINARY=${APP_BINARY}\n` +
            `[e2e]   FAKE_BIN_DIR=${FAKE_BIN_DIR}\n\n`
        );

        tauriDriver = spawn(TAURI_DRIVER_PATH, [], {
            stdio: ['ignore', 'pipe', 'pipe'],
            env: childEnv,
            // `shell: true` on Windows lets PATH lookups resolve
            // `tauri-driver.exe` without us having to `.exe`-suffix
            // ourselves. Ignored on POSIX.
            shell: os.platform() === 'win32',
        });
        tauriDriver.stdout?.on('data', (chunk: Buffer) => {
            process.stdout.write(chunk);
            logStream.write(chunk);
        });
        tauriDriver.stderr?.on('data', (chunk: Buffer) => {
            process.stderr.write(chunk);
            logStream.write(chunk);
        });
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

    afterSession() {
        if (!tauriDriver || tauriDriver.killed) {
            tauriDriver = null;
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

        // Wait for React to mount the FIRST time. We need to be on the
        // tauri.localhost origin (so localStorage is scoped to it)
        // AND have `executeScript` land in the real page, not a
        // half-parsed intermediate context. `browser.url(...)` above
        // returns once WebView2's pageLoadStrategy fires ('normal' =
        // load event), but the underlying msedgedriver + WebView2
        // attach path sometimes resolves that promise before React's
        // first commit — the initial CI failure of PR-C was exactly
        // this: window props injected AFTER `MultiDeviceProvider`'s
        // `useState(() => ...)` already read undefined. Wait for
        // #root to have children first so the origin + JS context is
        // definitely settled.
        const waitForRoot = async () => {
            await b.waitUntil(
                async () => {
                    try {
                        return (await b.executeAsync(
                            'var done = arguments[arguments.length - 1];' +
                            'try { var el = document.getElementById("root");' +
                            '  done(!!(el && el.childElementCount > 0)); }' +
                            'catch (_) { done(false); }'
                        )) as boolean;
                    } catch {
                        // Mid-navigation script contexts throw; treat as "not ready".
                        return false;
                    }
                },
                {
                    timeout: 45_000,
                    interval: 250,
                    timeoutMsg:
                        'Metabook #root never rendered — the WebView2 page did not load its React app.',
                }
            );
        };
        await waitForRoot();

        // Inject e2e seam values into localStorage on the
        // tauri.localhost origin, then reload so React re-mounts with
        // the values in place. localStorage survives the reload;
        // `window.*` properties would not, and injecting into `window`
        // after the first mount is a no-op (see `services/e2e.ts`
        // top-level docblock).
        //
        // Forward slashes work across Windows and POSIX — Rust's
        // `Path::new` normalises either separator.
        //
        // Seam: all frontend e2e branches route through
        // `src/services/e2e.ts` — see ADR-010 §"Frontend e2e branches".
        const scriptsDirForwardSlash = FIXTURES_SCRIPTS_DIR.replace(/\\/g, '/');
        try {
            await b.execute(function (scriptsDir: string) {
                try {
                    window.localStorage.setItem('__metabook_e2e__', '1');
                    window.localStorage.setItem('__metabook_e2e_scripts_dir__', scriptsDir);
                } catch (err) {
                    // Any storage failure here is fatal for the spec,
                    // but we can't throw from inside execute() —
                    // surface it via console.error which is teed to
                    // the tauri-driver log file in beforeSession.
                    // eslint-disable-next-line no-console
                    console.error('[e2e-inject] localStorage.setItem failed:', err);
                }
            }, scriptsDirForwardSlash);
        } catch (e) {
            console.error('[e2e] localStorage seed failed:', e);
        }

        // Force a reload so `MultiDeviceProvider`'s useState init
        // (and any other `services/e2e.ts` consumer) reads the freshly
        // seeded storage values. Prefer `location.reload()` over a
        // second `browser.url(...)` because the latter drops the
        // browser-tab history and interacts oddly with WebView2's
        // custom-protocol resolver on some builds.
        try {
            await b.execute(function () {
                window.location.reload();
            });
        } catch (e) {
            console.error('[e2e] reload after seed failed:', e);
        }

        // Wait for React to mount the SECOND time. This mount observes
        // the seeded localStorage values.
        await waitForRoot();
    },

    afterTest: async function (test, _ctx, { passed }) {
        if (passed) return;
        const screenshotDir = path.join(__dirname, 'screenshots');
        const logsDir = path.join(__dirname, 'logs');
        fs.mkdirSync(screenshotDir, { recursive: true });
        fs.mkdirSync(logsDir, { recursive: true });
        const name = `${test.parent}__${test.title}`.replace(/[^\w-]+/g, '_');

        try {
            await browser.saveScreenshot(path.join(screenshotDir, `${name}.png`));
        } catch (e) {
            console.error('[e2e] saveScreenshot failed:', e);
        }

        // Diagnostic dump: the CI failure "url stays about:blank" is
        // hard to attribute without seeing what the app itself saw.
        // Copy Metabook's boot snapshot (written by the Rust setup
        // block when METABOOK_E2E=1) into the artifact dir, and
        // record what wdio sees (URL + page source).
        const bootSrc = path.join(
            os.platform() === 'win32'
                ? (process.env.TEMP || 'C:\\Windows\\Temp')
                : os.tmpdir(),
            'metabook-e2e-boot.log'
        );
        try {
            if (fs.existsSync(bootSrc)) {
                fs.copyFileSync(bootSrc, path.join(logsDir, `${name}__metabook-boot.log`));
            }
        } catch (e) {
            console.error('[e2e] boot log copy failed:', e);
        }

        try {
            const url = await browser.getUrl();
            const source = await browser.getPageSource();
            // 64 KiB is enough to include the BottomPanel + ScriptPanel
            // subtree so failure snapshots contain the script-log
            // area. 4 KB truncated at <head>. Local dev artifact only;
            // CI upload is bounded elsewhere.
            fs.writeFileSync(
                path.join(logsDir, `${name}__wdio-view.log`),
                `url=${url}\n\n=== pageSource (first 64KB) ===\n${source.slice(0, 65536)}\n`
            );
        } catch (e) {
            console.error('[e2e] wdio-view dump failed:', e);
        }
    },
};
