/**
 * `useScrcpy` — aggregator over the five deeper hooks.
 *
 * # Historical note
 *
 * Before PR-3 of the codebase-design refactor, this file was a 567-line
 * "hydra" hook that owned devices, logs, config, theme, binary status,
 * event subscriptions, and IPC calls. See the refactor plan at
 * `.claude/plans/mattpocock-skills-improve-codebase-arch-lexical-blossom.md`
 * for the reasoning behind splitting it into:
 *
 *   - {@link ./useTheme.ts}          — theme + colour mode
 *   - {@link ./useLogs.ts}           — bounded log buffer + `scrcpy-log`
 *   - {@link ./useBinaryStatus.ts}   — scrcpy binary + download flow
 *   - {@link ./useDeviceRegistry.ts} — device list + pair/connect
 *   - {@link ./useScrcpyConfig.ts}   — ScrcpyConfig + camera + push/install
 *
 * This file is now a **thin aggregator** that wires them together and
 * exposes the same public surface as before, so `App.tsx`,
 * `MultiDeviceView`, and every other consumer of `useScrcpy()` needs no
 * change. The individual hooks are usable standalone in tests.
 *
 * # Wiring rules
 *
 * - Log lines flow from every hook → `useLogs.appendLog`.
 * - `useBinaryStatus` fires `onDownloadComplete` → `refreshDevices` +
 *   `checkScrcpy`; both are captured stably below so we don't loop.
 * - Config initialisation is gated: on mount we synchronously read the
 *   persisted `ScrcpyConfig` from localStorage BEFORE flipping the
 *   `initialized` flag, so the debounced writer in `useScrcpyConfig`
 *   doesn't overwrite it with the default.
 * - The old `sessionRunning` derived flag is preserved.
 */
import { useEffect, useRef, useState } from 'react';
import { useTheme } from './useTheme';
import { useLogs } from './useLogs';
import { useBinaryStatus } from './useBinaryStatus';
import { useDeviceRegistry } from './useDeviceRegistry';
import { useScrcpyConfig, type ScrcpyConfig } from './useScrcpyConfig';

// Re-export shared types for backwards compatibility with earlier callers
// that imported them from this file directly.
export type { ScrcpyConfig } from './useScrcpyConfig';
export type { RenderDriverOption, RenderDriverSupport } from './useBinaryStatus';

export function useScrcpy() {
    const [isInitialized, setIsInitialized] = useState(false);

    const logs = useLogs();
    const theme = useTheme({ initialized: isInitialized });
    // Shared ref: the config hook reads `activeDevice` for `-s <serial>`
    // auto-injection, but the registry hook is the one that owns it.
    // Passing a ref (not a value) breaks the circular dependency —
    // registry writes into it on every render below.
    const activeDeviceRef = useRef<string | undefined>(undefined);

    // Order: config first so registry can read `config.scrcpyPath`.
    const config = useScrcpyConfig({
        initialized: isInitialized,
        appendLog: logs.appendLog,
        activeDeviceRef,
    });
    const registry = useDeviceRegistry({
        scrcpyPath: config.config.scrcpyPath,
        appendLog: logs.appendLog,
    });

    // Keep the shared ref in sync with the registry's activeDevice.
    // Also mirror the pre-split behaviour of clearing the detected-
    // cameras cache whenever the active device changes.
    useEffect(() => {
        const prev = activeDeviceRef.current;
        activeDeviceRef.current = registry.activeDevice;
        if (prev !== registry.activeDevice) {
            config.clearDetectedCameras();
        }
        // config.clearDetectedCameras is stable (useCallback);
        // adding it would still be safe but is not required.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [registry.activeDevice]);

    // Wire the download-complete → device rescan callback. We route this
    // through a stable reference to avoid re-subscribing `scrcpy-status`
    // every render.
    const binary = useBinaryStatus({
        appendLog: logs.appendLog,
        onDownloadComplete: (payload: string) => {
            // `payload` is the resolved scrcpy path from the Rust side.
            registry.refreshDevices(payload);
        },
    });

    // Initialisation pass: hydrate the persisted `ScrcpyConfig`,
    // fire the initial scrcpy probe with the saved path, then flip the
    // `initialized` flag so downstream writers become active.
    useEffect(() => {
        const savedConfig = localStorage.getItem('scrcpy_config');
        if (savedConfig) {
            try {
                const parsed = JSON.parse(savedConfig) as Partial<ScrcpyConfig>;
                config.setConfig((prev) => ({ ...prev, ...parsed }));
                if (parsed.scrcpyPath) {
                    // Fire-and-forget: the check writes to `scrcpyStatus`
                    // and triggers onboarding if not found.
                    binary.checkScrcpy(parsed.scrcpyPath);
                }
            } catch (e) {
                console.error('Failed to parse saved config', e);
            }
        }
        setIsInitialized(true);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);

    return {
        // ── Logs ────────────────────────────────────────────────────────
        logs: logs.logs,
        setLogs: logs.setLogs,
        clearLogs: logs.clearLogs,

        // ── Theme ───────────────────────────────────────────────────────
        theme: theme.theme,
        setTheme: theme.setTheme,
        colorMode: theme.colorMode,
        setColorMode: theme.setColorMode,

        // ── Binary status / download / onboarding ──────────────────────
        scrcpyStatus: binary.scrcpyStatus,
        isDownloading: binary.isDownloading,
        downloadProgress: binary.downloadProgress,
        status: binary.status,
        renderDriverSupport: binary.renderDriverSupport,
        defaultRecordPath: binary.defaultRecordPath,
        checkScrcpy: binary.checkScrcpy,
        downloadScrcpy: binary.downloadScrcpy,
        isOnboardingOpen: binary.isOnboardingOpen,
        setIsOnboardingOpen: binary.setIsOnboardingOpen,
        completeOnboarding: binary.completeOnboarding,

        // ── Device registry ────────────────────────────────────────────
        devices: registry.devices,
        offlineDevices: registry.offlineDevices,
        activeDevice: registry.activeDevice,
        setActiveDevice: registry.setActiveDevice,
        runningDevices: registry.runningDevices,
        isRefreshing: registry.isRefreshing,
        isAutoConnect: registry.isAutoConnect,
        toggleAutoConnect: registry.toggleAutoConnect,
        historyDevices: registry.historyDevices,
        clearHistory: registry.clearHistory,
        refreshDevices: registry.refreshDevices,
        pairDevice: registry.pairDevice,
        connectDevice: registry.connectDevice,
        disconnectDevice: registry.disconnectDevice,

        // ── Config + ad-hoc device ops ─────────────────────────────────
        config: config.config,
        setConfig: config.setConfig,
        detectedCameras: config.detectedCameras,
        listScrcpyOptions: config.listScrcpyOptions,
        pushFile: config.pushFile,
        installApk: config.installApk,
        runTerminalCommand: config.runTerminalCommand,

        // ── Derived ────────────────────────────────────────────────────
        sessionRunning: registry.runningDevices.includes(registry.activeDevice || ''),
    };
}
