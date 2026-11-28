/**
 * `MultiDeviceContext` — the aggregate app-state seam consumed by every
 * component under `<MultiDeviceView>`.
 *
 * # Why this exists
 *
 * Before PR-5 of the codebase-design refactor, `App.tsx` composed four
 * hooks (`useScrcpy`, `useMultiDevice`, `useDeviceConfigs`, plus alerts
 * and `scriptsDir`) and passed them as a bundle of props into
 * `MultiDeviceView`, which then spread them to a dozen descendants —
 * classic props-drilling. This context holds the same bundle so
 * consumers can pull only what they need.
 *
 * # What lives here
 *
 * - {@link MultiDeviceContextValue.scrcpy}: the aggregated `useScrcpy()`
 *   hook, providing devices, logs, config, theme, binary status, etc.
 * - {@link MultiDeviceContextValue.multi}: multi-device UX state — group
 *   selection, device groups, batch operations.
 * - {@link MultiDeviceContextValue.deviceConfigs}: per-device
 *   `ScrcpyConfig` overrides.
 * - {@link MultiDeviceContextValue.mirrorHealth}: mirror-stream failures
 *   and per-device retry ticks.
 * - {@link MultiDeviceContextValue.scriptsDir}: the user-selected Rhai
 *   scripts directory (persisted in localStorage).
 * - {@link MultiDeviceContextValue.apiKeyValid}: whether the backend API
 *   key is currently valid.
 *
 * # Boundary
 *
 * This context is only meaningful inside `<MultiDeviceProvider>`, which
 * `App.tsx` mounts. Consumers outside that scope get `null` and MUST
 * fall back to explicit props — because a stub default would silently
 * paper over what is actually a wiring bug.
 */
import type { ApiKeyManager } from '../hooks/useApiKeyValidation';
import { createContext, useContext } from 'react';
import type { useMultiDevice } from '../hooks/useMultiDevice';
import type { useScrcpy } from '../hooks/useScrcpy';
import type { useDeviceConfigs } from '../hooks/useDeviceConfigs';
import type { MirrorHealth } from '../hooks/useMirrorHealth';

export type MultiDeviceHook = ReturnType<typeof useMultiDevice>;
export type ScrcpyHook = ReturnType<typeof useScrcpy>;
export type DeviceConfigsHook = ReturnType<typeof useDeviceConfigs>;

export interface MultiDeviceContextValue {
    multi: MultiDeviceHook;
    scrcpy: ScrcpyHook;
    deviceConfigs: DeviceConfigsHook;
    /** Mirror-stream failure state and retry controls. */
    mirrorHealth: MirrorHealth;
    scriptsDir: string;
    setScriptsDir: (dir: string) => void;
    apiKeyValid: boolean;
    apiKey: ApiKeyManager;
    apiKeySettingsOpen: boolean;
    openApiKeySettings: () => void;
    closeApiKeySettings: () => void;
}

export const MultiDeviceContext = createContext<MultiDeviceContextValue | null>(null);

/**
 * Grab the ambient `MultiDeviceContextValue`. Throws if no provider is
 * mounted — a stub default was deliberately not provided so a wiring
 * bug fails loud rather than quietly rendering an empty UI.
 */
export function useMultiDeviceContext(): MultiDeviceContextValue {
    const ctx = useContext(MultiDeviceContext);
    if (!ctx) {
        throw new Error(
            'useMultiDeviceContext() called outside <MultiDeviceProvider>. ' +
                'Mount MultiDeviceProvider at the app root (App.tsx does this).',
        );
    }
    return ctx;
}
