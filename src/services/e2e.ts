/**
 * `src/services/e2e.ts` — the single seam through which the e2e
 * harness (WebdriverIO + tauri-driver, ADR-010) alters frontend
 * behaviour.
 *
 * # Contract
 *
 * The e2e wdio config (`e2e/wdio.conf.ts`) writes to localStorage
 * before every spec:
 *
 *   localStorage['__metabook_e2e__']            = '1';
 *   localStorage['__metabook_e2e_scripts_dir__'] = '<abs path>';
 *
 * ...then forces a `location.reload()` so React re-mounts with those
 * values already present in storage.
 *
 * All frontend e2e branches route through the helpers here rather
 * than reading `localStorage` directly at their call sites — that way
 * when the e2e vs prod split needs to move (or a helper needs a
 * fallback), there's ONE file to touch. When a new branch appears,
 * add it here, not inline at the call site.
 *
 * # Why localStorage and not `window.__METABOOK_E2E__`
 *
 * An earlier iteration set `window` properties from wdio's `before`
 * hook. That relied on `browser.execute(...)` running BEFORE
 * `MultiDeviceProvider`'s `useState` initialiser fires. In practice
 * `browser.url('http://tauri.localhost/')` returned only after the
 * WebView2 pageLoadStrategy fired (document readyState 'complete'),
 * by which time React had already mounted — so the `useState` init
 * read pre-injection `undefined` and the spec saw an empty script
 * list. localStorage survives the reload; the second mount observes
 * the values reliably.
 *
 * # Why not `import.meta.env`
 *
 * Because these values are set per-spec by wdio AT RUNTIME (against
 * the same prod bundle), not at build time. `import.meta.env` is
 * inlined by Vite; the e2e-flavoured build already reuses the
 * regular bundle (see `src-tauri/tauri.e2e.conf.json` — only window
 * shape differs).
 *
 * # Why not a `useE2E()` hook
 *
 * The two current call sites (`MultiDeviceProvider`, script-run gate)
 * are both non-reactive: read once at init or per-render. A hook
 * would add ceremony without value. If a future branch needs to
 * *react* to the flag flipping mid-session, promote to a hook.
 */

/** localStorage key set by wdio to mark the process as e2e-hosted. */
const LS_E2E = '__metabook_e2e__';
/** localStorage key set by wdio to override the scripts directory. */
const LS_E2E_SCRIPTS_DIR = '__metabook_e2e_scripts_dir__';

/** True iff the process is running under the e2e harness. */
export function isE2E(): boolean {
    if (typeof window === 'undefined') return false;
    try {
        return window.localStorage.getItem(LS_E2E) === '1';
    } catch {
        return false;
    }
}

/**
 * Scripts directory injected by wdio for the script-panel spec.
 * Returns `undefined` outside e2e — production reads its regular
 * `scriptsDir` localStorage key (see `MultiDeviceProvider`).
 */
export function e2eScriptsDir(): string | undefined {
    if (!isE2E()) return undefined;
    try {
        return window.localStorage.getItem(LS_E2E_SCRIPTS_DIR) ?? undefined;
    } catch {
        return undefined;
    }
}
