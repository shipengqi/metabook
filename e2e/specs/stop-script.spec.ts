/**
 * `stop-script.spec.ts` — Stop button cancels a running Rhai script.
 *
 * # Fixture and stub prerequisites
 *
 * `default` fake-adb fixture, PLUS the `scrcpy-server` sibling stub
 * managed per-session in `wdio.conf.ts::beforeSession` via
 * `helpers/fixtures::needsScrcpyServerStub`. Without the sibling,
 * `ScrcpyServer::locate` fails with `BinaryNotFound` and the Rhai
 * runner emits `[<serial>] 连接设备失败: ...` before the script's
 * `sleep(30.0)` gets a chance to run.
 *
 * # Why the sibling is enough
 *
 * With the sibling in place:
 *   1. `ScrcpyServer::locate` succeeds (jar found next to `scrcpy.exe`).
 *   2. fake-adb's `push` verb prints `[100%] fake push complete`
 *      → Rust reads it as success.
 *   3. fake-adb's `forward tcp:<PORT> ...` verb spawns
 *      `fake-scrcpy --listen 127.0.0.1:<PORT>` detached.
 *   4. Metabook peek-probes the port → `TcpStream::connect` succeeds,
 *      `peek(1)` times out at 600 ms because our listener stays
 *      silent (matching `send_device_meta=false / send_dummy_byte=false`)
 *      → the peek-loop `break`s and `start_server_and_connect` returns
 *      `Ok(Session)`.
 *   5. `ensure_control_alive_with_app` completes. `spawn_device_task`
 *      installs `RunCtxGuard` and calls `engine.eval_ast(sleep.rhai)`.
 *   6. `sleep(30.0)` polls the run's cancel token every 100 ms —
 *      see `bindings/device.rs::register`.
 *
 * # What this spec asserts
 *
 * The four temporal moments of the Stop flow:
 *   1. Before Run — `script-run-btn` exists, `script-stop-btn` does not.
 *   2. After Run — both devices printed `[sleep] entering ...` (the
 *      Rhai VM really reached `sleep`, so the run is still live),
 *      `script-stop-btn` is present, `script-run-btn` is gone.
 *   3. After Stop click — `stopping`: Stop is disabled, Run is hidden.
 *      If the 15 s fuse fires without confirmation the hook recovers to
 *      `running` (Stop clickable again) rather than wedging forever.
 *   4. Rust's per-run supervisor emits `script-stopped` after every
 *      device task settled → `stopped` → Stop unmounts, Run remounts.
 *
 * The heartbeat in moment 2 is essential, not decoration. Since
 * `script-stopped` is now emitted for *natural completion too*, a run
 * that fails all device preflights settles in ~100 ms and flips the UI
 * straight back to `stopped`. Without the heartbeat this spec would
 * either miss the Stop button entirely or "pass" against a script that
 * never ran — which is exactly how the old unconditional
 * `setCurrentRun({status:'stopped'})` masked a dead mirror pipeline.
 *
 * # Why no *cancel* log-line assertion
 *
 * `runner.rs::emit_result` deliberately SWALLOWS the cancel error:
 * when the eval result matches `ErrorTerminated(_)` or its message
 * contains `脚本已停止`, `emit_result` skips the `script-log` event
 * entirely (both stdout and stderr). So the cancel surface is empty —
 * the only observable signal for moment 4 is the button toggle. The
 * `[sleep] entering` stdout rows are a different signal (emitted by
 * `bindings/mod.rs::on_print`, before the sleep) and ARE asserted.
 *
 * # Why `beforeEach` reloads the page on retries only
 *
 * `wdio.conf.ts` sets `mochaOpts.retries: 1`, which re-invokes the
 * failed `it(...)` body inside the SAME wdio session. A failed first
 * attempt leaves the app dirty: `useScriptEngine.currentRun` can still
 * be `running`/`stopping` (so `script-stop-btn` is mounted instead of
 * `script-run-btn`), the two device cards are still selected (clicking
 * them again toggles them OFF → Run stays disabled), and a 15 s stop
 * fuse may still be pending. The retry then dies at the very first
 * `waitForClickable` with the misleading
 * `element ("script-run-btn") still not clickable` — see the CI log
 * this regression was filed from. Reloading the webview before a retry
 * resets all React state while keeping the e2e localStorage seam, the
 * configured API key and the bottom-panel expansion. The first attempt
 * intentionally skips the reload: `wdio.conf.ts::before` already
 * produced a clean app, and an extra reload would add a needless
 * API-key revalidation to the happy path.
 *
 * # Why 30 s in `sleep.rhai` and generous waits here
 *
 * `sleep(30.0)` gives us a comfortable window to observe the running
 * state. Moment 4 waits 30 s because the backend now has to cancel
 * both tasks, run per-device headless cleanup and let the per-run
 * supervisor deregister before it emits `script-stopped`; the old
 * 20 s budget assumed an instant frontend-only state flip.
 */
