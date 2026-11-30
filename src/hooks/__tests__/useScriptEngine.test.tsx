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

    it('the fuse restores an operable Stop button without claiming success', async () => {
        vi.useFakeTimers();
        const { result, client } = setup();
        await startRun(result);
        await act(async () => { await result.current.stopScript(); });
        expect(result.current.currentRun?.status).toBe('stopping');

        await act(async () => { vi.advanceTimersByTime(STOP_CONFIRM_TIMEOUT_MS); });

        // Must NOT be `stopped`: that would remount Run and allow a
        // concurrent second script on devices that may still be busy.
        expect(result.current.currentRun?.status).toBe('running');
        expect(
            result.current.currentRun?.logs.some(line => line.line.includes('No stop confirmation'))
        ).toBe(true);

        // Stop is clickable again and actually re-issues the cancel —
        // no app restart required.
        await act(async () => { await result.current.stopScript(); });
        expect(client.stopScript).toHaveBeenCalledTimes(2);
        expect(result.current.currentRun?.status).toBe('stopping');
        vi.clearAllTimers();
    });

    it('a late confirmation still settles a run that already hit the fuse', async () => {
        vi.useFakeTimers();
        const { result } = setup();
        await startRun(result);
        await act(async () => { await result.current.stopScript(); });
        await act(async () => { vi.advanceTimersByTime(STOP_CONFIRM_TIMEOUT_MS); });
        expect(result.current.currentRun?.status).toBe('running');

        emit('script-stopped', { id: 'run-1' });

        expect(result.current.currentRun?.status).toBe('stopped');
        vi.clearAllTimers();
    });

    it('natural completion also settles a running run', async () => {
        const { result } = setup();
        await startRun(result);

        emit('script-stopped', { id: 'run-1' });

        expect(result.current.currentRun?.status).toBe('stopped');
    });

    // Regression: runner.rs's per-run supervisor can emit the terminal
    // event ~100ms after `run_script` returns. On a slow WebView that
    // beats the IPC round-trip + React commit, so `currentRun` is still
    // null when the listener runs. Without buffering, the event is
    // dropped and the UI stays `running` forever — which is what made
    // the e2e Stop spec wedge in `stopping` on CI.
    it('buffers a terminal event that arrives before runScript resolves', async () => {
        const { result, client } = setup();
        let resolveRun: (id: string) => void = () => {};
        client.runScript = vi.fn(() => new Promise<string>(resolve => { resolveRun = resolve; }));

        await act(async () => {
            const pending = result.current.runScript(['dev-1']);
            emit('script-stopped', { id: 'run-1' });
            resolveRun('run-1');
            await pending;
        });

        expect(result.current.currentRun?.status).toBe('stopped');
    });

    // Same race on the log channel: the `[sleep] entering` heartbeat is
    // emitted ~100ms after `run_script` returns and used to be dropped
    // by the `prev.id !== id` gate when `currentRun` was still null.
    it('buffers log lines that arrive before runScript resolves', async () => {
        const { result, client } = setup();
        let resolveRun: (id: string) => void = () => {};
        client.runScript = vi.fn(() => new Promise<string>(resolve => { resolveRun = resolve; }));

        await act(async () => {
            const pending = result.current.runScript(['dev-1']);
            emit('script-log', { id: 'run-1', line: '[sleep] entering dev-1', stream: 'stdout' });
            resolveRun('run-1');
            await pending;
        });

        expect(result.current.currentRun?.logs.map(line => line.line))
            .toContain('[sleep] entering dev-1');
    });

    it('a run that settled immediately cannot be stopped again', async () => {
        const { result, client } = setup();
        // Confirmation for a run that raced ahead of the UI: the hook
        // must settle it and must not send a no-op `stop_script`.
        emit('script-stopped', { id: 'run-1' });
        await act(async () => { await result.current.runScript(['dev-1']); });
        expect(result.current.currentRun?.status).toBe('stopped');

        await act(async () => { await result.current.stopScript(); });
        expect(result.current.currentRun?.status).toBe('stopped');
        expect(client.stopScript).not.toHaveBeenCalled();
    });
});

// Regression: switching the scripts directory used to keep the old
// `selectedScript` (a path relative to the OLD directory), so Run sent
// `${newDir}/${oldScript}` to the backend and got "Cannot stat script:
// ... (os error 3)" until the app was restarted.
describe('script directory switching', () => {
    function renderWithDirs(client: FakeTauriClient) {
        const wrapper = ({ children }: { children: ReactNode }) => (
            <TauriClientProvider value={client}>{children}</TauriClientProvider>
        );
        return renderHook(
            ({ dir }: { dir: string }) => useScriptEngine({ scriptsDir: dir }),
            { initialProps: { dir: '/dirA' }, wrapper },
        );
    }

    it('re-selects a script from the new directory and runs its new path', async () => {
        const client = new FakeTauriClient();
        client.listScripts = vi.fn(async (dir: string) => dir === '/dirA' ? ['a.rhai'] : ['b.rhai']);
        client.runScript = vi.fn().mockResolvedValue('run-2');
        const view = renderWithDirs(client);

        await act(async () => {});
        expect(view.result.current.selectedScript).toBe('a.rhai');

        await act(async () => { view.rerender({ dir: '/dirB' }); });
        await act(async () => {});
        expect(view.result.current.scripts).toEqual(['b.rhai']);
        expect(view.result.current.selectedScript).toBe('b.rhai');

        await act(async () => { await view.result.current.runScript(['dev-1']); });
        expect(client.runScript).toHaveBeenCalledWith('/dirB/b.rhai', ['dev-1'], '/dirB');
    });

    it('ignores a stale list response from the previous directory', async () => {
        const client = new FakeTauriClient();
        let resolveOld!: (list: string[]) => void;
        client.listScripts = vi.fn((dir: string) => dir === '/dirA'
            ? new Promise<string[]>(resolve => { resolveOld = resolve; })
            : Promise.resolve(['b.rhai']));
        const view = renderWithDirs(client);

        await act(async () => { view.rerender({ dir: '/dirB' }); });
        await act(async () => {});
        expect(view.result.current.selectedScript).toBe('b.rhai');

        await act(async () => { resolveOld(['a.rhai']); });
        expect(view.result.current.scripts).toEqual(['b.rhai']);
        expect(view.result.current.selectedScript).toBe('b.rhai');
    });

    it('refresh repairs a selection that disappeared from the directory', async () => {
        const client = new FakeTauriClient();
        client.listScripts = vi.fn()
            .mockResolvedValueOnce(['a.rhai', 'b.rhai'])
            .mockResolvedValueOnce(['b.rhai']);
        const view = renderWithDirs(client);

        await act(async () => {});
        act(() => { view.result.current.setSelectedScript('a.rhai'); });
        await act(async () => { await view.result.current.refreshScripts(); });

        expect(view.result.current.selectedScript).toBe('b.rhai');
    });
});
