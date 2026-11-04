/**
 * `useBinaryStatus` — scrcpy binary presence, render-driver detection,
 * onboarding state, and the default recording directory.
 *
 * # No runtime download
 *
 * Release builds bundle scrcpy at CI time (`npm run prepare-binaries`,
 * pinned by `config.scrcpy_version` in package.json). There is
 * deliberately NO runtime download path here: scrcpy's wire protocol
 * is internal and version-locked, so pulling an arbitrary upstream
 * release would make our client-side protocol implementation (and the
 * client-version argv) disagree with the server and break mirroring.
 * When the binary is missing, the user points Metabook at a local
 * folder via the Header / Onboarding "Select Folder" control instead.
 *
 * # What it owns
 *
 * - Whether a working `scrcpy` executable exists at the resolved path
 *   (`scrcpyStatus`).
 * - Render-driver detection (parsed out of `scrcpy --help`).
 * - The onboarding modal that fires when no scrcpy is found.
 * - The default Tauri `Videos` directory string used for recording paths.
 */
import { useCallback, useEffect, useState } from 'react';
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

export function useBinaryStatus() {
    const { t } = useI18n();
    const tauri = useTauriClient();

    const [scrcpyStatus, setScrcpyStatus] = useState<{ found: boolean; message: string }>({
        found: false,
        message: t('common.loading'),
    });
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
                // `checkScrcpy` never rejects on the Rust side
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

    const completeOnboarding = useCallback(() => {
        localStorage.setItem('scrcpy_onboarding_done', 'true');
        setIsOnboardingOpen(false);
    }, []);

    return {
        scrcpyStatus,
        renderDriverSupport,
        defaultRecordPath,
        isOnboardingOpen,
        setIsOnboardingOpen,
        completeOnboarding,
        checkScrcpy,
    };
}
