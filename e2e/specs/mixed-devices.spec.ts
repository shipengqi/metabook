/**
 * `mixed-devices.spec.ts` — one online + one offline device.
 *
 * # Fixture
 *
 * `METABOOK_E2E_FIXTURE=one_offline`. fake-adb's `one_offline` arm
 * emits `emulator-5554\tdevice` + `emulator-5556\toffline`.
 *
 * # What this covers
 *
 * `DeviceCard.tsx:136` emits `data-device-status={status}` on every
 * card root, where `status` is derived by `DeviceGrid.tsx:47-49` from
 * `onlineDevices`:
 *   - `!onlineDevices.includes(serial)` → `'offline'`
 *   - `runningDevices.includes(serial)` → `'mirroring'`
 *   - otherwise → `'idle'`
 *
 * This spec pins the `offline` derivation end-to-end: adb reports
 * `emulator-5556` as `offline`, so the frontend must exclude it from
 * `onlineDevices`, and `DeviceCard`'s `data-device-status` must
 * therefore be `offline`. Only the value `offline` is asserted for
 * `emulator-5556`; `emulator-5554` is asserted `!= 'offline'` so the
 * test doesn't spuriously break if mirror auto-start flips it from
 * `idle` to `mirroring` (which it will, per `mirror.spec.ts`).
 *
 * # Regression value
 *
 * If `refreshDevices` conflates offline devices with online, or if
 * `DeviceGrid`'s status derivation logic drops the offline branch,
 * this spec fails. Also protects against a future "hide offline
 * devices" refactor that would silently omit `emulator-5556` from
 * the grid.
 */
import DeviceGridPage from '../pageobjects/DeviceGridPage';

describe('mixed devices — one online, one offline', () => {
    it('renders two cards with distinct data-device-status attributes', async () => {
        await DeviceGridPage.grid.waitForExist({ timeout: 30_000 });
        await DeviceGridPage.waitForDeviceCount(2);

        const online = await DeviceGridPage.cardOf('emulator-5554');
        const offline = await DeviceGridPage.cardOf('emulator-5556');
        await online.waitForExist({ timeout: 30_000 });
        await offline.waitForExist({ timeout: 30_000 });

        expect(await online.getAttribute('data-device-status')).not.toBe('offline');
        expect(await offline.getAttribute('data-device-status')).toBe('offline');

        const offlineCards = await DeviceGridPage.offlineCards;
        expect(await offlineCards.length).toBe(1);
    });
});
