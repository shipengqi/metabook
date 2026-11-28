/**
 * `useMirrorHealth` — single source of truth for mirror-stream failures.
 *
 * `DeviceStream` owns the actual stream lifecycle, but its failure state is
 * local to each card. This hook lifts just enough of that state so a list
 * level control (toolbar) can retry failed mirrors without restarting the
 * healthy ones. It deliberately knows nothing about ADB device discovery.
 */
import { useCallback, useMemo, useRef, useState } from 'react';
import type { MirrorFailure } from '../types/multiDevice';

export interface MirrorHealth {
    /** Devices with a currently reported mirror failure, in list order. */
    failedDevices: string[];
    failedCount: number;
    /** Retry generation for a serial; bumping it restarts that stream. */
    getRetryTick: (serial: string) => number;
    /** Called by DeviceCard when a stream fails or recovers. */
    reportError: (serial: string, error: MirrorFailure | null) => void;
    /** Retry one device. */
    retry: (serial: string) => void;
    /** Retry every failed device that is still in the current device list. */
    retryAll: () => void;
}

export function useMirrorHealth(devices: string[]): MirrorHealth {
    const [failures, setFailures] = useState<Record<string, MirrorFailure>>({});
    const [retryTicks, setRetryTicks] = useState<Record<string, number>>({});

    // Refs let the stable callbacks below read the latest values without
    // being recreated on every render (which would defeat useCallback in
    // consumers and could retrigger DeviceStream effects).
    const devicesRef = useRef(devices);
    devicesRef.current = devices;
    const failuresRef = useRef(failures);
    failuresRef.current = failures;

    const reportError = useCallback((serial: string, error: MirrorFailure | null) => {
        setFailures((prev) => {
            const current = prev[serial];
            if (error === null) {
                if (!current) return prev;
                const next = { ...prev };
                delete next[serial];
                return next;
            }
            // Ignore duplicate reports so a re-render never causes a loop.
            if (current && current.kind === error.kind && current.message === error.message) {
                return prev;
            }
            return { ...prev, [serial]: error };
        });
    }, []);

    const bumpRetries = useCallback((serials: string[]) => {
        if (serials.length === 0) return;
        setRetryTicks((prev) => {
            const next = { ...prev };
            for (const serial of serials) next[serial] = (next[serial] ?? 0) + 1;
            return next;
        });
        // Clear immediately so the toolbar can't be double-clicked while
        // the streams are restarting. DeviceStream reports recovery anyway.
        setFailures((prev) => {
            const next = { ...prev };
            for (const serial of serials) delete next[serial];
            return next;
        });
    }, []);

    const retry = useCallback((serial: string) => bumpRetries([serial]), [bumpRetries]);

    const retryAll = useCallback(() => {
        const valid = new Set(devicesRef.current);
        bumpRetries(Object.keys(failuresRef.current).filter((serial) => valid.has(serial)));
    }, [bumpRetries]);

    const failedDevices = useMemo(
        () => devices.filter((serial) => Boolean(failures[serial])),
        [devices, failures],
    );

    const getRetryTick = useCallback(
        (serial: string) => retryTicks[serial] ?? 0,
        [retryTicks],
    );

    return {
        failedDevices,
        failedCount: failedDevices.length,
        getRetryTick,
        reportError,
        retry,
        retryAll,
    };
}
