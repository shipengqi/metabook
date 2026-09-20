/**
 * Page Object for the bottom-panel Script Execution surface.
 *
 * Same activation dance as LogPanelPage — the bottom panel starts
 * collapsed (localStorage empty in e2e), so ScriptPanel's DOM is
 * absent until the "Script execution" tab is clicked. `open()`
 * expands + selects.
 *
 * The four getters mirror the four things a spec cares about:
 *   - `list` — the <select> populated by `useScriptEngine`'s
 *     `list_scripts` IPC call. Use `selectByAttribute` on it.
 *   - `runBtn` — `#script-run-btn`. Present when
 *     `currentRun?.status !== 'running'`, disabled when there's no
 *     selectedScript / no selected device / api key invalid.
 *   - `stopBtn` — `#script-stop-btn`. Replaces `runBtn` while
 *     `currentRun.status === 'running'`. Toggling between the two
 *     buttons is the primary Stop-flow signal — see
 *     `stop-script.spec.ts`.
 *   - `log` — the `<div data-testid="script-log">` container. Its
 *     child rows carry `.text-red-400` for stderr, `.text-zinc-300`
 *     for stdout; specs `getText()` on the container and
 *     substring-match.
 */
import { testIds } from '../helpers/testids';

class ScriptPanelPage {
    /**
     * Click the bottom-panel "Script execution" tab. If the panel is
     * collapsed, `BottomPanel.tsx`'s onClick also expands it. Waits
     * for the <select> to exist before returning so callers can
     * immediately reach for `list`.
     */
    async open() {
        const tab = await $(`[data-testid="${testIds.bottomTabScript}"]`);
        await tab.waitForClickable({ timeout: 30_000 });
        await tab.click();
        await this.list.waitForExist({ timeout: 30_000 });
    }

    get list() {
        return $(`[data-testid="${testIds.scriptList}"]`);
    }

    get runBtn() {
        return $(`[data-testid="${testIds.scriptRunBtn}"]`);
    }

    get stopBtn() {
        return $(`[data-testid="${testIds.scriptStopBtn}"]`);
    }

    get log() {
        return $(`[data-testid="${testIds.scriptLog}"]`);
    }

    /** Pick a script by filename. Uses the native `<select>` value. */
    async selectScript(filename: string) {
        const sel = await this.list;
        await sel.waitForExist({ timeout: 30_000 });
        await sel.selectByAttribute('value', filename);
    }
}

export default new ScriptPanelPage();
