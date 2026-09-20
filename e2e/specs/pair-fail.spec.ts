/**
 * `pair-fail.spec.ts` — pairing rejected by the device.
 *
 * # Fixture
 *
 * `METABOOK_E2E_FIXTURE=pair_fail`. fake-adb's `pair_fail` arm makes
 * `adb pair <ip> <code>` print
 * `Failed: could not pair with <ip> (fake)` and exit 0.
 *
 * # What this covers
 *
 * Same shape as `connect-fail.spec.ts`, but on the pair flow. The
 * frontend calls `adb_pair`, receives `AdbOk{success:false, ...}`,
 * and the LogPanel accumulates both the `[SYSTEM] Pairing with <ip>...`
 * line and the `[ADB]` line with `Failed: could not pair`. The
 * follow-up `adb_connect` chain (which `AddDeviceDrawer.tsx:225-231`
 * fires ONLY on `res.success === true`) MUST NOT run — this is
 * guaranteed by the drawer's conditional, so this spec doesn't need
 * to observe the absence explicitly.
 *
 * # Assertion — double-pinned (IP + literal)
 *
 * Rationale identical to `connect-fail.spec.ts` (see docblock there).
 * We assert on the IP octet-triplet only (not `192.168.1.42:37831`)
 * because the fake-adb `pair` literal emits the whole `<ip>` we typed,
 * but any downstream re-format of the port field (e.g. stripping the
 * pair port before display) would still leave the IP itself visible.
 */
import AddDeviceDrawerPage from '../pageobjects/AddDeviceDrawerPage';
import DeviceGridPage from '../pageobjects/DeviceGridPage';
import { testIds } from '../helpers/testids';

describe('pair-fail — pairing rejected by device', () => {
    const FAKE_IP = '192.168.1.42:37831';
    const FAKE_CODE = '123456';
    const IP_ONLY = '192.168.1.42';

    it('logs "Failed: could not pair" alongside the target IP', async () => {
        await DeviceGridPage.grid.waitForExist({ timeout: 30_000 });
        await DeviceGridPage.waitForDeviceCount(2);

        await AddDeviceDrawerPage.open();

        const ipInput = await AddDeviceDrawerPage.pairIpInput;
        await ipInput.waitForDisplayed({ timeout: 30_000 });
        await ipInput.setValue(FAKE_IP);

        const codeInput = await AddDeviceDrawerPage.pairCodeInput;
        await codeInput.setValue(FAKE_CODE);

        const pairBtn = await AddDeviceDrawerPage.pairBtn;
        await pairBtn.waitForClickable({ timeout: 30_000 });
        await pairBtn.click();

        // Close the drawer so the bottom-panel log tab becomes
        // clickable — same rationale as `connect-fail.spec.ts`.
        await AddDeviceDrawerPage.close();

        const logTab = await $(`[data-testid="${testIds.bottomTabLog}"]`);
        await logTab.waitForClickable({ timeout: 30_000 });
        await logTab.click();

        const lines = await $(`[data-testid="${testIds.logPanelLines}"]`);
        await lines.waitForExist({ timeout: 30_000 });

        await browser.waitUntil(
            async () => {
                const txt = await lines.getText();
                return txt.includes(IP_ONLY) && txt.includes('Failed: could not pair');
            },
            {
                timeout: 30_000,
                timeoutMsg: `expected log to contain "${IP_ONLY}" AND "Failed: could not pair"`,
            },
        );
    });
});
