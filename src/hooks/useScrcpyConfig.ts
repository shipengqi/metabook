/**
 * `useScrcpyConfig` — the persisted `ScrcpyConfig` object plus the
 * operations that read from / write through it.
 *
 * # What it owns
 *
 * - The `config` object and its debounced persistence to
 *   `localStorage.scrcpy_config`.
 * - `detectedCameras` — populated by `listScrcpyOptions('--list-cameras')`.
 * - Ad-hoc device operations that only make sense in the presence of a
 *   `scrcpyPath`: `pushFile`, `installApk`, `runTerminalCommand`,
 *   `listScrcpyOptions`. Each defaults `customPath` to `config.scrcpyPath`.
 *
 * # What it does NOT own
 *
 * - ADB pair / connect / disconnect / device list → `useDeviceRegistry`.
 * - Binary detection / download → `useBinaryStatus`.
 *
 * # Why cameras live here
 *
 * `listScrcpyOptions('--list-cameras')` writes to `detectedCameras` as a
 * side-effect. Cameras are semantically per-device but *display* per
 * config panel (the config drawer parses camera IDs into a dropdown).
 * Keeping them next to `config` avoids threading yet another callback
 * back into the aggregator.
 *
 * # Initialisation gate
 *
 * `initialized` is a hydration barrier: while it's `false`, the debounced
 * persistence effect is skipped so the initial default doesn't stomp on
 * what we're about to read from localStorage in `App.tsx`. Once the
 * caller flips it to `true`, subsequent config changes flow through
 * normally.
 */
import { useCallback, useEffect, useRef, useState } from 'react';
import { useI18n } from '../i18n';
import { useTauriClient } from '../services/TauriClientContext';
import { appErrorMessage } from '../services/appError';

export interface ScrcpyConfig {
    device: string;
    sessionMode: string;
    bitrate?: number;
    fps?: number;
    stayAwake?: boolean;
    turnOff?: boolean;
    scrcpyPath?: string;
    rotation?: string;
    res?: string;
    hidKeyboard?: boolean;
    hidMouse?: boolean;
    keepActive?: boolean;
}

const LS_CONFIG = 'scrcpy_config';
const DEBOUNCE_MS = 400;

const DEFAULT_CONFIG: ScrcpyConfig = {
    device: '',
    sessionMode: 'mirror',
    bitrate: 1,
    fps: 10,
    stayAwake: false,
    turnOff: false,
    res: '800',
    hidKeyboard: false,
    hidMouse: false,
    keepActive: false,
};

export interface DetectedCamera {
    id: string;
    name: string;
}

interface UseScrcpyConfigOptions {
    /**
     * Persistence gate — see the file-level docblock for why.
     * Defaults to `true` because standalone consumers of this hook
     * usually don't have a separate init phase.
     */
    initialized?: boolean;
    /** Sink for domain log messages. */
    appendLog?: (line: string) => void;
    /**
     * Ref pointing to the currently-selected device (owned by
     * `useDeviceRegistry` in the aggregator, or user-managed here in
     * standalone use). Used to auto-inject `-s <serial>` into
     * `runTerminalCommand` when the caller doesn't specify one.
     *
     * Passed as a ref rather than a value so the config hook can be
     * initialised before the registry hook without a circular
     * dependency — the ref content is filled in later by the caller.
     */
    activeDeviceRef?: React.RefObject<string | undefined>;
}

