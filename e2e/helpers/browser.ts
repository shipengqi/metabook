/**
 * Shared browser / boot helpers used by wdio.conf.ts hooks (and,
 * transitively, every spec via the `before` fixture).
 *
 * Extracted from wdio.conf.ts's `before()` and `afterTest()` so that
 * (a) the config file stays a config file (fewer inline
 * responsibilities), (b) new specs that need a fresh reload can call
 * `waitForRoot(browser)` directly without copy-pasting the mount
 * sentinel, and (c) unit-testing seams become possible if we ever
 * grow one.
 *
 * # Byte-identical behaviour promise
 *
 * The four functions below encapsulate logic previously inlined at
 * `wdio.conf.ts:258-330` and `:333-380`. If you touch them, run
 * `boot.spec.ts` locally as the smoke check — the pre-existing
 * 3-spec suite must stay green.
 */

import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';

/**
 * Poll `document.getElementById('root').childElementCount > 0` in the
 * page context until React has mounted, or until `timeout` elapses.
 *
 * We need to wait for React because msedgedriver's WebView2 attach
 * path sometimes resolves `browser.url(...)` BEFORE React's first
 * commit — see the header comment in `wdio.conf.ts::before` for the
 * full story. Called twice by the `before` hook: once after
 * navigation, once after localStorage seed + reload.
 */
export async function waitForRoot(
    b: WebdriverIO.Browser,
    timeout = 45_000,
): Promise<void> {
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
            timeout,
            interval: 250,
            timeoutMsg:
                'Metabook #root never rendered — the WebView2 page did not load its React app.',
        }
    );
}

/**
 * Seed `__metabook_e2e__`, `__metabook_e2e_scripts_dir__`,
 * `scrcpy_api_key_intro_done` and `metabook_locale` into
 * localStorage on the tauri.localhost origin, then trigger
 * `window.location.reload()`. The caller MUST run `waitForRoot()`
 * afterwards to observe the second mount.
 *
 * Rationale for localStorage over `window.*` — the seed must survive
 * a page reload so `MultiDeviceProvider`'s `useState(() => ...)`
 * initialiser can read it on its next run; `window.*` is dropped by
 * reload, and injecting after mount is a no-op (see
 * `src/services/e2e.ts` top-level docblock).
 *
 * @param scriptsDirForwardSlash — absolute path with `/` separators.
 *   Windows backslashes are normalised by the caller so a single
 *   string works cross-platform (Rust `Path::new` accepts either).
 */
export async function seedE2ELocalStorage(
    b: WebdriverIO.Browser,
    scriptsDirForwardSlash: string,
): Promise<void> {
    try {
        await b.execute(function (scriptsDir: string) {
            try {
            window.localStorage.setItem('__metabook_e2e__', '1');
            window.localStorage.setItem('__metabook_e2e_scripts_dir__', scriptsDir);
            // `App.tsx::AppInner` opens the full-screen OnboardingModal
            // while the API key is still validating on a fresh mount
            // (`!intro_done && !apiKey.busy && configured === false`).
            // `ApiKeySettingsPage.deferIntro()` can miss that window
            // because `checkScrcpy` / key validation are async, leaving
            // a modal covering the whole app for the rest of the spec.
            // Seeding the flag here makes the post-reload mount skip it
            // entirely. `checkScrcpy` returns found:true under the fake
            // binaries, so the modal's other trigger cannot fire either.
            window.localStorage.setItem('scrcpy_api_key_intro_done', 'true');
            // `wdio.conf.ts` sets LANG=C.UTF-8 "to force UTC + English",
            // but WebView2 derives `navigator.language` from the Windows
            // display locale, NOT from LANG. Without an explicit
            // `metabook_locale`, a zh-CN runner renders Chinese API-key
            // feedback and api-key.spec.ts's
            // `stringContaining('not saved')` assertion fails. Pin the
            // locale so every spec is language-deterministic on every
            // runner (CI is en-US, local dev is often zh-CN).
            window.localStorage.setItem('metabook_locale', 'en');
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

    try {
        await b.execute(function () {
            window.location.reload();
        });
    } catch (e) {
        console.error('[e2e] reload after seed failed:', e);
    }
}

/**
 * Copy Metabook's boot snapshot (written by the Rust setup block
 * when `METABOOK_E2E=1` — see `src-tauri/src/lib.rs::run`) into
 * `<logsDir>/<slug>__metabook-boot.log`. Silent no-op if the source
 * is absent (Metabook didn't finish booting).
 *
 * Uses `%TEMP%` on Windows, `os.tmpdir()` elsewhere — matches the
 * `std::env::temp_dir()` call the Rust side uses.
 */
export function readMetabookBootLog(logsDir: string, slug: string): void {
    const bootSrc = path.join(
        os.platform() === 'win32'
            ? (process.env.TEMP || 'C:\\Windows\\Temp')
            : os.tmpdir(),
        'metabook-e2e-boot.log',
    );
    try {
        if (fs.existsSync(bootSrc)) {
            fs.copyFileSync(bootSrc, path.join(logsDir, `${slug}__metabook-boot.log`));
        }
    } catch (e) {
        console.error('[e2e] boot log copy failed:', e);
    }
}

/**
 * Filesystem-safe slug for artifact filenames. Collapses every
 * non-word / non-dash character into `_`. Kept in sync with the
 * historical `${test.parent}__${test.title}`.replace(/[^\w-]+/g, '_')`
 * transform used by `afterTest` — screenshots and logs from the same
 * test share this slug.
 */
export function slugify(parent: string, title: string): string {
    return `${parent}__${title}`.replace(/[^\w-]+/g, '_');
}
