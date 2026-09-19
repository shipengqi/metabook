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

    get cards() {
        return $$('[data-testclass="device-card"]');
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
