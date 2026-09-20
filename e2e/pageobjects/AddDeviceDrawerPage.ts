/**
 * Page Object for MultiToolbar's "Add device" drawer.
 *
 * The drawer is closed by default; `open()` clicks the toolbar
 * trigger and returns once the wireless-connect form is interactable.
 * Callers then use the `connect*` / `pair*` getters to interact with
 * the two forms.
 *
 * Both forms fire IPC commands (`adb_connect` / `adb_pair`) whose
 * observable failure surface is the LogPanel — the drawer itself
 * does not render inline errors. See `connect-fail.spec.ts` and
 * `pair-fail.spec.ts` for the assertion pattern (open the log tab
 * AFTER the command, then substring-match on IP + fake-adb literal).
 */
import { testIds } from '../helpers/testids';

class AddDeviceDrawerPage {
    /**
     * Click the toolbar "Add device" button. Waits for the button to
     * become clickable — its disabled state is bound to
     * `apiKeyValid`, which `MultiDeviceProvider` OR-derives to `true`
     * under `isE2E()` (see `src/services/e2e.ts` +
     * ADR-010 §"Frontend e2e branches"), so the button is enabled
     * once React's second mount finishes.
     */
    async open() {
        const btn = await $(`[data-testid="${testIds.addDeviceBtn}"]`);
        await btn.waitForClickable({ timeout: 30_000 });
        await btn.click();
    }

    get connectIpInput() {
        return $(`[data-testid="${testIds.connectIpInput}"]`);
    }

    get connectBtn() {
        return $(`[data-testid="${testIds.connectBtn}"]`);
    }

    get pairIpInput() {
        return $(`[data-testid="${testIds.pairIpInput}"]`);
    }

    get pairCodeInput() {
        return $(`[data-testid="${testIds.pairCodeInput}"]`);
    }

    get pairBtn() {
        return $(`[data-testid="${testIds.pairBtn}"]`);
    }

    /**
     * Click the drawer's close (X) button and wait for the drawer
     * (and its z-40 backdrop) to unmount. Callers that need to
     * interact with UI behind the drawer — like the bottom panel's
     * log tab — MUST call this AFTER triggering the connect/pair
     * command but BEFORE reaching for the LogPanel.
     */
    async close() {
        const btn = await $(`[data-testid="${testIds.addDeviceClose}"]`);
        await btn.waitForClickable({ timeout: 30_000 });
        await btn.click();
        // Wait for the close button itself to leave the DOM, which
        // is the truest signal the drawer has unmounted (the input
        // testids also disappear, but Close is the only element
        // whose sole presence-purpose is "drawer open").
        await btn.waitForExist({ reverse: true, timeout: 30_000 });
    }
}

export default new AddDeviceDrawerPage();
