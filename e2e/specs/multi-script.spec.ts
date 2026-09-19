/**
 * `multi-script.spec.ts` — real assertions on the Rhai script engine
 * IPC surface. Upgraded from the P1 grid-only degraded MVP.
 *
 * # What this spec regressions-tests
 *
 * 1. `list_scripts` IPC wire (frontend `useScriptEngine.refreshScripts`
 *    → Rust `list_scripts`). If the wire shape breaks, the <select>
 *    never populates with `hello.rhai` and `it 2` fails.
 * 2. Frontend script-run gating. If the Run-button disabled formula
 *    (`!selectedScript || selectedList.length === 0 || !apiKeyValid`)
 *    regresses, the button stays disabled and `it 3` times out.
 *    `apiKeyValid` is forced true by `isE2E()` inside
 *    `MultiDeviceProvider` — see `src/services/e2e.ts` + ADR-010.
 * 3. `run_script` IPC wire. Rust returns a `run_id`, frontend puts
 *    `currentRun.status = 'running'`.
 * 4. Rust `emit("script-log", ...)` → frontend `useScriptEngine`
 *    `listen` → `ScriptPanel` log-area render. Verified by the
 *    stderr log rows arriving.
 *
 * # Why "连接设备失败" is the assertion string
 *
 * In e2e mode the fake `scrcpy` binary is a long-sleeping stub with
 * no `scrcpy-server` sibling file, so `ensure_control_alive_with_app`
 * fails on `ScrcpyServer::locate` (BinaryNotFound). The launcher
 * emits one stderr `script-log` line per device via
 * `src-tauri/src/domain/scripts/runner.rs:178`:
 *
 *     format!("[{}] 连接设备失败: {}", device, e)
 *
 * That's the hardcoded (non-i18n) product string this spec pins.
 * If the log format is refactored, update both here and the runner.
 */
import DeviceGridPage from '../pageobjects/DeviceGridPage';
import { testIds } from '../helpers/testids';

describe('multi-script — run script surfaces mirror-unavailable per device', () => {
    it('boots with two fake devices in the grid', async () => {
        await DeviceGridPage.grid.waitForExist({ timeout: 30_000 });
        await DeviceGridPage.waitForDeviceCount(2);
    });

    it('populates the script list from the e2e fixtures dir', async () => {
        // The bottom panel is collapsed by default (see
        // `BottomPanel.tsx` — `localStorage['bottomPanel.collapsed']`
        // defaults to `true` when unset, which is always the case in
        // e2e). While collapsed, `<ScriptPanel>` isn't in the DOM at
        // all, so its testids don't exist yet. Clicking the "Script
        // execution" tab expands the panel AND selects the tab (per
        // `BottomPanel.tsx`'s onClick — matches how a real user opens
        // the panel).
        const scriptTab = await $(`[data-testid="${testIds.bottomTabScript}"]`);
        await scriptTab.waitForClickable({ timeout: 30_000 });
        await scriptTab.click();

        // ScriptPanel's `useScriptEngine` runs `refreshScripts()` on
        // mount (its `useEffect` depends on `scriptsDir`). With
        // `window.__METABOOK_E2E_SCRIPTS_DIR__` pointing at
        // `e2e/fixtures/scripts/`, `list_scripts` returns
        // `['hello.rhai']` and the <select> renders one option.
        const scriptList = await $(`[data-testid="${testIds.scriptList}"]`);
        await scriptList.waitForExist({ timeout: 30_000 });
        const helloOption = await $(
            `[data-testid="${testIds.scriptList}"] option[value="hello.rhai"]`
        );
        await helloOption.waitForExist({ timeout: 30_000 });
    });

    it('emits "连接设备失败" stderr for each targeted device when Run is clicked', async () => {
        // Select both cards (broadcast target = 2 devices).
        for (const serial of ['emulator-5554', 'emulator-5556']) {
            const card = await DeviceGridPage.cardOf(serial);
            await card.waitForClickable({ timeout: 30_000 });
            await card.click();
        }

        // Click Run. The <button> is NOT disabled because:
        //   - selectedScript = 'hello.rhai' (populated in `it 2`)
        //   - selectedList.length === 2
        //   - apiKeyValid = true (via isE2E() override in
        //     MultiDeviceProvider — see ADR-010 §Frontend e2e branches)
        const runBtn = await $(`[data-testid="${testIds.scriptRunBtn}"]`);
        await runBtn.waitForClickable({ timeout: 30_000 });
        await runBtn.click();

        // Rust `run_script` returns a run_id → `useScriptEngine` sets
        // `currentRun.status = 'running'`. Then per-device
        // `ensure_control_alive_with_app` fails (fake-scrcpy has no
        // scrcpy-server sibling → BinaryNotFound), and each device
        // gets one stderr row `[<serial>] 连接设备失败: ...` in
        // `currentRun.logs`, rendered under
        // `[data-testid="script-log"]` with class `text-red-400`.
        const logSelector = `[data-testid="${testIds.scriptLog}"] .text-red-400`;
        await browser.waitUntil(
            async () => {
                const rows = await $$(logSelector);
                if ((await rows.length) < 2) return false;
                let s5554 = false;
                let s5556 = false;
                for (const r of rows) {
                    const txt = await r.getText();
                    if (txt.includes('[emulator-5554]') && txt.includes('连接设备失败')) {
                        s5554 = true;
                    }
                    if (txt.includes('[emulator-5556]') && txt.includes('连接设备失败')) {
                        s5556 = true;
                    }
                }
                return s5554 && s5556;
            },
            {
                timeout: 45_000,
                timeoutMsg:
                    'expected script-log to contain "连接设备失败" for both emulator-5554 and emulator-5556 in stderr rows',
            }
        );
    });
});
