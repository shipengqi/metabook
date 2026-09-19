/**
 * `boot.spec.ts` — first-batch e2e: app boot + device scan.
 *
 * Covers:
 *   1. Splashscreen dismisses and main window renders.
 *   2. App version pill shows the Cargo-embedded version string
 *      (via `@tauri-apps/api/app::getVersion`, which returns the
 *      value from `tauri.conf.json.version`).
 *   3. The device grid populates with the two fake devices seeded by
 *      `fake-adb` (see `e2e/fake-bins/fake-adb/src/main.rs::devices_stdout`).
 *
 * # What this does NOT do
 *
 * - Assert on the `device-list-changed` event stream. In e2e mode the
 *   `spawn_adb_device_tracker` task cannot reach a real adb daemon on
 *   127.0.0.1:5037, so `device-list-changed` never fires. The initial
 *   `refreshDevices()` call in `AppInner`'s mount effect is what
 *   populates the grid — that's the path we assert on.
 * - Trigger mirror start. `mirror.spec.ts` will cover that once
 *   fake-scrcpy grows a control-socket implementation.
 */
import HeaderPage from '../pageobjects/HeaderPage';
import DeviceGridPage from '../pageobjects/DeviceGridPage';
import { testIds } from '../helpers/testids';

describe('boot', () => {
    it('renders app shell with version pill', async () => {
        const pill = await HeaderPage.versionPill;
        await pill.waitForDisplayed({ timeout: 30_000 });
        const text = await pill.getText();
        // The pill renders `V<version>`; version comes from
        // src-tauri/tauri.conf.json (currently 5.7.2). Match on the
        // "V<major.minor.patch>" shape so bumping the version doesn't
        // break the spec.
        expect(text).toMatch(/^V\d+\.\d+\.\d+/);
    });

    it('shows two fake devices in the grid', async () => {
        await DeviceGridPage.grid.waitForExist({ timeout: 30_000 });

        // The fake-adb `devices` fixture emits two online devices.
        // Wait up to 20s for the async device refresh to complete.
        await DeviceGridPage.waitForDeviceCount(2);

        const cards = await DeviceGridPage.cards;
        const testids: string[] = [];
        for (const card of cards) {
            testids.push((await card.getAttribute('data-testid')) ?? '');
        }
        expect(testids).toEqual(
            expect.arrayContaining([
                testIds.deviceCardOf('emulator-5554'),
                testIds.deviceCardOf('emulator-5556'),
            ])
        );
    });
});
