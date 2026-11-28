/**
 * `<MultiDeviceProvider>` — mounts the four hooks that back
 * {@link MultiDeviceContext} and exposes them to descendants via one
 * context value. Mount this once inside `<AlertHost>` at the app root.
 *
 * # Why the hooks live here (not in App.tsx)
 *
 * Before PR-5 the aggregating hooks (`useScrcpy` etc.) were called in
 * `App.tsx`, then re-passed as props down through `<MultiDeviceView>`
 * and its half-dozen descendants. Centralising the hook construction
 * inside this provider means:
 *
 * 1. `App.tsx` only sees the union type — it doesn't need to know
 *    which underlying hooks power the state.
 * 2. Any component under the provider can `useMultiDeviceContext()`
 *    without props-drilling.
 * 3. Testing a single `<MultiDeviceView>` in isolation now means
 *    supplying a `<MultiDeviceContext.Provider value={...}>` with a
 *    fake object — no need to render the real hook tree.
 *
 * # Wiring
 * API-key metadata and management are owned by the single validator hook
 * mounted here. scriptsDir is a separate persisted user preference.
 */
import { useState, useCallback } from 'react';
import type { ReactNode } from 'react';
import { MultiDeviceContext } from './MultiDeviceContext';
import { useScrcpy } from '../hooks/useScrcpy';
import { useMultiDevice } from '../hooks/useMultiDevice';
import { useDeviceConfigs } from '../hooks/useDeviceConfigs';
import { useMirrorHealth } from '../hooks/useMirrorHealth';
import { useApiKeyValidation } from '../hooks/useApiKeyValidation';
import { e2eScriptsDir } from '../services/e2e';

interface MultiDeviceProviderProps {
    children: ReactNode;
}

const LS_SCRIPTS_DIR = 'scriptsDir';

/**
 * Build the aggregate value and provide it to the tree. `useScrcpy`
 * runs here — see the top-level docblock for why.
 */
export function MultiDeviceProvider({ children }: MultiDeviceProviderProps) {
    const scrcpy = useScrcpy();
    const [apiKeySettingsOpen, setApiKeySettingsOpen] = useState(false);
    const openApiKeySettings = useCallback(() => setApiKeySettingsOpen(true), []);
    const closeApiKeySettings = useCallback(() => setApiKeySettingsOpen(false), []);
    // API-key validator logs use a 200-line window (wider than the
    // default `useLogs` buffer). Historical behaviour preserved from
    // the pre-refactor App.tsx.
    const apiKey = useApiKeyValidation((msg: string) =>
        scrcpy.setLogs((prev) => [...prev.slice(-200), msg]),
    );
    const multi = useMultiDevice({
        devices: scrcpy.devices,
        offlineDevices: scrcpy.offlineDevices,
        runningDevices: scrcpy.runningDevices,
        scrcpyPath: scrcpy.config.scrcpyPath,
    });
    const deviceConfigs = useDeviceConfigs();
    const mirrorHealth = useMirrorHealth(scrcpy.devices);

    const [scriptsDir, setScriptsDirState] = useState<string>(
        // e2e harness injects `window.__METABOOK_E2E_SCRIPTS_DIR__`
        // BEFORE React mounts (see `e2e/wdio.conf.ts`'s `before` hook)
        // so this useState initialiser observes it. Prod continues to
        // read localStorage — the seam is `src/services/e2e.ts`.
        () => e2eScriptsDir() ?? localStorage.getItem(LS_SCRIPTS_DIR) ?? '',
    );
    const setScriptsDir = (dir: string) => {
        setScriptsDirState(dir);
        localStorage.setItem(LS_SCRIPTS_DIR, dir);
    };

    // Intentionally not memoised: the constituent hook returns already
    // encapsulate their own stability (setState identities, useCallback,
    // etc.). Re-creating the outer object on every render is cheap and
    // avoids the trap of a stale `useMemo` cache when one of the deps
    // silently changes identity.
    const value = {
        scrcpy,
        multi,
        deviceConfigs,
        mirrorHealth,
        scriptsDir,
        setScriptsDir,
        apiKey,
        apiKeyValid: apiKey.apiKeyValid,
        apiKeySettingsOpen,
        openApiKeySettings,
        closeApiKeySettings,
    };

    return <MultiDeviceContext.Provider value={value}>{children}</MultiDeviceContext.Provider>;
}
