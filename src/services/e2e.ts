/**
 * `src/services/e2e.ts` — the single seam through which the e2e
 * harness (WebdriverIO + tauri-driver, ADR-010) alters frontend
 * behaviour.
 *
 * # Contract
 *
 * The e2e wdio config (`e2e/wdio.conf.ts`) injects a small script
 * before every spec via `browser.execute(...)` that sets:
 *
 *   window.__METABOOK_E2E__ = true;
 *   window.__METABOOK_E2E_SCRIPTS_DIR__ = "<abs path>";
 *
 * All frontend e2e branches route through the helpers here rather
 * than reading `window.*` at their call sites — that way when the
 * e2e vs prod split needs to move (or a helper needs a fallback),
 * there's ONE file to touch. When a new branch appears, add it here,
 * not inline at the call site.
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

declare global {
    interface Window {
        __METABOOK_E2E__?: boolean;
        __METABOOK_E2E_SCRIPTS_DIR__?: string;
    }
}

/** True iff the process is running under the e2e harness. */
export function isE2E(): boolean {
    return typeof window !== 'undefined' && window.__METABOOK_E2E__ === true;
}

/**
 * Scripts directory injected by wdio for the script-panel spec.
 * Returns `undefined` outside e2e — production reads localStorage.
 */
export function e2eScriptsDir(): string | undefined {
    if (!isE2E()) return undefined;
    return window.__METABOOK_E2E_SCRIPTS_DIR__;
}

// Empty export marks this as a module (needed for the `declare global`
// augmentation above to be picked up as a module augmentation rather
// than a script-file declaration).
export {};
