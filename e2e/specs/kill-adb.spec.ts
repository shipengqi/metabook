/**
 * `kill-adb.spec.ts` — MultiToolbar "Kill ADB" flow (UI-only assertion).
 *
 * # Fixture
 *
 * `default` — this spec doesn't care about `adb devices` output,
 * only that the button opens a modal, the confirm button fires
 * `kill_adb`, and the modal unmounts without wedging the UI.
 *
 * # What this covers
 *
 * The two-step confirm flow wired up in
 * `src/components/multi/MultiToolbar.tsx`:
 *
 *   1. Click `kill-adb-btn` → `showKillConfirm = true`, `ThemedModal`
 *      renders and shows `kill-adb-confirm` (via `actionTestid` prop
 *      added in PR-G1).
 *   2. Click `kill-adb-confirm` → `handleKillAdb` fires
 *      (`tauri.killAdb(...)` → fake-adb `kill-server` → silent
 *      success, then `scrcpy.refreshDevices()`), the modal closes,
 *      and the toolbar button is interactable again.
 *
 * # What this does NOT cover
 *
 * The registry-level side effect of `kill_adb` (the daemon process
 * being terminated). fake-adb's `kill-server` is a no-op, and the
 * subsequent `adb devices` still returns the default two devices —
 * so a "grid goes empty" assertion is not observable without a
 * fake-adb change (deferred; see the plan `不做的事` block). What we
 * DO assert here is that the IPC round trip completes and the UI
 * returns to steady state — which is what a regression in the
 * ThemedModal `actionTestid` wiring or the `handleKillAdb` callback
 * would break.
 *
 * # Modal literal — deliberately absent
 *
 * We do not assert on the modal's title/body text. Those come from
 * `t('sidebar.killAdb')` / `t('sidebar.killAdbTitle')` — assertions
 * on translated strings are exactly what testids.ts's docblock warns
 * against. The testids alone give us structural evidence.
 */
import DeviceGridPage from '../pageobjects/DeviceGridPage';
import { testIds } from '../helpers/testids';

describe('kill-adb — MultiToolbar confirm flow', () => {
    it('opens the confirm modal, fires kill_adb, and returns to steady state', async () => {
        // Boot sanity — grid must exist so we know MultiToolbar
        // rendered (both live under `<MultiDeviceView>`).
        await DeviceGridPage.grid.waitForExist({ timeout: 30_000 });
        await DeviceGridPage.waitForDeviceCount(2);

        // Step 1 — click the toolbar button, wait for the confirm
        // button to mount inside the ThemedModal.
        const toolbarBtn = await $(`[data-testid="${testIds.killAdb}"]`);
        await toolbarBtn.waitForClickable({ timeout: 30_000 });
        await toolbarBtn.click();

        const confirmBtn = await $(`[data-testid="${testIds.killAdbConfirm}"]`);
        await confirmBtn.waitForClickable({ timeout: 30_000 });

        // Step 2 — click confirm. `handleKillAdb` awaits
        // `tauri.killAdb(...)` then calls `refreshDevices()`. Both
        // are fire-and-forget from the modal's perspective — the
        // modal is closed by `onAction` finishing, which triggers
        // `onClose` inside ThemedModal.
        await confirmBtn.click();

        // Confirm button must leave the DOM (modal unmounted).
        await confirmBtn.waitForExist({ reverse: true, timeout: 30_000 });

        // Steady state — the toolbar button is still there and
        // clickable (i.e. the app didn't crash / freeze on the IPC).
        // This is the "UI still alive" check that would catch a
        // regression turning `handleKillAdb` into a throw.
        await toolbarBtn.waitForClickable({ timeout: 30_000 });

        // Grid still renders. fake-adb returns the same two devices
        // to the follow-up `refreshDevices()`, so the count stays 2.
        await DeviceGridPage.waitForDeviceCount(2);
    });
});
