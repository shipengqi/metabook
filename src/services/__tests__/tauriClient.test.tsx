/**
 * Tests for the {@link TauriClient} seam.
 *
 * What we check:
 * 1. `FakeTauriClient` returns sane defaults for every method (contract
 *    test — protects against forgetting a method when the interface grows).
 * 2. Per-method overrides work as advertised.
 * 3. `useTauriClient` returns whatever the provider supplies, and falls
 *    back to the real singleton when unwrapped.
 * 4. `RealTauriClient` delegates each method to `invoke(...)` with the
 *    correct command name and argument shape. The `invoke` module is
 *    mocked; we assert on the recorded calls.
 *
 * We do NOT check that every command name still exists in the Rust handler
 * table — that's `command_surface.rs`'s job. This test protects the
 * frontend translation layer.
 */
import React from 'react';
import { renderHook } from '@testing-library/react';
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { FakeTauriClient } from '../tauriClient.fake';
import { TauriClientProvider, useTauriClient } from '../TauriClientContext';

// ── Hoisted mock so `RealTauriClient` sees our stub instead of the real
//    `@tauri-apps/api/core#invoke`. Must be at the very top of the module.
const invokeMock = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({
    invoke: invokeMock,
}));

// Deferred import so the mock is in place before RealTauriClient's file
// binds `invoke`.
async function loadReal() {
    const mod = await import('../tauriClient.real');
    return mod;
}

describe('FakeTauriClient defaults', () => {
    const client = new FakeTauriClient();

    it('returns a valid version string', async () => {
        await expect(client.getAppVersion()).resolves.toMatch(/fake/i);
    });

    it('returns success for adb operations', async () => {
        await expect(client.adbConnect('1.2.3.4:5555')).resolves.toEqual({
            success: true,
            message: '',
        });
        await expect(client.adbDisconnect('1.2.3.4:5555')).resolves.toEqual({
            success: true,
            message: '',
        });
    });

    it('reports an empty device list by default', async () => {
        await expect(client.getDevices()).resolves.toEqual({
            devices: [],
            offline_devices: [],
        });
    });

    it('returns a per-device success row for batch operations', async () => {
        await expect(client.batchInstallApk(['a', 'b'], '/tmp/x.apk')).resolves.toEqual([
            { device: 'a', success: true },
            { device: 'b', success: true },
        ]);
    });

    it('permits per-method overrides on an instance', async () => {
        const c = new FakeTauriClient();
        c.getDevices = vi.fn().mockResolvedValue({
            devices: ['emulator-5554'],
            offline_devices: [],
        });
        await expect(c.getDevices()).resolves.toEqual({
            devices: ['emulator-5554'],
            offline_devices: [],
        });
    });

    it('resolves silently for void commands', async () => {
        await expect(client.closeSplashscreen()).resolves.toBeUndefined();
        await expect(client.sendTouch('a', 0, 0)).resolves.toBeUndefined();
        await expect(client.stopMirrorStream('a')).resolves.toBeUndefined();
    });
});

describe('useTauriClient hook', () => {
    it('returns the provider value when wrapped', () => {
        const fake = new FakeTauriClient();
        const wrapper = ({ children }: { children: React.ReactNode }) => (
            <TauriClientProvider value={fake}>{children}</TauriClientProvider>
        );
        const { result } = renderHook(() => useTauriClient(), { wrapper });
        expect(result.current).toBe(fake);
    });

    it('falls back to the default singleton outside the provider', async () => {
        const { result } = renderHook(() => useTauriClient());
        // Sanity: must be some TauriClient shape — spot-check with a
        // representative method. We assert only on shape, not on identity,
        // because the fallback is the RealTauriClient which we do not want
        // to construct against a live Tauri here.
        expect(typeof result.current.getDevices).toBe('function');
        expect(typeof result.current.startMirrorStream).toBe('function');
    });
});