export function useScrcpyConfig({
    initialized = true,
    appendLog,
    activeDeviceRef: externalActiveDeviceRef,
}: UseScrcpyConfigOptions = {}) {
    const { t } = useI18n();
    const tauri = useTauriClient();

    const [config, setConfig] = useState<ScrcpyConfig>(DEFAULT_CONFIG);
    const [detectedCameras, setDetectedCameras] = useState<DetectedCamera[]>([]);

    // Refs so async closures see the latest values without re-creating
    // the callbacks every render.
    const configRef = useRef<ScrcpyConfig>(config);
    const internalActiveDeviceRef = useRef<string | undefined>(undefined);
    // Prefer the caller-supplied ref (aggregator wiring); fall back to
    // our own no-op ref for standalone use.
    const activeDeviceRef = externalActiveDeviceRef ?? internalActiveDeviceRef;
    useEffect(() => { configRef.current = config; }, [config]);

    // Clear camera cache whenever the caller signals that the active
    // device has changed. Standalone consumers of this hook can trigger
    // that by re-rendering with a new `activeDeviceRef` identity — the
    // aggregator does not, so it explicitly forwards a `resetCameras`
    // call from its `setActiveDevice` handler if it ever needs to.
    // In practice the pre-split behaviour was equivalent to "clear on
    // device change", achieved via a dependency on the value itself; we
    // preserve that in the aggregator (see useScrcpy.ts).

    // Debounced persistence. Sliders + inputs would otherwise thrash
    // localStorage on every keystroke.
    useEffect(() => {
        if (!initialized) return;
        const id = setTimeout(() => {
            localStorage.setItem(LS_CONFIG, JSON.stringify(config));
        }, DEBOUNCE_MS);
        return () => clearTimeout(id);
    }, [config, initialized]);

    const listScrcpyOptions = useCallback(
        async (device: string, arg: string, customPath?: string) => {
            try {
                appendLog?.(t('logs.runningScrcpyArg', { arg }));
                const res = await tauri.listScrcpyOptions(
                    device,
                    arg,
                    customPath || configRef.current.scrcpyPath,
                );
                if (res.output) {
                    const lines = res.output.split('\n');
                    appendLog?.(lines.join('\n'));

                    if (arg === '--list-cameras') {
                        const cameras: DetectedCamera[] = [];
                        lines.forEach((line) => {
                            const trimmedLine = line.trim();
                            // scrcpy 3.x: "    --camera-id=0    (back, 4080x3060, fps=[15, 20, 24, 30])"
                            const newMatch = trimmedLine.match(/--camera-id=(\w+)\s*\((.*?)\)/);
                            // legacy: "    - [0] (3264x2448) back, macro"
                            const oldMatch = trimmedLine.match(/^(?:-\s*)?\[(\w+)\]\s*\((.*?)\)\s*(.*)/);

                            if (newMatch) {
                                const id = newMatch[1];
                                const details = newMatch[2];
                                cameras.push({ id, name: `${id}: ${details}` });
                            } else if (oldMatch) {
                                const id = oldMatch[1];
                                const resolution = oldMatch[2];
                                const metadata = oldMatch[3].replace(/\r$/, '').trim();
                                cameras.push({
                                    id,
                                    name: `${id}: ${metadata || 'Camera'} (${resolution})`,
                                });
                            }
                        });
                        if (cameras.length > 0) {
                            setDetectedCameras(cameras);
                        } else {
                            appendLog?.(t('logs.noCamerasParsed'));
                        }
                    }
                }
                return res;
            } catch (e: unknown) {
                // PR-18: pushFile / installApk / listScrcpyOptions used to
                // encode IPC failure as `{success:false, message}` inside
                // the resolved Value. Now IPC failures reject with an
                // AppError. We keep the *return* shape stable for existing
                // callers by synthesising a matching envelope from the
                // caught error.
                const message = appErrorMessage(e);
                appendLog?.(t('logs.genericError', { error: message }));
                return { success: false, output: message };
            }
        },
        [tauri, t, appendLog],
    );

    const pushFile = useCallback(
        async (device: string, filePath: string, customPath?: string) => {
            try {
                appendLog?.(t('logs.pushingFile', { device, filePath }));
                const res = await tauri.pushFile(
                    device,
                    filePath,
                    customPath || configRef.current.scrcpyPath,
                );
                appendLog?.(t('logs.adbPrefix', { message: String(res.message) }));
                return res;
            } catch (e: unknown) {
                const message = appErrorMessage(e);
                appendLog?.(t('logs.genericError', { error: message }));
                return { success: false, message };
            }
        },
        [tauri, t, appendLog],
    );

    const installApk = useCallback(
        async (device: string, filePath: string, customPath?: string) => {
            try {
                appendLog?.(t('logs.installingApk', { device, filePath }));
                const res = await tauri.installApk(
                    device,
                    filePath,
                    customPath || configRef.current.scrcpyPath,
                );
                appendLog?.(t('logs.adbPrefix', { message: String(res.message) }));
                return res;
            } catch (e: unknown) {
                const message = appErrorMessage(e);
                appendLog?.(t('logs.genericError', { error: message }));
                return { success: false, message };
            }
        },
        [tauri, t, appendLog],
    );

    const runTerminalCommand = useCallback(
        async (command: string, customPath?: string) => {
            try {
                const lower = command.trim().toLowerCase();
                const prefix = lower.startsWith('scrcpy') || lower.startsWith('adb') ? '' : 'adb ';
                appendLog?.(`> ${prefix}${command}`);

                const res = await tauri.runTerminalCommand(
                    command,
                    activeDeviceRef.current,
                    customPath || configRef.current.scrcpyPath,
                );

                if (res.stdout) {
                    appendLog?.(res.stdout.trim());
                }
                if (res.stderr) {
                    const label = res.binary ? res.binary.toUpperCase() : 'ERR';
                    appendLog?.(
                        res.stderr
                            .trim()
                            .split('\n')
                            .map((l: string) => `[${label}] ${l}`)
                            .join('\n'),
                    );
                }
                return res;
            } catch (e: unknown) {
                // Synthesise a `TerminalCommandResult`-shaped envelope so
                // callers that inspect `.success` / `.stderr` still work.
                const message = appErrorMessage(e);
                appendLog?.(t('logs.commandFailed', { error: message }));
                return {
                    success: false,
                    binary: '',
                    stdout: '',
                    stderr: message,
                };
            }
        },
        [tauri, t, appendLog],
    );

    /**
     * Clear the camera cache. The aggregator calls this when the active
     * device changes, since the new device is unlikely to expose the
     * same camera set.
     */
    const clearDetectedCameras = useCallback(() => setDetectedCameras([]), []);

    return {
        config,
        setConfig,
        detectedCameras,
        clearDetectedCameras,
        listScrcpyOptions,
        pushFile,
        installApk,
        runTerminalCommand,
    };
}
