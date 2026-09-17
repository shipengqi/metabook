/**
 * WebdriverIO configuration for Metabook e2e tests.
 *
 * Runs the built Tauri app (`src-tauri/target/release/metabook[.exe]`)
 * under `tauri-driver`, which proxies W3C WebDriver to the native
 * webview driver (WebView2's msedgedriver on Windows,
 * WebKitWebDriver on Linux; macOS is NOT supported — see
 * docs/adr/ADR-010-e2e-with-tauri-driver.md).
 *
 * The app is launched with `METABOOK_E2E=1` +
 * `METABOOK_E2E_BIN_DIR=<abs path to e2e/fake-bins/target/release>`,
 * which routes every `adb` / `scrcpy` invocation to the fake binaries
 * (see `../src-tauri/src/commands/mod.rs::get_binary_path`).
 */
import * as path from 'node:path';
import * as os from 'node:os';
import * as fs from 'node:fs';

const REPO_ROOT = path.resolve(__dirname, '..');
const FAKE_BIN_DIR = path.join(REPO_ROOT, 'e2e/fake-bins/target/release');
const APP_BINARY = (() => {
    const isWin = os.platform() === 'win32';
    const name = isWin ? 'metabook.exe' : 'metabook';
    return path.join(REPO_ROOT, 'src-tauri/target/release', name);
})();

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

export const config: WebdriverIO.Config = {
    runner: 'local',
    tsConfigPath: './tsconfig.json',

    specs: ['./specs/**/*.spec.ts'],
    maxInstances: 1, // Tauri opens one webview per session; serialize.

    hostname: '127.0.0.1',
    port: 4444,

    capabilities: [
        {
            // `tauri-driver` recognises this browserName. It forwards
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
            } as unknown as WebdriverIO.Capabilities['tauri:options'],
        } as unknown as WebdriverIO.Capabilities,
    ],

    logLevel: 'info',
    bail: 0,
    baseUrl: '',
    waitforTimeout: 15_000,
    connectionRetryTimeout: 120_000,
    connectionRetryCount: 3,

    services: [
        [
            'tauri' as unknown as string,
            {
                // `tauri-driver` binary — must be on PATH. In CI we
                // `cargo install tauri-driver` first.
                tauriDriverPath: process.env.TAURI_DRIVER_PATH || 'tauri-driver',
            },
        ],
    ],

    framework: 'mocha',
    reporters: ['spec'],

    mochaOpts: {
        ui: 'bdd',
        timeout: 90_000,
    },

    afterTest: async function (test, _ctx, { passed }) {
        if (passed) return;
        // Snapshot the failing screen; CI uploads this directory as
        // an artifact.
        const dir = path.join(__dirname, 'screenshots');
        fs.mkdirSync(dir, { recursive: true });
        const name = `${test.parent}__${test.title}`.replace(/[^\w-]+/g, '_');
        try {
            await browser.saveScreenshot(path.join(dir, `${name}.png`));
        } catch (e) {
            // Non-fatal; sometimes the webview is already dead.
            console.error('[e2e] saveScreenshot failed:', e);
        }
    },
};
