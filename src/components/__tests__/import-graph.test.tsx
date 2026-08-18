// Import-graph smoke tests: exercises the module dependency graph of the
// heavier components without deeply rendering them.
//
// These three components (App, MultiDeviceView, DeviceGroupPanel) sit
// atop hooks that call `invoke()` and event listeners; a full render
// requires substantial mocking. Cheap protection here just verifies
// that the module and its transitive imports load and typecheck — which
// already catches:
//   - missing exports after a rename
//   - broken circular imports
//   - Vite/Vitest config that stops resolving some path alias
//
// The moment we introduce the TauriClient port (PR-1 of the refactor
// plan), these tests can be upgraded to real renders because the
// `useTauriClient()` seam makes the components mockable at one place.

import { describe, it, expect, vi } from 'vitest';

// Mock the Tauri IPC module — every hook transitively touches it.
vi.mock('@tauri-apps/api/core', () => ({
    invoke: vi.fn().mockResolvedValue({}),
    Channel: class MockChannel { onmessage: unknown = null },
}));
vi.mock('@tauri-apps/api/event', () => ({
    listen: vi.fn().mockResolvedValue(() => {}),
}));
vi.mock('@tauri-apps/api/window', () => ({
    getCurrentWindow: () => ({
        listen: vi.fn().mockResolvedValue(() => {}),
    }),
}));
vi.mock('@tauri-apps/api/app', () => ({
    getVersion: vi.fn().mockResolvedValue('5.6.2'),
}));
vi.mock('@tauri-apps/plugin-dialog', () => ({
    open: vi.fn().mockResolvedValue(null),
}));

describe('component import graph (smoke)', () => {
    it('App module loads', async () => {
        const mod = await import('../../App');
        expect(mod.default).toBeTypeOf('function');
    });

    it('MultiDeviceView module loads', async () => {
        const mod = await import('../multi/MultiDeviceView');
        expect(mod.default).toBeTypeOf('function');
    });

    it('DeviceGroupPanel module loads', async () => {
        const mod = await import('../multi/DeviceGroupPanel');
        expect(mod.default).toBeTypeOf('function');
    });

    it('MultiToolbar module loads', async () => {
        const mod = await import('../multi/MultiToolbar');
        expect(mod.default).toBeTypeOf('function');
    });
});
