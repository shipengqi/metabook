/**
 * `useDeviceRegistry` — everything about the set of ADB devices.
 *
 * # What it owns
 *
 * - Online / offline device lists (`devices`, `offlineDevices`).
 * - The currently-active device (`activeDevice`, `setActiveDevice`).
 * - Running-scrcpy set (`runningDevices`), driven by the `scrcpy-status`
 *   event's per-device running boolean.
 * - Auto-refresh via the `device-list-changed` event (Rust's push-driven
 *   equivalent of `adb host:track-devices`).
 * - Pairing, connect, disconnect, and the wireless IP history buffer
 *   (`historyDevices`, `clearHistory`).
 * - The auto-connect toggle preference (`isAutoConnect`).
 * - The refresh mutex flag (`isRefreshing`) — used by connect flows to
 *   coordinate with the background poller.
 *
 * # What it does NOT own
 *
 * - scrcpy binary presence and download flow → `useBinaryStatus`.
 * - `ScrcpyConfig` and its persistence → `useScrcpyConfig`.
 * - Log buffer state → `useLogs` (this hook writes to it via `appendLog`).
 *
 * # Cross-hook coupling
 *
 * The old `useScrcpy` embedded `config.scrcpyPath` reads directly. Here
 * we take it as a parameter — the registry hook must not depend on the
 * config hook's shape.
 */
