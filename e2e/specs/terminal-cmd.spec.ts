/**
 * `terminal-cmd.spec.ts` — LogPanel terminal input → `run_terminal_command`.
 *
 * # Fixture
 *
 * `default` — fake-adb's `devices` verb returns two rows
 * `emulator-5554\tdevice` + `emulator-5556\tdevice`, giving the spec
 * a stable stdout literal to grep for.
 *
 * # What this covers
 *
 * The end-to-end path from LogPanel's `<input>` to
 * `run_terminal_command` and back:
 *
 *   1. User types `adb devices` into `terminal-input`.
 *   2. `<Enter>` triggers `handleKeyDown` → `onRunCommand?.(cmd)`
 *      → `useScrcpyConfig.runTerminalCommand`
 *      (`src/hooks/useScrcpyConfig.ts:240`).
 *   3. The frontend appends `> adb devices` synchronously into the
 *      `useLogs` buffer (prefix is `''` because cmd starts with
 *      `adb` — see the `logs.pushingFile` / `adbPrefix` neighbours).
 *   4. Rust `run_terminal_command` spawns fake-adb, captures stdout,
 *      returns `TerminalCommandResult{ stdout, ... }`.
 *   5. Frontend appends stdout lines into the buffer.
 *
 * # Assertion — double-pinned (echo + stdout)
 *
 * Requiring both `> adb devices` AND `emulator-5554` in the log
 * proves the whole round trip fired: the echo confirms the JS-side
 * handler ran, the emulator line confirms fake-adb actually replied.
 * Neither substring is i18n-translated:
 *   - `> adb devices` is a hardcoded literal in useScrcpyConfig
 *     (the `> ` prefix + user's own command echo).
 *   - `emulator-5554` is fake-adb's stdout — see
 *     `e2e/fake-bins/fake-adb/src/main.rs::devices_stdout`.
 */
import DeviceGridPage from '../pageobjects/DeviceGridPage';
import LogPanelPage from '../pageobjects/LogPanelPage';

describe('terminal-cmd — LogPanel input runs a real fake-adb command', () => {
    it('echoes the command and surfaces adb devices stdout', async () => {
        await DeviceGridPage.grid.waitForExist({ timeout: 30_000 });
        await DeviceGridPage.waitForDeviceCount(2);

        // Expand the bottom panel to mount LogPanel. The `useLogs`
        // buffer accumulates events even while collapsed, but the
        // `<input>` we're about to type into only exists once
        // BottomPanel renders `<LogPanel>` (activeTab === 'log' &&
        // !collapsed — see BottomPanel.tsx).
        await LogPanelPage.open();

        const input = await LogPanelPage.terminalInput;
        await input.waitForDisplayed({ timeout: 30_000 });
        // `setValue` clears then types. Enter is dispatched via
        // `keys` because setValue doesn't fire keydown for the
        // trailing Enter.
        await input.setValue('adb devices');
        await browser.keys('Enter');

        const lines = await LogPanelPage.lines;
        await browser.waitUntil(
            async () => {
                const txt = await lines.getText();
                return txt.includes('> adb devices') && txt.includes('emulator-5554');
            },
            {
                timeout: 30_000,
                timeoutMsg:
                    'expected log to contain both "> adb devices" echo AND "emulator-5554" stdout',
            },
        );
    });
});
