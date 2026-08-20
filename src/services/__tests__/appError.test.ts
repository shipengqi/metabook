/**
 * Tests for the {@link AppError} frontend mirror.
 *
 * The Rust side of the contract is locked by
 * `src-tauri/tests/error_wire.rs`; this file locks the frontend
 * consumer helpers. If a variant is renamed on the backend, both
 * tests should fail in the same PR — never one silently.
 */
import { describe, it, expect } from 'vitest';
import {
    appErrorMessage,
    isAppError,
    isAppErrorOfKind,
    type AppError,
} from '../appError';

describe('isAppError', () => {
    it('accepts a canonical {kind, message} object', () => {
        const e: AppError = { kind: 'adbCli', message: 'adb: no devices found' };
        expect(isAppError(e)).toBe(true);
    });

    it('accepts a numeric message (scrcpyStartTimeout carries a port)', () => {
        const e: AppError = { kind: 'scrcpyStartTimeout', message: 27183 };
        expect(isAppError(e)).toBe(true);
    });

    it('rejects a bare string (legacy stringly-typed error)', () => {
        expect(isAppError('adb: no devices found')).toBe(false);
    });

    it('rejects null / undefined', () => {
        expect(isAppError(null)).toBe(false);
        expect(isAppError(undefined)).toBe(false);
    });

    it('rejects a plain Error instance (message not on the wire shape)', () => {
        expect(isAppError(new Error('boom'))).toBe(false);
    });

    it('rejects an object with kind but no message', () => {
        expect(isAppError({ kind: 'io' })).toBe(false);
    });

    it('rejects an object with a non-string, non-number message', () => {
        expect(isAppError({ kind: 'io', message: { nested: true } })).toBe(false);
    });

    it('accepts an unknown kind string (forward-compatibility)', () => {
        // A future backend variant should NOT require a coordinated
        // frontend release just to be observable — see appError.ts.
        expect(isAppError({ kind: 'someFutureKind', message: 'x' })).toBe(true);
    });
});

describe('appErrorMessage', () => {
    it('extracts .message from an AppError', () => {
        expect(appErrorMessage({ kind: 'adbCli', message: 'no devices' })).toBe(
            'no devices',
        );
    });

    it('stringifies a numeric message (scrcpyStartTimeout port)', () => {
        expect(appErrorMessage({ kind: 'scrcpyStartTimeout', message: 27183 })).toBe(
            '27183',
        );
    });

    it('falls back to String(e) for non-AppError values', () => {
        expect(appErrorMessage('bare string')).toBe('bare string');
        expect(appErrorMessage(new Error('boom'))).toBe('Error: boom');
        expect(appErrorMessage(null)).toBe('null');
        expect(appErrorMessage(undefined)).toBe('undefined');
    });
});

describe('isAppErrorOfKind', () => {
    it('narrows to the matching kind', () => {
        const e: unknown = { kind: 'adbCli', message: 'no devices' };
        if (isAppErrorOfKind(e, 'adbCli')) {
            // Type-narrowed inside the block: `.message` is available.
            expect(e.message).toBe('no devices');
        } else {
            throw new Error('narrowing failed');
        }
    });

    it('returns false for a different kind', () => {
        const e: AppError = { kind: 'adbCli', message: 'x' };
        expect(isAppErrorOfKind(e, 'timeout')).toBe(false);
    });

    it('returns false for a non-AppError value', () => {
        expect(isAppErrorOfKind('bare string', 'adbCli')).toBe(false);
        expect(isAppErrorOfKind(null, 'adbCli')).toBe(false);
    });
});

/**
 * Regression: `useDeviceRegistry.ts` relies on `isAppErrorOfKind(e, 'timeout')`
 * to trigger its adb-connect retry. If someone renames the variant to
 * `'timedOut'` on the Rust side and forgets the frontend, this test
 * pins the exact string.
 */
describe('load-bearing kind strings', () => {
    it('recognises the adb-connect timeout kind used by useDeviceRegistry', () => {
        const e = { kind: 'timeout', message: 'adb connect timed out' };
        expect(isAppErrorOfKind(e, 'timeout')).toBe(true);
    });

    it('recognises the adbCli kind (business-failure discriminator)', () => {
        const e = { kind: 'adbCli', message: 'stderr snippet' };
        expect(isAppErrorOfKind(e, 'adbCli')).toBe(true);
    });

    it('recognises pathResolve and windowInit (PR-18 follow-up)', () => {
        expect(isAppErrorOfKind({ kind: 'pathResolve', message: 'video_dir' }, 'pathResolve')).toBe(true);
        expect(isAppErrorOfKind({ kind: 'windowInit', message: 'build failed' }, 'windowInit')).toBe(true);
    });
});
