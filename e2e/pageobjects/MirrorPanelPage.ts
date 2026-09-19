/**
 * Page Object for the per-device mirror canvas rendered by
 * `DeviceStream` inside `DeviceCard`.
 *
 * The canvas exists as soon as the card mounts, but the control
 * socket isn't reachable until `start_mirror_stream` has finished
 * BOTH TCP connections (video + control) and pumped the video meta
 * header — at which point `DeviceStream` flips `data-stream-ready`
 * from `"false"` to `"true"`. Specs MUST call `waitForReady` before
 * dispatching input, otherwise `send_touch` rejects with
 * `AppError::DeviceNotConnected` (registry has no entry yet).
 *
 * Kept intentionally minimal: `mirror-input.spec.ts` reads the daemon
 * jsonl for round-trip assertion, so this page object only owns
 * canvas presence/readiness. Add a click helper here if a future spec
 * needs to exercise the interactive (solo/drawer) canvas path.
 */
import { testIds } from '../helpers/testids';

class MirrorPanelPage {
    canvasOf(serial: string) {
        return $(`[data-testid="${testIds.mirrorCanvasOf(serial)}"]`);
    }

    /**
     * Wait for the per-device canvas to render AND for the video meta
     * header to have landed (`data-stream-ready="true"`).
     *
     * Timeout defaults to 30s to cover the peek-probe budget on
     * `ScrcpyServer::start` (15s) plus WebView2 render latency on the
     * cold CI runner. Cost of a false positive is bounded to the
     * timeout value.
     */
    async waitForReady(serial: string, timeout = 30_000) {
        const canvas = this.canvasOf(serial);
        await canvas.waitForExist({ timeout });
        await browser.waitUntil(
            async () => (await canvas.getAttribute('data-stream-ready')) === 'true',
            {
                timeout,
                timeoutMsg: `mirror-canvas-${serial} never signalled data-stream-ready="true"`,
            },
        );
    }
}

export default new MirrorPanelPage();