describe('RealTauriClient forwards to invoke()', () => {
    beforeEach(() => {
        invokeMock.mockReset();
        invokeMock.mockResolvedValue(undefined);
    });

    it('translates getDevices into invoke("get_devices", { customPath })', async () => {
        invokeMock.mockResolvedValueOnce({ devices: ['x'], offline_devices: [] });
        const { RealTauriClient } = await loadReal();
        const client = new RealTauriClient();
        await client.getDevices('/opt/scrcpy');
        expect(invokeMock).toHaveBeenCalledWith('get_devices', {
            customPath: '/opt/scrcpy',
        });
    });

    it('preserves the exact argument shape of adbPair', async () => {
        invokeMock.mockResolvedValueOnce({ success: true, message: '' });
        const { RealTauriClient } = await loadReal();
        const client = new RealTauriClient();
        await client.adbPair('1.2.3.4:5555', '123456');
        expect(invokeMock).toHaveBeenCalledWith('adb_pair', {
            ip: '1.2.3.4:5555',
            code: '123456',
            customPath: undefined,
        });
    });

    it('forwards startMirrorStream args including the channel object', async () => {
        invokeMock.mockResolvedValueOnce([720, 1280]);
        const { RealTauriClient } = await loadReal();
        const client = new RealTauriClient();
        const fakeChannel = { onmessage: null };
        await client.startMirrorStream('emu', { maxSize: 720 }, fakeChannel);
        expect(invokeMock).toHaveBeenCalledWith('start_mirror_stream', {
            device: 'emu',
            config: { maxSize: 720 },
            onFrame: fakeChannel,
        });
    });

    it('leaves customPath undefined when the caller omits it', async () => {
        invokeMock.mockResolvedValueOnce({ found: true, message: '' });
        const { RealTauriClient } = await loadReal();
        const client = new RealTauriClient();
        await client.checkScrcpy();
        expect(invokeMock).toHaveBeenCalledWith('check_scrcpy', { customPath: undefined });
    });

    it('forwards batchInstallApk with the exact device list', async () => {
        invokeMock.mockResolvedValueOnce([{ device: 'a', success: true }]);
        const { RealTauriClient } = await loadReal();
        const client = new RealTauriClient();
        await client.batchInstallApk(['a'], '/tmp/x.apk', '/opt/scrcpy');
        expect(invokeMock).toHaveBeenCalledWith('batch_install_apk', {
            devices: ['a'],
            filePath: '/tmp/x.apk',
            customPath: '/opt/scrcpy',
        });
    });
});


describe('API key IPC contract and fake secrecy', () => {
    it('invokes the five commands with only the contracted arguments', async () => {
        invokeMock.mockReset(); invokeMock.mockResolvedValue(undefined);
        const { RealTauriClient } = await loadReal(); const client = new RealTauriClient();
        await client.getApiKeyStatus(); expect(invokeMock).toHaveBeenLastCalledWith('get_api_key_status');
        await client.validateApiKey(); expect(invokeMock).toHaveBeenLastCalledWith('validate_api_key');
        await client.deleteApiKey(); expect(invokeMock).toHaveBeenLastCalledWith('delete_api_key');
        const candidate = 'disposable-unit-candidate';
        await client.validateApiKeyCandidate(candidate);
        const [candidateCommand, candidateArgs] = invokeMock.mock.calls[invokeMock.mock.calls.length - 1];
        expect(candidateCommand).toBe('validate_api_key_candidate'); expect(Object.keys(candidateArgs)).toEqual(['apiKey']);
        expect(candidateArgs.apiKey === candidate).toBe(true);
        await client.setApiKey(candidate);
        const [command, args] = invokeMock.mock.calls[invokeMock.mock.calls.length - 1];
        expect(command).toBe('set_api_key'); expect(Object.keys(args)).toEqual(['apiKey']);
        expect(args.apiKey === candidate).toBe(true); invokeMock.mockClear();
    });
    it('fake stores metadata only and deletes idempotently', async () => {
        const client = new FakeTauriClient(), candidate = 'disposable-unit-candidate';
        expect((await client.validateApiKeyCandidate(candidate)).valid).toBe(true);
        expect(JSON.stringify(client).includes(candidate)).toBe(false);
        expect((await client.validateApiKey()).message).toBe('not_configured');
        const saved = await client.setApiKey(candidate); expect(saved.saved).toBe(true);
        expect(JSON.stringify(client).includes(candidate)).toBe(false);
        expect(JSON.stringify(saved).includes(candidate)).toBe(false);
        expect((await client.validateApiKey()).valid).toBe(true);
        await client.deleteApiKey(); expect((await client.deleteApiKey()).configured).toBe(false);
    });
    it.each(['', 'internal space', 'line\nbreak', '密钥', 'a'.repeat(4097)])('fake rejects malformed candidates safely', async candidate => {
        // Avoid parameterized titles or snapshots containing the candidate.
        const client = new FakeTauriClient();
        await expect(client.setApiKey(candidate)).rejects.toEqual({ kind: 'invalidConfig', message: 'api_key_format_invalid' });
        await expect(client.validateApiKeyCandidate(candidate)).rejects.toEqual({ kind: 'invalidConfig', message: 'api_key_format_invalid' });
        expect((await client.getApiKeyStatus()).configured).toBe(false);
    });
});
