/**
 * `useLogs` — bounded log buffer + `scrcpy-log` event subscription.
 *
 * # Behaviour
 *
 * - Holds a rolling window of the most recent lines (`MAX_LINES`, mirrors
 *   the pre-split behaviour of `useScrcpy` which kept the last 100).
 * - Subscribes to the Rust-side `scrcpy-log` event and appends every
 *   newline-split payload chunk into the buffer.
 * - Exposes `setLogs` and `appendLog` so other hooks (device registry,
 *   config, etc.) can push their own domain messages into the same
 *   buffer without needing their own transport.
 *
 * # What it does NOT own
 *
 * The `scrcpy-status` event. That one carries three unrelated concerns
 * (download progress, download completion, running-device toggles); it's
 * subscribed to by `useBinaryStatus` and `useDeviceRegistry` separately.
 * Tauri's `listen` allows multiple subscribers, so there's no conflict —
 * see the ADR (once written) for the rationale on splitting the event
 * consumers rather than routing through a shared hub.
 */
import { useCallback, useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';

/**
 * Rolling-window size. The pre-split `useScrcpy` used 100; keep that
 * so downstream `LogPanel` scroll behaviour matches exactly.
 */
export const MAX_LINES = 100;

/** Append `newLines` to `prev`, trimming to `MAX_LINES` from the tail. */
function pushBounded(prev: string[], newLines: string[]): string[] {
    // Concat-then-slice is cheaper than two spreads (matches the perf
    // optimisation from the pre-split `useScrcpy`).
    const merged = prev.concat(newLines);
    return merged.length > MAX_LINES ? merged.slice(merged.length - MAX_LINES) : merged;
}

export function useLogs() {
    const [logs, setLogs] = useState<string[]>([]);

    // Push-driven log ingestion from the Rust side.
    useEffect(() => {
        const unlisten = listen<string>('scrcpy-log', (event) => {
            const newLines = event.payload.split('\n');
            setLogs((prev) => pushBounded(prev, newLines));
        });
        return () => {
            unlisten.then((f) => f());
        };
    }, []);

    /** Append one or more lines from application code. */
    const appendLog = useCallback((line: string | string[]) => {
        setLogs((prev) => pushBounded(prev, Array.isArray(line) ? line : [line]));
    }, []);

    const clearLogs = useCallback(() => setLogs([]), []);

    return { logs, setLogs, appendLog, clearLogs };
}
