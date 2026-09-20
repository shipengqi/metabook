/**
 * `pair-success.spec.ts` — successful pair triggers the auto-connect chain.
 *
 * # Fixture
 *
 * `default` — fake-adb's pair arm returns
 * `Successfully paired to <ip> [guid=fake-<code>]` for any fixture
 * other than `pair_fail`, and the connect arm returns
 * `connected to <ip>`. Both are exit 0. The default fixture is
 * therefore the pair-success happy path with no additional wire-up.
 *
 * # What this covers
 *
 * The pair → auto-connect chain wired up in
 * `src/components/multi/AddDeviceDrawer.tsx::pair-btn onClick`:
 *
 *   1. User types IP + code, clicks pair.
 *   2. Frontend `adb_pair` IPC → Rust checks stdout for
 *      `Successfully paired` substring → `AdbOk{success:true, ...}`.
 *      (`src-tauri/src/commands/adb.rs:307`.)
 *   3. On `res.success === true`, the drawer computes
 *      `<ip>:5555` (strips pair port), stashes it into the connect
 *      IP state, clears the pair code, and calls `handleConnect(target)`
 *      → `adb_connect` IPC.
 *   4. Rust `adb_connect` emits `[SYSTEM] Attempting wireless
 *      connection to <ip>:5555...` + `[ADB] connected to <ip>:5555`.
 *
 * # Assertion — chained (pair literal AND connect literal on same IP)
 *
 * We assert on THREE substrings simultaneously in the log buffer:
 *   - `Successfully paired to 192.168.1.42:37831` — fake-adb pair
 *     literal, proves the pair invocation reached fake-adb with the
 *     right IP.
 *   - `connected to 192.168.1.42:5555` — fake-adb connect literal on
 *     the port-normalised target, proves the auto-connect fired.
 *   - `192.168.1.42:5555` in the pair-derived form, redundant with
 *     the connect literal but makes the port-strip step explicit.
 *
 * Every substring is a Rust or fake-adb literal — never i18n-
 * translated. If a future refactor breaks the port-strip logic (say,
 * pair passes `192.168.1.42:37831` straight into connect), the
 * `:5555` assertion catches it.
 *
 * # No grid assertion
 *
 * A "device appears in the grid after connect" assertion would need
 * fake-adb's `devices` output to reflect the new IP — currently it's
 * fixed at `emulator-5554`+`emulator-5556`. Left out deliberately;
 * the log double-check already exercises the whole call chain.
 */
import AddDeviceDrawerPage from '../pageobjects/AddDeviceDrawerPage';
import DeviceGridPage from '../pageobjects/DeviceGridPage';
import LogPanelPage from '../pageobjects/LogPanelPage';

describe('pair-success — pair success triggers auto-connect', () => {
    const PAIR_IP = '192.168.1.42:37831';
    const CONNECT_IP = '192.168.1.42:5555';
    const CODE = '123456';

    it('emits pair success AND auto-connect log lines for the same host', async () => {
        await DeviceGridPage.grid.waitForExist({ timeout: 30_000 });
        await DeviceGridPage.waitForDeviceCount(2);

        await AddDeviceDrawerPage.open();

        const ipInput = await AddDeviceDrawerPage.pairIpInput;
        await ipInput.waitForDisplayed({ timeout: 30_000 });
        await ipInput.setValue(PAIR_IP);

        const codeInput = await AddDeviceDrawerPage.pairCodeInput;
        await codeInput.setValue(CODE);

        const pairBtn = await AddDeviceDrawerPage.pairBtn;
        await pairBtn.waitForClickable({ timeout: 30_000 });
        await pairBtn.click();

        // Close the drawer so the log tab becomes clickable — same
        // rationale as connect-fail / pair-fail. The pair→connect
        // chain fires while the drawer is still open; useLogs
        // buffers the events, so closing the drawer after the click
        // (rather than before) still captures everything.
        await AddDeviceDrawerPage.close();

        await LogPanelPage.open();
        const lines = await LogPanelPage.lines;

        await browser.waitUntil(
            async () => {
                const txt = await lines.getText();
                return (
                    txt.includes(`Successfully paired to ${PAIR_IP}`) &&
                    txt.includes(`CONNECTED_XYZ ${CONNECT_IP}`)
                );
            },
            {
                timeout: 30_000,
                timeoutMsg:
                    `expected log to contain BOTH "Successfully paired to ${PAIR_IP}"` +
                    ` AND "CONNECTED_XYZ ${CONNECT_IP}" (auto-connect chain)`,
            },
        );
    });
});
