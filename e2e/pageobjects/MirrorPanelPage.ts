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
     * The wait is a race: EITHER `data-stream-ready="true"` (success),
     * OR a `[data-testid="mirror-error"]` overlay appears (failure —
     * `start_mirror_stream` rejected). Without the error branch, a
     * failed mirror start looks identical to a slow one and always
     * hits the outer timeout — the CI log then only says "never
     * signalled ready", forcing an artifact download to learn the
     * actual AppError kind. Throwing immediately with the error kind
     * + message keeps the failure diagnostic self-contained.
     *
     * Timeout defaults to 30s to cover the peek-probe budget on
     * `ScrcpyServer::start` (15s) plus WebView2 render latency on the
     * cold CI runner. Cost of a false positive is bounded to the
     * timeout value.
     */
    async waitForReady(serial: string, timeout = 30_000) {
        const canvas = this.canvasOf(serial);
        await canvas.waitForExist({ timeout });

        // The overlay is scoped to the DeviceStream sub-tree so a
        // selector like `[data-testid="mirror-error"]` picks it up
        // regardless of card layout. We ignore overlays on OTHER
        // cards (a common e2e fixture has two devices; if
        // emulator-5556's mirror fails, that's not this spec's
        // problem — the assertion is per-serial).
        //
        // WDIO's chainable element supports `.parentElement()` but
        // it's brittle across DOM changes; a simpler XPath ancestor
        // check keeps the failure diagnostic to the same card the
        // canvas belongs to.
        const errorOverlayForThisCanvas = async (): Promise<
            { kind: string | null; message: string } | null
        > => {
            const overlay = await canvas.$(
                './ancestor::*[@data-testclass="device-card"]//*[@data-testid="mirror-error"]',
            );
            if (!(await overlay.isExisting())) return null;
            const kind = await overlay.getAttribute('data-error-kind');
            const message = await overlay.getText();
            return { kind, message };
        };

        // Widen through a mutable ref so TS doesn't narrow the outer
        // binding to `never` after the closure captures it — the flow
        // analysis can't see that the browser.waitUntil callback runs
        // and mutates `.current` before the read below.
        const errorRef: { current: { kind: string | null; message: string } | null } = {
            current: null,
        };

        try {
            await browser.waitUntil(
                async () => {
                    // Fast-path: success flag flipped.
                    if ((await canvas.getAttribute('data-stream-ready')) === 'true') {
                        return true;
                    }
                    // Fast-fail: mirror rejected. Capture the snapshot
                    // (kind + message) for the throw below; return
                    // true to break the wait, then let the outer code
                    // raise a specific error.
                    const err = await errorOverlayForThisCanvas();
                    if (err) {
                        errorRef.current = err;
                        return true;
                    }
                    return false;
                },
                {
                    timeout,
                    timeoutMsg: `mirror-canvas-${serial} never signalled data-stream-ready="true" (no mirror-error overlay either — mirror is stuck without a resolved outcome)`,
                },
            );
        } catch (e) {
            // Re-throw with a bit more shape if this is the timeoutMsg
            // path (no error overlay yet). WDIO wraps the message but
            // preserves it; nothing else needed.
            throw e;
        }

        if (errorRef.current) {
            throw new Error(
                `mirror-canvas-${serial} failed to become ready: mirror-error kind=${errorRef.current.kind ?? '<none>'} message=${errorRef.current.message.trim()}`,
            );
        }
    }
}

export default new MirrorPanelPage();
