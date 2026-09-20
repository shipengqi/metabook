/**
 * Page Object for the bottom LogPanel (system console).
 *
 * The bottom panel is collapsed by default (localStorage empty in
 * e2e), so LogPanel's DOM is absent until the "System logs" tab is
 * clicked. `open()` handles both the expand and the tab switch.
 *
 * The `lines` getter targets the scroll container that holds the
 * rolling `useLogs` buffer (100-line window, populated by the
 * `scrcpy-log` event plus `appendLog` calls from `useScrcpyConfig`).
 * Specs substring-match `getText(lines)` on IP + fake-adb literals —
 * NEVER on translated text (log content is polyglot: Rust literals,
 * i18n `t(...)` output, and adb stdout).
 *
 * `terminalInput` targets the command bar at the bottom of the panel.
 * Enter fires `useScrcpyConfig.runTerminalCommand`, which:
 *   1. appends `> <prefix><cmd>` synchronously into the buffer
 *      (prefix is `''` when cmd starts with `adb`/`scrcpy`, else `adb `),
 *   2. `invoke('run_terminal_command', ...)`,
 *   3. on resolve appends stdout/stderr lines to the buffer.
 * Both the echo and the stdout are visible via `lines.getText()`.
 */
import { testIds } from '../helpers/testids';

class LogPanelPage {
    /**
     * Click the bottom-panel "System logs" tab. If the panel is
     * collapsed, `BottomPanel.tsx`'s onClick also expands it — same
     * behaviour used by connect-fail / pair-fail. Waits for the log
     * lines container to exist before returning so callers can
     * immediately reach for `lines`.
     */
    async open() {
        const tab = await $(`[data-testid="${testIds.bottomTabLog}"]`);
        await tab.waitForClickable({ timeout: 30_000 });
        await tab.click();
        await this.lines.waitForExist({ timeout: 30_000 });
    }

    get lines() {
        return $(`[data-testid="${testIds.logPanelLines}"]`);
    }

    get terminalInput() {
        return $(`[data-testid="${testIds.terminalInput}"]`);
    }
}

export default new LogPanelPage();