import DeviceGridPage from '../pageobjects/DeviceGridPage';
import ScriptPanelPage from '../pageobjects/ScriptPanelPage';
import ApiKeySettingsPage from '../pageobjects/ApiKeySettingsPage';
import { waitForRoot } from '../helpers/browser';

/**
 * Cheap DOM snapshot for the otherwise opaque
 * "element still not clickable" timeout. Records the three things that
 * can keep the Run button from being clickable: disabled (no selected
 * script / no selected online device / invalid API key), replaced by
 * the Stop button (`running` / `stopping`), or covered by the
 * onboarding modal.
 */
async function buttonState(): Promise<string> {
    return browser.execute(() => {
        const byId = (id: string) =>
            document.querySelector(`[data-testid="${id}"]`) as HTMLButtonElement | null;
        const run = byId('script-run-btn');
        const stop = byId('script-stop-btn');
        // NOTE: browser.execute serialises this function into the page,
        // so imported constants are NOT in scope. Keep literals inline.
        const later = document.querySelector('[data-testid="api-key-later"]');
        return JSON.stringify({
            run: run ? { disabled: run.disabled, title: run.getAttribute('title') } : null,
            stop: stop ? { disabled: stop.disabled } : null,
            // `offsetParent` is null for `position: fixed` overlays,
            // which is exactly how ThemedModal renders — use the box.
            onboarding: !!(later && (later as HTMLElement).getBoundingClientRect().width > 0),
        });
    });
}

async function waitForRunClickable(timeout: number, phase: string): Promise<void> {
    const btn = await ScriptPanelPage.runBtn;
    try {
        await btn.waitForClickable({ timeout });
    } catch (error) {
        throw new Error(
            `${phase}: script-run-btn never became clickable. DOM=${await buttonState()}. ` +
            `Original: ${String(error)}\nStack: ${(error as Error).stack ?? ''}`
        );
    }
}

