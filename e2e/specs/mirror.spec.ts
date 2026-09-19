/**
 * `mirror.spec.ts` — asserts the mirror error surface.
 *
 * # What this covers
 *
 * `DeviceStream` (`src/components/group/DeviceStream.tsx`) auto-runs
 * `startMirrorStream` on every visible online device card. In e2e
 * mode the fake-scrcpy binary responds to `--version` but has no
 * accompanying `scrcpy-server.jar` next to it — so
 * `ScrcpyServer::locate()` returns `AppError::BinaryNotFound(...)`
 * and the promise rejects with `{ kind: 'binaryNotFound', ... }`.
 *
 * Prior to the DOM-surfacing change in `DeviceStream.tsx`, that
 * rejection was silently swallowed by a bare `console.error` catch —
 * the card stayed on the "正在连接..." placeholder forever and there
 * was no signal a test could latch onto. This spec asserts the fixed
 * behaviour: an overlay with `data-testid="mirror-error"` and
 * `data-error-kind="binaryNotFound"` appears on every visible online
 * card.
 *
 * # Regression value
 *
 * If a future change makes `startMirrorStream` swallow BinaryNotFound
 * (or any other AppError) silently again — e.g. by re-introducing a
 * bare `.catch(console.error)` in DeviceStream, or by mapping the
 * error to `Ok(...)` on the Rust side — this spec fails. That is the
 * whole reason the surface exists.
 */
import DeviceGridPage from '../pageobjects/DeviceGridPage';
import { testIds } from '../helpers/testids';

describe('mirror error surface', () => {
    it('shows mirror-error overlay on both online cards when scrcpy-server jar is missing', async () => {
        // Boot sanity: both fake devices reach the grid.
        await DeviceGridPage.grid.waitForExist({ timeout: 30_000 });
        await DeviceGridPage.waitForDeviceCount(2);

        // DeviceStream lives inside each card and auto-starts on
        // IntersectionObserver visibility flip. With the default
        // fake-adb fixture (two online devices) both cards mount
        // DeviceStream → both call startMirrorStream → both reject
        // with binaryNotFound.
        const overlaySelector = `[data-testid="${testIds.mirrorError}"]`;
        await browser.waitUntil(
            async () => {
                const found = await browser.$$(overlaySelector);
                return (await found.length) >= 2;
            },
            {
                timeout: 30_000,
                timeoutMsg:
                    'expected [data-testid="mirror-error"] overlay to appear on both device cards',
            },
        );

        // Verify each overlay carries the expected AppError kind.
        // Anything other than "binaryNotFound" here would mean the
        // failure path shifted (e.g. adb spawn started failing first)
        // — worth investigating rather than papering over with a
        // permissive matcher.
        const overlays = await browser.$$(overlaySelector);
        for (const overlay of overlays) {
            const kind = await overlay.getAttribute('data-error-kind');
            expect(kind).toBe('binaryNotFound');
        }
    });
});
