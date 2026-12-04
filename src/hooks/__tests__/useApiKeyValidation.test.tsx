import { type ReactNode } from 'react';
import { act, renderHook, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { useApiKeyValidation, isApiKeyValid } from '../useApiKeyValidation';
import { FakeTauriClient } from '../../services/tauriClient.fake';
import { TauriClientProvider } from '../../services/TauriClientContext';
import { deferred, emptyState, validState } from '../../test/apiKey';
import type { ApiKeyStatus, SetApiKeyResult } from '../../services/tauriClient';
function setup(client = new FakeTauriClient(), strict = false) {
    const logs: string[] = [];
    const wrapper = ({ children }: { children: ReactNode }) => <TauriClientProvider value={client}>{children}</TauriClientProvider>;
    return { logs, ...renderHook(() => useApiKeyValidation(line => logs.push(line)), { wrapper, reactStrictMode: strict }) };
}
afterEach(() => vi.useRealTimers());
describe('API key metadata owner', () => {
    it('starts unconfigured with zero validation requests', async () => {
        const client = new FakeTauriClient(); client.validateApiKey = vi.fn();
        const { result } = setup(client); await waitFor(() => expect(result.current.busy).toBe(false));
        expect(result.current.apiKeyValid).toBe(false); expect(client.validateApiKey).not.toHaveBeenCalled();
    });
    it('validates configured keys on startup; save and delete immediately change the gate', async () => {
        const client = new FakeTauriClient(); await client.setApiKey('unit-disposable');
        const original = client.validateApiKey.bind(client); client.validateApiKey = vi.fn(original);
        const { result } = setup(client); await waitFor(() => expect(result.current.apiKeyValid).toBe(true));
        expect(client.validateApiKey).toHaveBeenCalledWith();
        await act(async () => { await result.current.remove(); }); expect(result.current.apiKeyValid).toBe(false);
        await act(async () => { await result.current.save('unit-disposable'); }); expect(result.current.apiKeyValid).toBe(true);
    });
    it.each(['invalid_key','rate_limited','service_unavailable','unexpected_status'])('preserves valid state after candidate %s', async message => {
        const client = new FakeTauriClient(); await client.setApiKey('unit-disposable');
        const { result } = setup(client); await waitFor(() => expect(result.current.apiKeyValid).toBe(true));
        const previous = result.current.state;
        client.setApiKey = async () => ({ saved: false, validation: { valid: false, status: 401, message }, state: previous! });
        await act(async () => { await result.current.save('candidate-disposable'); });
        expect(result.current.apiKeyValid).toBe(true); expect(result.current.state).toEqual(previous); expect(result.current.candidateError).not.toBeNull();
    });
    it.each(['credential_store_write_failed','api_key_network_unavailable','api_key_endpoint_not_configured','untrusted'])('safely handles candidate rejection %s', async message => {
        const client = new FakeTauriClient(); await client.setApiKey('unit-disposable');
        const { result, logs } = setup(client); await waitFor(() => expect(result.current.apiKeyValid).toBe(true));
        client.setApiKey = async () => { throw { kind: 'io', message }; };
        await act(async () => { await result.current.save('candidate-disposable'); });
        expect(result.current.apiKeyValid).toBe(true); expect(logs.join()).not.toContain(message);
    });
    it('validates a candidate without storing it or changing the gate', async () => {
        const client = new FakeTauriClient(), candidate = 'candidate-disposable';
        const check = client.validateApiKeyCandidate.bind(client); client.validateApiKeyCandidate = vi.fn(check);
        const { result } = setup(client); await waitFor(() => expect(result.current.busy).toBe(false));
        await act(async () => { expect(await result.current.validateCandidate(candidate)).toEqual({ ok: true }); });
        expect(client.validateApiKeyCandidate).toHaveBeenCalledWith(candidate);
        expect(result.current.apiKeyValid).toBe(false);
        expect((await client.getApiKeyStatus()).configured).toBe(false);
        expect(JSON.stringify(client).includes(candidate)).toBe(false);
    });
    it('maps candidate validation failures to safe feedback without revoking trust', async () => {
        const client = new FakeTauriClient(); await client.setApiKey('unit-disposable');
        const { result } = setup(client); await waitFor(() => expect(result.current.apiKeyValid).toBe(true));
        const previous = result.current.state;
        client.validateApiKeyCandidate = async () => ({ valid: false, status: 401, message: 'invalid_key' });
        await act(async () => { expect(await result.current.validateCandidate('candidate-disposable')).toEqual({ ok: false, error: 'invalid' }); });
        expect(result.current.apiKeyValid).toBe(true); expect(result.current.state).toEqual(previous);
    });
    it('revokes current trust on 401 and restores it on retry', async () => {
        const client = new FakeTauriClient(); await client.setApiKey('unit-disposable');
        const { result } = setup(client); await waitFor(() => expect(result.current.apiKeyValid).toBe(true));
        const validate = client.validateApiKey.bind(client), get = client.getApiKeyStatus.bind(client);
        client.validateApiKey = async () => ({ valid: false, status: 401, message: 'invalid_key' });
        client.getApiKeyStatus = async () => ({ ...await get(), validation: 'invalid' });
        await act(async () => { await result.current.retry(); }); expect(result.current.apiKeyValid).toBe(false);
        client.validateApiKey = validate; client.getApiKeyStatus = get;
        await act(async () => { await result.current.retry(); }); expect(result.current.apiKeyValid).toBe(true);
    });
    it('distinguishes startup storage failure and supports retry', async () => {
        const client = new FakeTauriClient(), get = client.getApiKeyStatus.bind(client);
        client.getApiKeyStatus = async () => { throw { kind: 'io', message: 'credential_store_unavailable' }; };
        const { result } = setup(client); await waitFor(() => expect(result.current.busy).toBe(false));
        expect(result.current.state).toBeNull(); expect(result.current.error).toBe('storage');
        client.getApiKeyStatus = get; await act(async () => { await result.current.retry(); }); expect(result.current.error).toBeNull();
    });
    it('preserves gate on delete failure and supports idempotent deletion', async () => {
        const client = new FakeTauriClient(); await client.setApiKey('unit-disposable');
        const { result } = setup(client); await waitFor(() => expect(result.current.apiKeyValid).toBe(true));
        const remove = client.deleteApiKey.bind(client);
        client.deleteApiKey = async () => { throw { kind: 'io', message: 'credential_store_delete_failed' }; };
        await act(async () => { await result.current.remove(); }); expect(result.current.apiKeyValid).toBe(true);
        client.deleteApiKey = remove;
        await act(async () => { await result.current.remove(); await result.current.remove(); }); expect(result.current.apiKeyValid).toBe(false);
    });
    it('rejects duplicates and revalidation while saving', async () => {
        const pending = deferred<SetApiKeyResult>(), client = new FakeTauriClient(); let submissions = 0;
        client.setApiKey = async () => { submissions++; return pending.promise; };
        const { result } = setup(client); await waitFor(() => expect(result.current.busy).toBe(false));
        let first!: Promise<boolean>; act(() => { first = result.current.save('unit-disposable'); });
        await act(async () => { expect(await result.current.save('second-disposable')).toBe(false); expect(await result.current.retry()).toBe(false); });
        await act(async () => { pending.resolve({ saved: true, validation: { valid: true, status: 204, message: 'valid' }, state: validState() }); await first; });
        expect(submissions).toBe(1); expect(result.current.apiKeyValid).toBe(true);
    });
    it('ignores responses after unmount and removes listeners', async () => {
        const pending = deferred<ApiKeyStatus>(), client = new FakeTauriClient(); client.getApiKeyStatus = vi.fn(() => pending.promise);
        const { unmount, logs } = setup(client); unmount(); await act(async () => { pending.resolve(emptyState); });
        window.dispatchEvent(new Event('focus')); expect(client.getApiKeyStatus).toHaveBeenCalledTimes(1); expect(logs).toEqual([]);
    });
    it('ignores stale StrictMode startup responses', async () => {
        const pending = deferred<ApiKeyStatus>(), client = new FakeTauriClient(); let reads = 0;
        client.getApiKeyStatus = async () => ++reads === 1 ? pending.promise : emptyState;
        const { result } = setup(client, true); await waitFor(() => expect(result.current.busy).toBe(false));
        await act(async () => { pending.resolve(validState()); }); expect(result.current.state).toEqual(emptyState);
    });
    it('expires metadata and throttles focus revalidation', async () => {
        vi.useFakeTimers(); const client = new FakeTauriClient(); await client.setApiKey('unit-disposable');
        const validate = client.validateApiKey.bind(client); client.validateApiKey = vi.fn(validate);
        const { result } = setup(client); await act(async () => {}); expect(result.current.apiKeyValid).toBe(true);
        act(() => window.dispatchEvent(new Event('focus'))); expect(client.validateApiKey).toHaveBeenCalledTimes(1);
        await act(async () => { await vi.advanceTimersByTimeAsync(30 * 60_000); window.dispatchEvent(new Event('focus')); }); expect(client.validateApiKey).toHaveBeenCalledTimes(2);
        expect(isApiKeyValid({ ...validState(), lastValidatedAt: new Date(Date.now() - 86_400_000).toISOString() })).toBe(false);
        expect(isApiKeyValid({ ...validState(), lastValidatedAt: 'invalid' })).toBe(false);
        await act(async () => { await vi.advanceTimersByTimeAsync(86_400_000); }); expect(client.validateApiKey).toHaveBeenCalledTimes(3);
    });
});

const HOUR = 3_600_000;
const DAY = 24 * HOUR;
async function setupExpiry() {
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-11-03T00:00:00Z'));
    const client = new FakeTauriClient();
    await client.setApiKey('unit-disposable');
    const validate = client.validateApiKey.bind(client);
    client.validateApiKey = vi.fn(validate);
    const hook = setup(client);
    await act(async () => {});
    expect(hook.result.current.apiKeyValid).toBe(true);
    expect(client.validateApiKey).toHaveBeenCalledTimes(1);
    return { client, ...hook };
}
describe('B1: committed key expiry scheduling', () => {
    it.each(['401', 'network', 'storage'])('revalidates at the original deadline after a failed candidate: %s', async failure => {
        const { client, result } = await setupExpiry();
        await act(async () => { await vi.advanceTimersByTimeAsync(23 * HOUR); });
        const original = await client.getApiKeyStatus();
        client.setApiKey = async () => {
            if (failure !== '401') throw { message: failure === 'network' ? 'api_key_network_unavailable' : 'credential_store_write_failed' };
            return { saved: false, validation: { valid: false, status: 401, message: 'invalid_key' }, state: original };
        };
        await act(async () => { await result.current.save('candidate-disposable'); });
        expect(result.current.apiKeyValid).toBe(true);
        await act(async () => { await vi.advanceTimersByTimeAsync(HOUR); });
        expect(client.validateApiKey).toHaveBeenCalledTimes(2);
        expect(result.current.apiKeyValid).toBe(true);
        await act(async () => { await vi.advanceTimersByTimeAsync(HOUR); });
        expect(client.validateApiKey).toHaveBeenCalledTimes(2);
    });
    it('revalidates at the original deadline after deletion fails', async () => {
        const { client, result } = await setupExpiry();
        await act(async () => { await vi.advanceTimersByTimeAsync(23 * HOUR); });
        client.deleteApiKey = async () => { throw { message: 'credential_store_delete_failed' }; };
        await act(async () => { await result.current.remove(); });
        expect(result.current.apiKeyValid).toBe(true);
        await act(async () => { await vi.advanceTimersByTimeAsync(HOUR); });
        expect(client.validateApiKey).toHaveBeenCalledTimes(2);
        expect(result.current.apiKeyValid).toBe(true);
    });
});

describe('B1: expiry overlapping serialized operations', () => {
    it.each(['401', 'network', 'storage'])('coalesces expiry while a candidate is pending, then revalidates after %s', async failure => {
        const { client, result, logs } = await setupExpiry();
        await act(async () => { await vi.advanceTimersByTimeAsync(23 * HOUR); });
        const original = await client.getApiKeyStatus();
        const pending = deferred<SetApiKeyResult>();
        let saves = 0;
        client.setApiKey = async () => { saves++; return pending.promise; };
        let submission!: Promise<boolean>;
        act(() => { submission = result.current.save('candidate-disposable'); });
        await act(async () => { await vi.advanceTimersByTimeAsync(2 * HOUR); });
        expect(result.current.apiKeyValid).toBe(false);
        expect(result.current.busy).toBe(true);
        expect(client.validateApiKey).toHaveBeenCalledTimes(1);
        await act(async () => {
            window.dispatchEvent(new Event('focus'));
            expect(await result.current.save('another-disposable')).toBe(false);
            expect(await result.current.retry()).toBe(false);
        });
        await act(async () => {
            if (failure === '401') pending.resolve({ saved: false, validation: { valid: false, status: 401, message: 'invalid_key' }, state: original });
            else pending.reject({ message: failure === 'network' ? 'api_key_network_unavailable' : 'credential_store_write_failed' });
            expect(await submission).toBe(false);
        });
        expect(saves).toBe(1);
        expect(client.validateApiKey).toHaveBeenCalledTimes(2);
        expect(result.current.apiKeyValid).toBe(true);
        expect(result.current.candidateError).not.toBeNull();
        expect(logs.join().includes('candidate-disposable')).toBe(false);
        expect(JSON.stringify(localStorage).includes('candidate-disposable')).toBe(false);
        await act(async () => { await vi.advanceTimersByTimeAsync(1); });
        expect(client.validateApiKey).toHaveBeenCalledTimes(2);
    });
    it('revalidates once when deletion fails after the key expires', async () => {
        const { client, result } = await setupExpiry();
        await act(async () => { await vi.advanceTimersByTimeAsync(23 * HOUR); });
        const pending = deferred<ApiKeyStatus>();
        client.deleteApiKey = async () => pending.promise;
        let deletion!: Promise<boolean>;
        act(() => { deletion = result.current.remove(); });
        await act(async () => { await vi.advanceTimersByTimeAsync(2 * HOUR); });
        expect(result.current.apiKeyValid).toBe(false);
        expect(client.validateApiKey).toHaveBeenCalledTimes(1);
        await act(async () => { pending.reject({ message: 'credential_store_delete_failed' }); expect(await deletion).toBe(false); });
        expect(client.validateApiKey).toHaveBeenCalledTimes(2);
        expect(result.current.apiKeyValid).toBe(true);
    });
    it('uses the replacement deadline and skips queued expiry after a successful save', async () => {
        const { client, result } = await setupExpiry();
        await act(async () => { await vi.advanceTimersByTimeAsync(23 * HOUR); });
        const persist = client.setApiKey.bind(client), pending = deferred<SetApiKeyResult>();
        client.setApiKey = async () => pending.promise;
        let submission!: Promise<boolean>;
        act(() => { submission = result.current.save('replacement-disposable'); });
        await act(async () => { await vi.advanceTimersByTimeAsync(2 * HOUR); });
        expect(result.current.apiKeyValid).toBe(false);
        await act(async () => { pending.resolve(await persist('replacement-disposable')); expect(await submission).toBe(true); });
        expect(result.current.apiKeyValid).toBe(true);
        expect(client.validateApiKey).toHaveBeenCalledTimes(1);
        await act(async () => { await vi.advanceTimersByTimeAsync(23 * HOUR); }); // Original 48h periodic tick.
        expect(client.validateApiKey).toHaveBeenCalledTimes(1);
        await act(async () => { await vi.advanceTimersByTimeAsync(HOUR); }); // Replacement's 49h deadline.
        expect(client.validateApiKey).toHaveBeenCalledTimes(2);
        expect(result.current.apiKeyValid).toBe(true);
    });
    it('skips queued expiry after successful deletion', async () => {
        const { client, result } = await setupExpiry();
        await act(async () => { await vi.advanceTimersByTimeAsync(23 * HOUR); });
        const remove = client.deleteApiKey.bind(client), pending = deferred<ApiKeyStatus>();
        client.deleteApiKey = async () => pending.promise;
        let deletion!: Promise<boolean>;
        act(() => { deletion = result.current.remove(); });
        await act(async () => { await vi.advanceTimersByTimeAsync(2 * HOUR); });
        await act(async () => { pending.resolve(await remove()); expect(await deletion).toBe(true); });
        expect(result.current.state?.configured).toBe(false);
        expect(result.current.apiKeyValid).toBe(false);
        await act(async () => { await vi.advanceTimersByTimeAsync(DAY); });
        expect(client.validateApiKey).toHaveBeenCalledTimes(1);
    });
    it('coalesces a current-key retry crossing expiry without an extra request', async () => {
        const { client, result } = await setupExpiry();
        await act(async () => { await vi.advanceTimersByTimeAsync(23 * HOUR); });
        const pending = deferred<Awaited<ReturnType<typeof client.validateApiKey>>>();
        vi.mocked(client.validateApiKey).mockImplementationOnce(async () => pending.promise);
        let attempt!: Promise<boolean>;
        act(() => { attempt = result.current.retry(); });
        await act(async () => { await vi.advanceTimersByTimeAsync(2 * HOUR); });
        expect(result.current.apiKeyValid).toBe(false);
        expect(client.validateApiKey).toHaveBeenCalledTimes(2);
        await act(async () => { pending.resolve(await FakeTauriClient.prototype.validateApiKey.call(client)); await attempt; });
        expect(client.validateApiKey).toHaveBeenCalledTimes(2);
        expect(result.current.apiKeyValid).toBe(true);
    });
    it('does not spin retries if the overlapping current-key attempt fails', async () => {
        const { client, result } = await setupExpiry();
        await act(async () => { await vi.advanceTimersByTimeAsync(23 * HOUR); });
        const pending = deferred<Awaited<ReturnType<typeof client.validateApiKey>>>();
        vi.mocked(client.validateApiKey).mockImplementationOnce(async () => pending.promise);
        let attempt!: Promise<boolean>;
        act(() => { attempt = result.current.retry(); });
        await act(async () => { await vi.advanceTimersByTimeAsync(2 * HOUR); });
        await act(async () => { pending.reject({ message: 'api_key_network_unavailable' }); await attempt; });
        expect(client.validateApiKey).toHaveBeenCalledTimes(2);
        expect(result.current.apiKeyValid).toBe(false);
        await act(async () => { await result.current.retry(); });
        expect(client.validateApiKey).toHaveBeenCalledTimes(3);
        expect(result.current.apiKeyValid).toBe(true);
    });
    it('drops a pending expiry notification on unmount', async () => {
        const { client, result, unmount } = await setupExpiry();
        await act(async () => { await vi.advanceTimersByTimeAsync(23 * HOUR); });
        const pending = deferred<SetApiKeyResult>();
        client.setApiKey = async () => pending.promise;
        let submission!: Promise<boolean>;
        act(() => { submission = result.current.save('candidate-disposable'); });
        await act(async () => { await vi.advanceTimersByTimeAsync(2 * HOUR); });
        unmount();
        await act(async () => { pending.reject({ message: 'invalid_key' }); await submission; });
        expect(client.validateApiKey).toHaveBeenCalledTimes(1);
    });
});
