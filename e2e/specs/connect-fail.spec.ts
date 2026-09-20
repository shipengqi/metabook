/**
 * `connect-fail.spec.ts` — wireless connect to an unreachable IP.
 *
 * # Fixture
 *
 * `METABOOK_E2E_FIXTURE=connect_fail`. fake-adb's `connect_fail` arm
 * makes `adb connect <ip>` print
 * `failed to connect to <ip>: cannot connect (fake)` and exit 0.
 * Metabook detects the failure via substring match on the stdout
 * (`src-tauri/src/commands/adb.rs`).
 *
 * # What this covers
 *
 * The connect-failure round trip: user types an IP into the drawer,
 * clicks Connect, the Rust command spawns fake-adb, which rejects
 * with the wire-level literal, and the frontend surfaces both the
 * `[SYSTEM] Attempting wireless connection to <ip>...` line (emitted
 * before adb runs — src-tauri/src/commands/adb.rs:243) AND the `[ADB]`
 * line carrying adb's `cannot connect` output.
 *
 * # Assertion — double-pinned (IP + literal)
 *
 * The IP alone is insufficient: `[SYSTEM] Attempting...` also
 * contains it, so a spec pinning just the IP would pass even if adb
 * never ran. The literal alone is weak: it says nothing about
 * whether the user's typed IP made it through. Requiring BOTH
 * substrings simultaneously = "adb was invoked for the correct IP
 * AND was rejected". i18n-independent — both substrings are Rust /
 * fake-adb literals, never translated.
 *
 * # Failure surface — LogPanel is the only signal
 *
 * `adb_connect` returns `AdbOk{success:false, message}` — no error
 * variant surfaces. No overlay, no toast. LogPanel is the sole
 * observable path. The bottom panel is collapsed by default; the
 * spec expands it via `bottom-tab-log` click AFTER the connect click
 * so the log lines flush into the DOM.
 */
import AddDeviceDrawerPage from '../pageobjects/AddDeviceDrawerPage';
import DeviceGridPage from '../pageobjects/DeviceGridPage';
import { testIds } from '../helpers/testids';

describe('connect-fail — wireless connect to unreachable IP', () => {
    const FAKE_IP = '192.168.1.99:5555';

    it('logs "cannot connect" alongside the target IP', async () => {
        // Boot sanity — default fake-adb grid is 2 online devices
        // even under connect_fail (only `connect` argv branches
        // change; `devices` output stays the default).
        await DeviceGridPage.grid.waitForExist({ timeout: 30_000 });
        await DeviceGridPage.waitForDeviceCount(2);

        await AddDeviceDrawerPage.open();
        const ipInput = await AddDeviceDrawerPage.connectIpInput;
        await ipInput.waitForDisplayed({ timeout: 30_000 });
        await ipInput.setValue(FAKE_IP);

        const connectBtn = await AddDeviceDrawerPage.connectBtn;
        await connectBtn.waitForClickable({ timeout: 30_000 });
        await connectBtn.click();

        // Close the drawer BEFORE reaching for the log tab: the
        // drawer's z-40 backdrop covers the whole viewport including
        // BottomPanel, so `bottom-tab-log` is in the DOM but not
        // clickable while the drawer is open. `useLogs` buffers 100
        // lines regardless of tab visibility, so the pre-close
        // `[SYSTEM] Attempting...` and `[ADB]` lines are still in
        // the buffer when the log tab finally mounts.
        await AddDeviceDrawerPage.close();

        const logTab = await $(`[data-testid="${testIds.bottomTabLog}"]`);
        await logTab.waitForClickable({ timeout: 30_000 });
        await logTab.click();

        const lines = await $(`[data-testid="${testIds.logPanelLines}"]`);
        await lines.waitForExist({ timeout: 30_000 });

        await browser.waitUntil(
            async () => {
                const txt = await lines.getText();
                return txt.includes(FAKE_IP) && txt.includes('cannot connect');
            },
            {
                timeout: 30_000,
                timeoutMsg: `expected log to contain "${FAKE_IP}" AND "cannot connect"`,
            },
        );
    });
});
