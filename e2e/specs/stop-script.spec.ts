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
 * `sleep(30.0)` gets a chance to run — the Stop button window would
 * be ~200 ms wide and this test would be flaky.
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
 * The three temporal moments of the Stop flow, expressed as
 * mutually-exclusive button presence:
 *   1. Before Run — `script-run-btn` exists, `script-stop-btn` does not.
 *   2. After Run — `script-stop-btn` appears (`status === 'running'`),
 *      `script-run-btn` is gone.
 *   3. After Stop click — cancel token fires → `sleep` throws
 *      `"脚本已停止"` → frontend `stopScript` sets
 *      `status = 'stopped'` → Stop button unmounts, Run button
 *      remounts.
 *
 * # Why no log-line assertion
 *
 * `runner.rs::emit_result` deliberately SWALLOWS the cancel error:
 * when the eval result matches `ErrorTerminated(_)` or its message
 * contains `脚本已停止`, `emit_result` skips the `script-log` event
 * entirely (both stdout and stderr). So the log-line surface is
 * empty on cancel — the only observable signal a spec can pin on
 * is the frontend button toggle. Which is what we do here.
 *
 * If a future change makes emit_result emit a cancel line
 * (unlikely — the current suppression is deliberate), extend this
 * spec with a log assertion.
 *
 * # Why 30 s in `sleep.rhai` and 20 s waits here
 *
 * `sleep(30.0)` gives us a comfortable window to observe the running
 * state. Every `waitUntil` here is 20 s: enough headroom for slow CI
 * runners without spilling into the sleep-expiry side. If sleep ever
 * fires legitimately (no click, no cancel) the fixture prints
 * `[sleep] exiting ...` — which this spec deliberately does NOT
 * assert on, so a mistimed run just fails on the "stop button
 * clickable" wait instead of surfacing a confusing double-signal.
 */
import DeviceGridPage from '../pageobjects/DeviceGridPage';
import ScriptPanelPage from '../pageobjects/ScriptPanelPage';

describe('stop-script — Stop button cancels a running Rhai script', () => {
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
        const runBefore = await ScriptPanelPage.runBtn;
        await runBefore.waitForClickable({ timeout: 20_000 });
        // Stop button MUST NOT exist yet — we're not running.
        // (The `<button>` for Run and Stop are the SAME node position
        // in the DOM; only one testid is present at a time, so
        // waitForExist({reverse:true}) on stopBtn is the right check.)
        await ScriptPanelPage.stopBtn.waitForExist({ reverse: true, timeout: 5_000 });

        await runBefore.click();

        // Moment 2 — script is running, Stop button available.
        const stopBtn = await ScriptPanelPage.stopBtn;
        await stopBtn.waitForClickable({ timeout: 20_000 });
        // Symmetric check: Run button gone while running.
        await ScriptPanelPage.runBtn.waitForExist({ reverse: true, timeout: 5_000 });

        await stopBtn.click();

        // Moment 3 — Stop click propagates → `stopping` (Stop disabled, Run
        // still hidden) → Rust per-run supervisor emits `script-stopped`
        // after all device tasks settled and cleaned up → `stopped` →
        // Stop unmounts, Run remounts. Unlike the old unconditional
        // `setCurrentRun({status:'stopped'})`, the button now only flips
        // after the backend confirms the run actually terminated.
        const runAfter = await ScriptPanelPage.runBtn;
        await runAfter.waitForClickable({ timeout: 20_000 });
        await ScriptPanelPage.stopBtn.waitForExist({ reverse: true, timeout: 5_000 });
    });
});
