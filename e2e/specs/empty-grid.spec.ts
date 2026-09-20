/**
 * `empty-grid.spec.ts` — boot with zero devices.
 *
 * # Fixture
 *
 * `METABOOK_E2E_FIXTURE=empty` (via
 * `e2e/helpers/fixtures.ts::SPEC_FIXTURE_MAP`). fake-adb's `empty`
 * arm returns `List of devices attached\n` — header line only, no
 * rows.
 *
 * # What this covers
 *
 * 1. The app boots and its shell renders even when adb reports zero
 *    devices — a boot-crash on the empty branch (e.g. a hook that
 *    forgets `devices.length === 0` and dereferences `devices[0]`)
 *    would leave `#root` empty and this spec would timeout.
 * 2. `DeviceGrid`'s empty-state placeholder (`data-testid="device-grid-empty"`,
 *    added by PR-G1) is present — distinguishing "empty from choice"
 *    from "empty because we haven't rendered yet". Without the marker
 *    the two states are indistinguishable at the WDIO level.
 * 3. `[data-testclass="device-card"]` count is exactly 0 — no phantom
 *    cards mounted, no left-over cards from a prior render.
 *
 * # Regression value
 *
 * If `DeviceGrid.tsx`'s empty branch is deleted / wrapped in a
 * condition that hides it during initial mount, this fails. If a
 * component starts rendering `<DeviceCard>` for `serial=""` in the
 * zero-device path (a plausible bug from a `[undefined, ...]` splice),
 * `cards.length` becomes 1 and this fails.
 */
import HeaderPage from '../pageobjects/HeaderPage';
import DeviceGridPage from '../pageobjects/DeviceGridPage';

describe('empty grid — no devices attached', () => {
    it('renders the app shell even with zero devices', async () => {
        const pill = await HeaderPage.versionPill;
        await pill.waitForDisplayed({ timeout: 30_000 });
        expect(await pill.getText()).toMatch(/^V\d+\.\d+\.\d+/);
    });

    it('shows the empty-grid marker and zero cards', async () => {
        const marker = await DeviceGridPage.emptyMarker;
        await marker.waitForDisplayed({ timeout: 30_000 });

        const cards = await DeviceGridPage.cards;
        expect(await cards.length).toBe(0);
    });
});
