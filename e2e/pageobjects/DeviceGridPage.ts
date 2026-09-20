/**
 * Page Object for the device grid.
 *
 * `cards` uses `data-testclass="device-card"` (the shared class marker
 * on every card), while `cardOf(serial)` uses the per-instance testid.
 * Keep both — specs use `cards` for "how many", `cardOf` for "the one
 * with this serial".
 */
import { testIds } from '../helpers/testids';

class DeviceGridPage {
    get grid() {
        return $(`[data-testid="${testIds.deviceGrid}"]`);
    }

    /**
     * Empty-state placeholder rendered when the frontend has zero
     * devices in its list. Mutually exclusive with `grid`: exactly
     * one of the two is present in the DOM at any time. Specs that
     * expect zero devices MUST wait on this rather than on `grid`.
     */
    get emptyMarker() {
        return $(`[data-testid="${testIds.deviceGridEmpty}"]`);
    }

    get cards() {
        return $$('[data-testclass="device-card"]');
    }

    /**
     * Cards whose DeviceCard renders `data-device-status="offline"`.
     * `DeviceCard.tsx:136` emits this unconditionally on the root
     * card <div>, so the selector is stable across mount cycles.
     * Used by mixed-devices.spec.ts to pin "exactly one offline".
     */
    get offlineCards() {
        return $$('[data-testclass="device-card"][data-device-status="offline"]');
    }

    cardOf(serial: string) {
        return $(`[data-testid="${testIds.deviceCardOf(serial)}"]`);
    }

    /**
     * Wait for at least `n` device cards to render. Default timeout
     * matches `boot.spec.ts`'s original inline `waitUntil` value so
     * refactoring is behaviour-preserving.
     */
    async waitForDeviceCount(n: number, timeout = 20_000) {
        await browser.waitUntil(async () => (await this.cards.length) >= n, {
            timeout,
            timeoutMsg: `expected >= ${n} device cards to render`,
        });
    }
}

export default new DeviceGridPage();
