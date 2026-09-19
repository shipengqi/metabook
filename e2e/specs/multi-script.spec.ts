/**
 * `multi-script.spec.ts` — multi-device + Rhai script, DEGRADED MVP.
 *
 * The full assertions (select all → run bundled script → observe
 * per-device log lines) need a scripts directory prepared and (for
 * the broadcast-input tail of the flow) fake-scrcpy's control
 * socket. Both deferred. For now this spec verifies:
 *
 *   1. The device grid is populated (basic sanity that MultiDeviceView
 *      is on screen).
 *
 * Follow-up work: seed `METABOOK_E2E_SCRIPTS_DIR` in wdio.conf.ts,
 * ship a `hello.rhai` fixture under `e2e/fixtures/`, then assert on
 * script-run/stop from the panel.
 */
import DeviceGridPage from '../pageobjects/DeviceGridPage';

describe('multi-device + script (degraded)', () => {
    it('renders multi-device view with the seeded fake devices', async () => {
        await DeviceGridPage.grid.waitForExist({ timeout: 30_000 });
        const cards = await DeviceGridPage.cards;
        expect(await cards.length).toBeGreaterThanOrEqual(2);
    });
});
