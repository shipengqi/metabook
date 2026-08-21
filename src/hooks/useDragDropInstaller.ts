/**
 * `useDragDropInstaller` — dispatches OS drag-and-drop events into the
 * app's install/push pipeline.
 *
 * # Rule
 *
 * The dropped path's extension picks the operation:
 *
 * - `*.apk` → `installApk(targetDevice, path)`
 * - anything else → `pushFile(targetDevice, path)`   (→ `/sdcard/Download/`)
 *
 * # Target selection
 *
 * If any devices are currently selected (multi-device mode), the first
 * selected device receives the drop. Otherwise the first online device
 * is used. If neither exists, the drop is silently discarded — this
 * matches the pre-split behaviour of `App.tsx` and is intentional
 * (there's no useful action to take without a target device).
 */
import { useEffect } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';

interface UseDragDropInstallerOptions {
    selectedDevices: Set<string>;
    devices: string[];
    installApk: (device: string, path: string) => void | Promise<unknown>;
    pushFile: (device: string, path: string) => void | Promise<unknown>;
}

export function useDragDropInstaller({
    selectedDevices,
    devices,
    installApk,
    pushFile,
}: UseDragDropInstallerOptions) {
    useEffect(() => {
        const unlisten = getCurrentWindow().listen<{ paths: string[] }>('tauri://drag-drop', (event) => {
            const selected = [...selectedDevices];
            const target = selected[0] || devices[0];
            if (!target) return;
            const paths = event.payload.paths;
            if (paths?.length > 0) {
                paths.forEach((path) => {
                    const isApk = path.toLowerCase().endsWith('.apk');
                    if (isApk) installApk(target, path);
                    else pushFile(target, path);
                });
            }
        });
        return () => {
            unlisten.then((f) => f());
        };
        // Same deps as the pre-split `App.tsx` — `selectedDevices` and
        // `devices` control the target-picker; the install/push
        // functions are stable references.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [selectedDevices, devices]);
}
