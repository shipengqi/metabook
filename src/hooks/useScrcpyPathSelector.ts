/**
 * `useScrcpyPathSelector` — hooks up the "Set path" / "Reset path"
 * buttons in the header to a native folder-picker dialog.
 *
 * # Behaviour
 *
 * - **Set**: opens Tauri's native folder picker (via
 *   `@tauri-apps/plugin-dialog`) at the current scrcpy directory (or the
 *   Tauri-resolved default bin dir if none is set). On selection,
 *   persists the choice into `ScrcpyConfig.scrcpyPath` and re-probes
 *   scrcpy.
 * - **Reset**: clears `scrcpyPath` and re-probes with the default path.
 *
 * # Contract with the caller
 *
 * The hook doesn't own scrcpy config — it takes the setters it needs
 * as parameters. Keeps the coupling explicit and makes the hook
 * testable in isolation.
 */
import { useCallback } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { useI18n } from '../i18n';
import { useTauriClient } from '../services/TauriClientContext';
import type { ScrcpyConfig } from './useScrcpyConfig';

interface UseScrcpyPathSelectorOptions {
    config: ScrcpyConfig;
    setConfig: (updater: (prev: ScrcpyConfig) => ScrcpyConfig) => void;
    /** Called after a successful set/reset to trigger a fresh probe. */
    checkScrcpy: (path?: string) => void | Promise<unknown>;
    /** Optional log sink for user-visible feedback. */
    appendLog?: (msg: string) => void;
}

/**
 * Delay before the caller re-probes scrcpy. Mirrors the pre-split
 * behaviour of `App.tsx` — gives React one commit to settle the new
 * config before the async probe reads it.
 */
const RECHECK_DELAY_MS = 100;

export function useScrcpyPathSelector({
    config,
    setConfig,
    checkScrcpy,
    appendLog,
}: UseScrcpyPathSelectorOptions) {
    const { t } = useI18n();
    const tauri = useTauriClient();

    const setPath = useCallback(async () => {
        try {
            let startPath = config.scrcpyPath;
            if (!startPath) {
                startPath = await tauri.getScrcpyBinDir().catch(() => '');
            }
            const selected = await open({
                directory: true,
                multiple: false,
                defaultPath: startPath || undefined,
            });
            if (selected && typeof selected === 'string') {
                setConfig((prev) => ({ ...prev, scrcpyPath: selected }));
                appendLog?.(t('logs.customScrcpyPathSet', { path: selected }));
                setTimeout(() => checkScrcpy(selected), RECHECK_DELAY_MS);
            }
        } catch (e) {
            console.error(e);
        }
    }, [config.scrcpyPath, setConfig, appendLog, t, tauri, checkScrcpy]);

    const resetPath = useCallback(() => {
        setConfig((prev) => ({ ...prev, scrcpyPath: undefined }));
        appendLog?.(t('logs.customScrcpyPathCleared'));
        setTimeout(() => checkScrcpy(undefined), RECHECK_DELAY_MS);
    }, [setConfig, appendLog, t, checkScrcpy]);

    return { setPath, resetPath };
}
