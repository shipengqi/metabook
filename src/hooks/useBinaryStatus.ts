/**
 * `useBinaryStatus` — scrcpy binary presence, download, and onboarding.
 *
 * # What it owns
 *
 * - Whether a working `scrcpy` executable exists at the resolved path
 *   (`scrcpyStatus`).
 * - Render-driver detection (parsed out of `scrcpy --help`).
 * - The scrcpy binary auto-download flow, including its progress
 *   (`isDownloading` / `downloadProgress` / `status`).
 * - The onboarding modal that fires when no scrcpy is found.
 * - The default Tauri `Videos` directory string used for recording paths.
 *
 * # Cross-hook coupling
 *
 * On a successful auto-download the caller passes `onDownloadComplete`
 * which lets `useDeviceRegistry.refreshDevices` re-scan under the new
 * scrcpy path. Kept as a callback rather than a hub or bus so that the
 * dependency direction is explicit and this hook can be tested with a
 * stub function.
 *
 * # scrcpy-status event
 *
 * Rust emits `scrcpy-status` for three unrelated things: download start,
 * download progress, download complete. (The fourth variant —
 * running-device toggles — is a `useDeviceRegistry` concern.) We
 * subscribe here and filter by payload shape.
 */
import { useCallback, useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { useI18n } from '../i18n';
import { useTauriClient } from '../services/TauriClientContext';
import { appErrorMessage } from '../services/appError';

export interface RenderDriverOption {
    id: string;
    label: string;
}

export interface RenderDriverSupport {
    hostOs: string;
    supportsRenderDriver: boolean;
    supportedDrivers: RenderDriverOption[];
}

const EMPTY_RENDER: RenderDriverSupport = {
    hostOs: 'unknown',
    supportsRenderDriver: false,
    supportedDrivers: [],
};

interface UseBinaryStatusOptions {
    /**
     * Fired after Rust reports `download-complete`. The registry hook
     * uses this to re-scan devices under the newly-installed scrcpy.
     * The passed string is the `data.message` payload (typically the new
     * scrcpy path).
     */
    onDownloadComplete?: (payload: string) => void;
    /** Sink for user-facing status lines (usually `useLogs.appendLog`). */
    appendLog?: (line: string) => void;
}

export function useBinaryStatus({ onDownloadComplete, appendLog }: UseBinaryStatusOptions = {}) {
    const { t } = useI18n();
    const tauri = useTauriClient();

    const [scrcpyStatus, setScrcpyStatus] = useState<{ found: boolean; message: string }>({
        found: false,
        message: t('common.loading'),
    });
    const [isDownloading, setIsDownloading] = useState(false);
    const [downloadProgress, setDownloadProgress] = useState(0);
    const [status, setStatus] = useState('');
    const [renderDriverSupport, setRenderDriverSupport] = useState<RenderDriverSupport>(EMPTY_RENDER);
    const [defaultRecordPath, setDefaultRecordPath] = useState('');
    const [isOnboardingOpen, setIsOnboardingOpen] = useState(false);

    /**
     * Probe the binary at the resolved path. When `customPath` is passed
     * explicitly as `undefined`, the resolver falls back to system PATH.
     * Returns `true` if the binary was found.
     */
    const checkScrcpy = useCallback(
        async (customPath?: string): Promise<boolean> => {
            try {
                const res = await tauri.checkScrcpy(customPath);
                setScrcpyStatus(res);

                if (res.found) {
                    try {
                        const renderRes = await tauri.getRenderDrivers(customPath);
                        setRenderDriverSupport({
                            hostOs: renderRes?.hostOs || 'unknown',
                            supportsRenderDriver: !!renderRes?.supportsRenderDriver,
                            supportedDrivers: (Array.isArray(renderRes?.supportedDrivers)
                                ? renderRes.supportedDrivers
                                : []) as unknown as RenderDriverOption[],
                        });
                    } catch {
                        setRenderDriverSupport(EMPTY_RENDER);
                    }
                } else {
                    setRenderDriverSupport(EMPTY_RENDER);
                    setIsOnboardingOpen(true);
                }

                return res.found;
            } catch (e: unknown) {
                // PR-18: `checkScrcpy` never rejects on the Rust side
                // ("binary not found" is Ok+found:false). This catch
                // remains as a defensive net for genuine IPC-layer
                // failures (Tauri host down, etc.).
                setScrcpyStatus({
                    found: false,
                    message: t('logs.genericError', { error: appErrorMessage(e) }),
                });
                return false;
            }
        },
        [tauri, t],
    );

    const downloadScrcpy = useCallback(async () => {
        try {
            setIsDownloading(true);
            await tauri.downloadScrcpy();
        } catch (e: unknown) {
            setIsDownloading(false);
            appendLog?.(t('logs.downloadError', { error: appErrorMessage(e) }));
        }
    }, [tauri, t, appendLog]);

    // Load the default Videos directory once at startup.
    useEffect(() => {
        (async () => {
            try {
                setDefaultRecordPath(await tauri.getVideosDir());
            } catch (e) {
                console.error('Failed to fetch videos dir', e);
            }
        })();
    }, [tauri]);

    // Subscribe to the download-progress side of `scrcpy-status`.
    // Running-device toggles are handled in useDeviceRegistry.
    useEffect(() => {
        const unlisten = listen<any>('scrcpy-status', (event) => {
            const data = event.payload;
            if (data?.type === 'downloading') {
                setIsDownloading(true);
                setStatus(data.message);
            } else if (data?.type === 'download-progress') {
                setDownloadProgress(data.percent);
            } else if (data?.type === 'download-complete') {
                setIsDownloading(false);
                setStatus(t('logs.downloadComplete'));
                onDownloadComplete?.(data.message);
                // Re-check binary status now that the new scrcpy is in place.
                checkScrcpy();
            }
        });
        return () => {
            unlisten.then((f) => f());
        };
    }, [t, onDownloadComplete, checkScrcpy]);

    const completeOnboarding = useCallback(() => {
        localStorage.setItem('scrcpy_onboarding_done', 'true');
        setIsOnboardingOpen(false);
    }, []);

    return {
        scrcpyStatus,
        isDownloading,
        downloadProgress,
        status,
        renderDriverSupport,
        defaultRecordPath,
        isOnboardingOpen,
        setIsOnboardingOpen,
        completeOnboarding,
        checkScrcpy,
        downloadScrcpy,
    };
}
