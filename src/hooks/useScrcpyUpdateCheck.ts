/**
 * `useScrcpyUpdateCheck` — on scrcpy-found, quietly ask the Rust side
 * whether a newer scrcpy release is available. If so, pop an alert
 * offering to download it (which clears the custom path, if any, and
 * triggers the built-in auto-installer).
 *
 * Extracted from `App.tsx` because the update flow spans four moving
 * pieces (binary probe result → path change → alert dialog → download
 * hook) and hides an important invariant: we must never re-check
 * during an active download, and we must reset the "checked" flag once
 * the binary becomes not-found (so a later reinstall gets re-checked).
 */
import { useEffect, useState } from 'react';
import { useI18n } from '../i18n';
import { useTauriClient } from '../services/TauriClientContext';
import { useAlert } from './useAlert';
import type { ScrcpyConfig } from './useScrcpyConfig';

interface UseScrcpyUpdateCheckOptions {
    scrcpyFound: boolean;
    scrcpyPath: string | undefined;
    isDownloading: boolean;
    setConfig: (updater: (prev: ScrcpyConfig) => ScrcpyConfig) => void;
    downloadScrcpy: () => void | Promise<unknown>;
}

export function useScrcpyUpdateCheck({
    scrcpyFound,
    scrcpyPath,
    isDownloading,
    setConfig,
    downloadScrcpy,
}: UseScrcpyUpdateCheckOptions) {
    const { t } = useI18n();
    const tauri = useTauriClient();
    const { show } = useAlert();

    const [lastCheckedPath, setLastCheckedPath] = useState<string | undefined>(undefined);
    const [hasCheckedUpdate, setHasCheckedUpdate] = useState(false);

    useEffect(() => {
        if (scrcpyFound && (!hasCheckedUpdate || scrcpyPath !== lastCheckedPath) && !isDownloading) {
            setHasCheckedUpdate(true);
            setLastCheckedPath(scrcpyPath);
            (async () => {
                try {
                    const updateRes = await tauri.checkScrcpyUpdate(scrcpyPath);
                    if (updateRes?.update_available) {
                        show({
                            title: t('alerts.updateAvailableTitle'),
                            message: t('alerts.updateAvailableMessage', {
                                local: updateRes.local_version || 'unknown',
                                latest: updateRes.latest_version || 'unknown',
                            }),
                            kind: 'info',
                            actionLabel: t('alerts.updateBtn'),
                            onAction: async () => {
                                if (scrcpyPath) setConfig((prev) => ({ ...prev, scrcpyPath: undefined }));
                                await downloadScrcpy();
                            },
                            showCancel: true,
                            cancelLabel: t('alerts.cancelBtn'),
                        });
                    }
                } catch (e) {
                    console.error('Failed to check for scrcpy updates:', e);
                }
            })();
        } else if (!scrcpyFound) {
            setHasCheckedUpdate(false);
        }
    }, [scrcpyFound, scrcpyPath, isDownloading, hasCheckedUpdate, lastCheckedPath, t, tauri, show, setConfig, downloadScrcpy]);
}
