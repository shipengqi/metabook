// State-machine tests for the `stopping` / `script-stopped` handshake.
//
// The old hook set `status: 'stopped'` unconditionally after
// `stop_script`, so a backend that failed to cancel still looked
// successful. The hook now waits for a terminal confirmation event and
// has a deliberately *non-success* timeout fallback. These tests pin all
// five transitions without a Tauri runtime.

import { type ReactNode } from 'react';
import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

type Handler = (event: { payload: unknown }) => void;

const { handlers } = vi.hoisted(() => ({
    handlers: new Map<string, (event: { payload: unknown }) => void>(),
}));

vi.mock('@tauri-apps/api/event', () => ({
    listen: vi.fn((name: string, cb: Handler) => {
        handlers.set(name, cb);
        return Promise.resolve(() => { handlers.delete(name); });
    }),
}));

import { useScriptEngine, STOP_CONFIRM_TIMEOUT_MS } from '../useScriptEngine';
import { FakeTauriClient } from '../../services/tauriClient.fake';
import { TauriClientProvider } from '../../services/TauriClientContext';

function emit(name: string, payload: unknown): void {
    const handler = handlers.get(name);
    if (!handler) throw new Error(`no listener registered for ${name}`);
    act(() => { handler({ payload }); });
}

function setup() {
    const client = new FakeTauriClient();
    client.listScripts = vi.fn().mockResolvedValue(['sleep.rhai']);
    client.runScript = vi.fn().mockResolvedValue('run-1');
    client.stopScript = vi.fn().mockResolvedValue(undefined);
    const wrapper = ({ children }: { children: ReactNode }) => (
        <TauriClientProvider value={client}>{children}</TauriClientProvider>
    );
    const view = renderHook(() => useScriptEngine({ scriptsDir: '/scripts' }), { wrapper });
    act(() => { view.result.current.setSelectedScript('sleep.rhai'); });
    return { client, ...view };
}

async function startRun(result: { current: ReturnType<typeof useScriptEngine> }): Promise<void> {
    await act(async () => { await result.current.runScript(['dev-1']); });
    expect(result.current.currentRun?.status).toBe('running');
}

beforeEach(() => { handlers.clear(); });
afterEach(() => { handlers.clear(); vi.useRealTimers(); });

describe('script stop confirmation handshake', () => {
    it('clicking Stop enters stopping and calls the backend with the run id', async () => {
        const { result, client } = setup();
        await startRun(result);

        await act(async () => { await result.current.stopScript(); });

        expect(client.stopScript).toHaveBeenCalledWith('run-1');
        expect(result.current.currentRun?.status).toBe('stopping');
    });

    it('a matching script-stopped event moves stopping to stopped', async () => {
        const { result } = setup();
        await startRun(result);
        await act(async () => { await result.current.stopScript(); });

        emit('script-stopped', { id: 'run-1' });

        expect(result.current.currentRun?.status).toBe('stopped');
    });

    it('a confirmation for another run id is ignored', async () => {
        const { result } = setup();
        await startRun(result);
        await act(async () => { await result.current.stopScript(); });

        emit('script-stopped', { id: 'some-other-run' });

        expect(result.current.currentRun?.status).toBe('stopping');
    });

    it('the fuse keeps stopping and warns, never claiming success', async () => {
        vi.useFakeTimers();
        const { result } = setup();
        await startRun(result);
        await act(async () => { await result.current.stopScript(); });

        await act(async () => { vi.advanceTimersByTime(STOP_CONFIRM_TIMEOUT_MS); });

        expect(result.current.currentRun?.status).toBe('stopping');
        expect(
            result.current.currentRun?.logs.some(line => line.line.includes('No stop confirmation'))
        ).toBe(true);
    });

    it('natural completion also settles a running run', async () => {
        const { result } = setup();
        await startRun(result);

        emit('script-stopped', { id: 'run-1' });

        expect(result.current.currentRun?.status).toBe('stopped');
    });
});