import { useCallback, useEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { useI18n } from '../i18n';
import { useTauriClient } from '../services/TauriClientContext';

const LS_AUTO_CONNECT = 'scrcpy_auto_connect';
const LS_HISTORY = 'scrcpy_history';
const HISTORY_MAX = 10;

interface UseDeviceRegistryOptions {
    /**
     * The effective scrcpy install path — usually `config.scrcpyPath`
     * from `useScrcpyConfig`. Passed in rather than read directly so
     * this hook has no dependency on config shape.
     */
    scrcpyPath?: string;
    /** Sink for domain log messages (typically `useLogs.appendLog`). */
    appendLog?: (line: string) => void;
}

export function useDeviceRegistry({ scrcpyPath, appendLog }: UseDeviceRegistryOptions = {}) {
    const { t } = useI18n();
    const tauri = useTauriClient();

    const [devices, setDevices] = useState<string[]>([]);
    const [offlineDevices, setOfflineDevices] = useState<string[]>([]);
    const [activeDevice, setActiveDevice] = useState<string>('');
    const [runningDevices, setRunningDevices] = useState<string[]>([]);
    const [isRefreshing, setIsRefreshing] = useState(false);
    const [isAutoConnect, setIsAutoConnect] = useState<boolean>(true);
    const [historyDevices, setHistoryDevices] = useState<string[]>([]);

    // Refs so effect closures can see the latest values without
    // re-subscribing every render.
    const prevDevicesRef = useRef<string[]>([]);
    const isRefreshingRef = useRef(false);
    const scrcpyPathRef = useRef<string | undefined>(scrcpyPath);
    const activeDeviceRef = useRef<string>(activeDevice);

    useEffect(() => { scrcpyPathRef.current = scrcpyPath; }, [scrcpyPath]);
    useEffect(() => { activeDeviceRef.current = activeDevice; }, [activeDevice]);
    useEffect(() => { isRefreshingRef.current = isRefreshing; }, [isRefreshing]);

    // Load the auto-connect preference and IP history from localStorage
    // once on mount.
    useEffect(() => {
        const savedAuto = localStorage.getItem(LS_AUTO_CONNECT);
        if (savedAuto !== null) setIsAutoConnect(savedAuto === 'true');

        const savedHistory = localStorage.getItem(LS_HISTORY);
        if (savedHistory) {
            try {
                setHistoryDevices(JSON.parse(savedHistory));
            } catch (e) {
                console.error('Failed to parse history', e);
            }
        }
    }, []);

    const toggleAutoConnect = useCallback((val: boolean) => {
        setIsAutoConnect(val);
        localStorage.setItem(LS_AUTO_CONNECT, val.toString());
    }, []);

    const addToHistory = useCallback((ip: string) => {
        if (!ip.includes(':')) return; // Only add valid IP:Port combos.
        setHistoryDevices((prev) => {
            const next = [ip, ...prev.filter((d) => d !== ip)].slice(0, HISTORY_MAX);
            localStorage.setItem(LS_HISTORY, JSON.stringify(next));
            return next;
        });
    }, []);

    const clearHistory = useCallback(() => {
        setHistoryDevices([]);
        localStorage.removeItem(LS_HISTORY);
    }, []);

    const refreshDevices = useCallback(
        async (customPath?: string, silent: boolean = false) => {
            if (isRefreshingRef.current) return;
            setIsRefreshing(true);
            const path = customPath ?? scrcpyPathRef.current;
            try {
                const res = await tauri.getDevices(path);

                if (!res.error) {
                    // TS narrowing: the `!error` branch of the discriminated
                    // union carries `devices`/`offline_devices`.
                    const newDevices = res.devices ?? [];
                    const newOfflineDevices = res.offline_devices ?? [];
                    const prevDevices = prevDevicesRef.current;

                    const added = newDevices.filter((d) => !prevDevices.includes(d));
                    const removed = prevDevices.filter((d) => !newDevices.includes(d));

                    added.forEach((device) => appendLog?.(t('logs.newDeviceDiscovered', { device })));
                    removed.forEach((device) => appendLog?.(t('logs.deviceDisconnected', { device })));

                    setDevices(newDevices);
                    setOfflineDevices(newOfflineDevices);
                    prevDevicesRef.current = newDevices;

                    if (!silent && added.length === 0 && removed.length === 0) {
                        appendLog?.(t('logs.discoveryActive', { count: newDevices.length }));
                    }

                    if (newDevices.length > 0 && !activeDeviceRef.current) {
                        setActiveDevice(newDevices[0]);
                    }
                } else {
                    appendLog?.(t('logs.discoveryError', { error: res.error }));
                }
            } catch (e) {
                console.error(e);
                appendLog?.(t('logs.errorRefreshingDevices', { error: String(e) }));
            } finally {
                setIsRefreshing(false);
            }
        },
        [tauri, t, appendLog],
    );

    const pairDevice = useCallback(
        async (ip: string, code: string, customPath?: string) => {
            const path = customPath ?? scrcpyPathRef.current;
            try {
                const res = await tauri.adbPair(ip, code, path);
                if (res.success) {
                    appendLog?.(t('logs.successfullyPaired', { ip }));
                    await refreshDevices(path, true);
                } else {
                    appendLog?.(t('logs.pairingFailed', { message: String(res.message) }));
                    if (typeof res.message === 'string' && res.message.includes('protocol fault')) {
                        appendLog?.(t('logs.pairingProtocolFault'));
                    }
                }
                return res;
            } catch (e: any) {
                appendLog?.(t('logs.pairingError', { error: String(e) }));
                return { success: false, message: String(e) };
            }
        },
        [tauri, t, appendLog, refreshDevices],
    );

    const connectDevice = useCallback(
        async (ip: string, customPath?: string) => {
            setIsRefreshing(true);
            const path = customPath ?? scrcpyPathRef.current;
            try {
                let res = await tauri.adbConnect(ip, path);

                // Retry: force-disconnect stale state, then reconnect.
                if (
                    !res.success &&
                    typeof res.message === 'string' &&
                    (res.message.includes('failed to connect') || res.message.includes('cannot connect'))
                ) {
                    appendLog?.(t('logs.connectionFailedRetrying'));
                    await tauri.runTerminalCommand(`adb disconnect ${ip}`, undefined, path);
                    await new Promise((r) => setTimeout(r, 500));
                    res = await tauri.adbConnect(ip, path);
                }

                if (res.success) {
                    appendLog?.(t('logs.connectedSuccessfully', { ip }));
                    addToHistory(ip);
                    await new Promise((r) => setTimeout(r, 1000));
                    setIsRefreshing(false); // Let refreshDevices below run.
                    await refreshDevices(path, true);
                } else {
                    appendLog?.(t('logs.connectionFailed', { message: String(res.message) }));
                    if (
                        typeof res.message === 'string' &&
                        (res.message.includes('failed to connect') || res.message.includes('cannot connect'))
                    ) {
                        appendLog?.(t('logs.connectionStaleTip'));
                    }
                }
                return res;
            } catch (e: any) {
                appendLog?.(t('logs.connectionError', { error: String(e) }));
                return { success: false, message: String(e) };
            } finally {
                setIsRefreshing(false);
            }
        },
        [tauri, t, appendLog, addToHistory, refreshDevices],
    );

    const disconnectDevice = useCallback(
        async (ip: string) => {
            await tauri.adbDisconnect(ip, scrcpyPathRef.current);
            await refreshDevices();
        },
        [tauri, refreshDevices],
    );

    // Subscribe to the running-device side of `scrcpy-status`. The
    // download flow variants are handled by `useBinaryStatus`.
    useEffect(() => {
        const unlisten = listen<any>('scrcpy-status', (event) => {
            const data = event.payload;
            if (data?.device && typeof data?.running === 'boolean') {
                setRunningDevices((prev) => {
                    if (data.running) return [...new Set([...prev, data.device])];
                    return prev.filter((d) => d !== data.device);
                });
            }
        });
        return () => {
            unlisten.then((f) => f());
        };
    }, []);

    // Rust's `device-list-changed` push replaces the old 15s poller.
    // Re-key by `scrcpyPath` so a mid-session path change re-scans.
    useEffect(() => {
        let mounted = true;
        let unlisten: (() => void) | null = null;
        listen('device-list-changed', () => {
            if (mounted) refreshDevices(undefined, true);
        }).then((fn) => {
            unlisten = fn;
            if (!mounted) fn();
        });
        return () => {
            mounted = false;
            unlisten?.();
        };
    }, [scrcpyPath, refreshDevices]);

    return {
        devices,
        offlineDevices,
        activeDevice,
        setActiveDevice,
        runningDevices,
        isRefreshing,
        isAutoConnect,
        toggleAutoConnect,
        historyDevices,
        clearHistory,
        refreshDevices,
        pairDevice,
        connectDevice,
        disconnectDevice,
    };
}