describe('stop-script — Stop button cancels a running Rhai script', () => {
    // `retries: 1` re-runs this `it` in the same session; the module
    // stays loaded, so a counter reliably identifies the retry.
    let attempt = 0;

    beforeEach(async () => {
        attempt += 1;
        // Belt-and-braces: even if a future WDIO/mocha version reloads
        // the spec module between retries (resetting `attempt`), a
        // lingering Stop button is an unambiguous dirty-state signal.
        const leftoverStopBtn = await browser.execute(
            () => !!document.querySelector('[data-testid="script-stop-btn"]')
        ).catch(() => false);
        if (attempt === 1 && !leftoverStopBtn) return;

        // Marker lives on `window`, so it disappears with the old
        // document. `waitForRoot()` alone can return against the OLD
        // DOM before navigation commits — the marker makes the wait
        // deterministic.
        await browser.execute(() => {
            (window as unknown as { __e2eReloadMarker?: boolean }).__e2eReloadMarker = true;
            // Reload re-runs the mount-time API-key validation. While
            // it is pending, `apiKey.state.configured === false` and
            // `scrcpy_api_key_intro_done` unset can pop the full-screen
            // OnboardingModal OVER the Run button. Mark the intro as
            // seen before navigating so it can never appear; the
            // `deferIntro()` call below remains a belt-and-braces.
            try { window.localStorage.setItem('scrcpy_api_key_intro_done', 'true'); }
            catch { /* storage disabled — deferIntro still covers it */ }
        });
        // msedgedriver can report "execution context destroyed" when a
        // script navigates; the navigation itself still happens.
        await browser.execute(() => { window.location.reload(); }).catch(() => {});
        await browser.waitUntil(
            async () => {
                try {
                    return await browser.execute(() =>
                        !(window as unknown as { __e2eReloadMarker?: boolean }).__e2eReloadMarker);
                } catch {
                    // `execute` throws "execution context destroyed"
                    // while navigation is in flight. That is expected —
                    // keep polling instead of failing waitUntil outright.
                    return false;
                }
            },
            { timeout: 30_000, interval: 200, timeoutMsg: 'reload did not produce a fresh document' }
        );
        await waitForRoot(browser);
        // Re-validation after reload can briefly flip the API key state
        // to `unconfigured`, which reopens the full-screen onboarding
        // modal and covers the Run button. Dismiss it if it appeared.
        await ApiKeySettingsPage.deferIntro();
    });

    it('toggles Run → Stop → Run', async () => {
        await DeviceGridPage.grid.waitForExist({ timeout: 30_000 });
        await DeviceGridPage.waitForDeviceCount(2);

        // Both cards selected — the Rhai script fan-out will run on
        // both devices; the cancel token is shared per-run so a
        // single stop click cancels both.
        for (const serial of ['emulator-5554', 'emulator-5556']) {
            const card = await DeviceGridPage.cardOf(serial);
            await card.waitForClickable({ timeout: 30_000 });
            await card.click();
        }

        await ScriptPanelPage.open();
        await ScriptPanelPage.selectScript('sleep.rhai');

        // Moment 1 — pre-Run steady state.
        await waitForRunClickable(20_000, 'before Run');
        // Stop button MUST NOT exist yet — we're not running.
        // (The `<button>` for Run and Stop are the SAME node position
        // in the DOM; only one testid is present at a time, so
        // waitForExist({reverse:true}) on stopBtn is the right check.)
        await ScriptPanelPage.stopBtn.waitForExist({ reverse: true, timeout: 5_000 });

        const runBefore = await ScriptPanelPage.runBtn;
        await runBefore.click();

        // Moment 2 — prove the Rhai VM actually reached `sleep(30.0)`
        // on BOTH devices before looking at the buttons. This rules out
        // the fast-failure path where `script-stopped` has already
        // flipped the UI back to `stopped`.
        await browser.waitUntil(
            async () => {
                const log = await ScriptPanelPage.log.getText();
                return log.includes('[sleep] entering emulator-5554')
                    && log.includes('[sleep] entering emulator-5556');
            },
            {
                // 20s keeps the worst-case single attempt under the
                // 90s mocha budget even when Moment 4 also runs long.
                timeout: 20_000,
                interval: 250,
                timeoutMsg:
                    'sleep.rhai never reached the sleep binding on both devices — ' +
                    'check the scrcpy-server sibling stub and fake-adb forward peer',
            }
        );

        const stopBtn = await ScriptPanelPage.stopBtn;
        await stopBtn.waitForClickable({ timeout: 20_000 });
        // Symmetric check: Run button gone while running.
        await ScriptPanelPage.runBtn.waitForExist({ reverse: true, timeout: 5_000 });

        await stopBtn.click();

        // Moment 3 — `stopping`: Stop stays mounted but disabled, Run
        // still hidden. Deliberately no hard assertion on this narrow
        // window (slow runners can miss it); the failure diagnostics
        // in `waitForRunClickable` record the DOM state instead.
        // Moment 4 — Stop click propagates → Rust per-run supervisor
        // emits `script-stopped` after all device tasks settled and
        // cleaned up → `stopped` → Stop unmounts, Run remounts.
        // Unlike the old unconditional `setCurrentRun({status:'stopped'})`,
        // the button only flips after the backend confirms termination.
        // If no confirmation arrives, the 15 s fuse returns the UI to
        // `running` (Stop clickable, retry possible); this wait then
        // fails with `stop: {disabled:false}` in the DOM diagnostic,
        // which is a genuine backend-cancellation failure.
        await waitForRunClickable(30_000, 'after Stop');
        await ScriptPanelPage.stopBtn.waitForExist({ reverse: true, timeout: 5_000 });
    });
});
