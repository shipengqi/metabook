/**
 * `mirror-input.spec.ts` — asserts the full mirror-input round-trip:
 *
 *   frontend `invoke('send_touch', ...)`
 *     → Rust `send_touch` command
 *     → `broadcast::Sender<ScrcpyControlMsg>` in `DeviceRegistry`
 *     → writer task encodes InjectTouchEvent frame
 *     → TCP write to the control socket bound by fake-adb's daemon
 *     → daemon decodes and appends a JSON line to
 *       `%TEMP%\fake-scrcpy-events.jsonl`
 *
 * # Fixture: sibling scrcpy-server jar PRESENT
 *
 * `wdio.conf.ts::beforeSession` copies `e2e/fake-bins/scrcpy-server`
 * into `FAKE_BIN_DIR` for this spec (see `specsNeedSiblingJar`). With
 * the jar present, `ScrcpyServer::locate` succeeds and
 * `start_mirror_stream` runs to completion — daemon accepts both
 * connections, video meta lands, `DeviceStream` flips
 * `data-stream-ready="true"`, and the control socket is registered in
 * `DeviceRegistry`. Only then can `send_touch` route a frame through.
 *
 * `mirror.spec.ts` runs with the jar ABSENT and continues to guard the
 * BinaryNotFound surface — the two specs are the two halves of the
 * same product code, split by fixture per handover §3.1.
 *
 * # Why not click the canvas
 *
 * The card-embedded `DeviceStream` renders with `interactive={false}`
 * (see `DeviceCard.tsx`), which nulls out the mouse handlers. The
 * interactive canvas lives in the `DeviceControlWindow` route, opened
 * via `open_device_window` — a NEW webview window that wdio's session
 * won't be attached to. Dispatching `send_touch` directly through
 * `invoke` exercises the same Rust → control-socket chain without the
 * multi-window driver dance; the DOM → invoke binding on the
 * interactive canvas is covered by the Vitest suite.
 *
 * # Why not assert on the exact byte-for-byte encoding
 *
 * The daemon parser (see `fake-adb/src/main.rs::run_socket_daemon`)
 * already validated the wire format when it accepted 32 bytes and
 * pulled the ints out — asserting on `type: 'InjectTouchEvent'` +
 * action codes here is enough regression signal without duplicating
 * the parser's job. Bit-level assertions belong in a Rust unit test
 * next to `scrcpy/control_msg.rs`, not an e2e.
 */
import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import DeviceGridPage from '../pageobjects/DeviceGridPage';
import MirrorPanelPage from '../pageobjects/MirrorPanelPage';

// Kept in sync with `e2e/fake-bins/fake-adb/src/main.rs::jsonl_path`
// (which resolves TEMP/TMP → /tmp fallback). wdio.conf.ts clears this
// file in beforeSession, so a non-empty read here proves the daemon
// received our frames THIS session.
const DAEMON_JSONL = path.join(os.tmpdir(), 'fake-scrcpy-events.jsonl');

// Motion action byte in the wire format (mirror of
// `MotionEventAction` in `src-tauri/src/scrcpy/motion_event.rs`).
// Only the values the spec asserts on need to exist here.
const ACTION_DOWN = 0;
const ACTION_UP = 1;

interface TouchFrame {
    type: 'InjectTouchEvent';
    action: number;
    pointer_id: number;
    x: number;
    y: number;
    w: number;
    h: number;
}

/** Read the daemon jsonl. Returns `[]` when the daemon hasn't emitted
 *  yet or the file doesn't exist. Never throws — the spec's own
 *  `waitUntil` will retry until frames land or time out. */
function readDaemonFrames(): TouchFrame[] {
    if (!fs.existsSync(DAEMON_JSONL)) return [];
    const raw = fs.readFileSync(DAEMON_JSONL, 'utf8').trim();
    if (!raw) return [];
    return raw
        .split('\n')
        .filter(Boolean)
        .map(line => JSON.parse(line) as TouchFrame);
}

/**
 * Fire `send_touch` from inside the WebView2 context via
 * `window.__TAURI_INTERNALS__.invoke` — the same low-level entry
 * point `@tauri-apps/api/core::invoke` uses. Awaits the invoke
 * promise so a Rust-side rejection surfaces in the spec (returned as
 * an object with `kind` when it's an AppError).
 */
async function invokeSendTouch(device: string, x: number, y: number): Promise<void> {
    // executeAsync callback pattern: last argument is `done` which we
    // resolve with a plain object (executeAsync serialises the value
    // back to Node). We stringify errors so the AppError shape crosses
    // the boundary intact for the spec to inspect if needed.
    const result = await browser.executeAsync(
        `
        var done = arguments[arguments.length - 1];
        var device = arguments[0];
        var x = arguments[1];
        var y = arguments[2];
        try {
            var invoke = window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke;
            if (!invoke) {
                done({ ok: false, message: 'window.__TAURI_INTERNALS__.invoke missing' });
                return;
            }
            invoke('send_touch', { device: device, x: x, y: y })
                .then(function () { done({ ok: true }); })
                .catch(function (e) {
                    done({
                        ok: false,
                        kind: e && e.kind,
                        message: (e && (e.message || String(e))) || 'unknown',
                    });
                });
        } catch (e) {
            done({ ok: false, message: String(e) });
        }
        `,
        device,
        x,
        y,
    );
    const r = result as { ok: boolean; kind?: string; message?: string };
    if (!r.ok) {
        throw new Error(`send_touch failed: kind=${r.kind ?? '<none>'} msg=${r.message ?? ''}`);
    }
}

describe('mirror input round-trip', () => {
    it('emits InjectTouchEvent frame to the control socket on send_touch invoke', async () => {
        // ── Stage 1: boot the app + reach the device grid ────────────
        await DeviceGridPage.grid.waitForExist({ timeout: 30_000 });
        await DeviceGridPage.waitForDeviceCount(2);

        const serial = 'emulator-5554';

        // ── Stage 2: wait for mirror to complete on this device ──────
        // `waitForReady` gates on `data-stream-ready="true"`, which
        // DeviceStream sets after `startMirrorStream` resolves AND
        // the video meta header lands. Once that flips, the control
        // socket is registered in `DeviceRegistry` — send_touch has
        // a live sender to fan out to.
        await MirrorPanelPage.waitForReady(serial);

        // ── Stage 3: fire a tap through invoke ───────────────────────
        // `send_touch` internally writes DOWN + UP frames 50ms apart,
        // so one call is enough to prove the round-trip.
        await invokeSendTouch(serial, 100, 200);

        // ── Stage 4: assert the daemon recorded the frame ────────────
        // The daemon writes synchronously (flushes each line) so the
        // frame should appear within a short window after invoke
        // resolves — the only delay is the 50ms sleep between DOWN
        // and UP inside send_touch. 10s is a generous ceiling for CI.
        await browser.waitUntil(
            () => readDaemonFrames().some(f => f.type === 'InjectTouchEvent'),
            {
                timeout: 10_000,
                interval: 200,
                timeoutMsg:
                    `no InjectTouchEvent frame observed in ${DAEMON_JSONL} after send_touch`,
            },
        );

        const frames = readDaemonFrames();
        const touches = frames.filter(f => f.type === 'InjectTouchEvent');
        // `send_touch` should have produced BOTH a DOWN and an UP. If
        // only DOWN arrives, the writer task is dropping frames on
        // socket back-pressure; if only UP arrives, something in the
        // Rust command reordered the sends.
        const downs = touches.filter(t => t.action === ACTION_DOWN);
        const ups = touches.filter(t => t.action === ACTION_UP);
        expect(downs.length).toBeGreaterThanOrEqual(1);
        expect(ups.length).toBeGreaterThanOrEqual(1);

        // Coordinates: fake-adb daemon reports (1080, 2400) dims via
        // its synthesized session header — send_touch on the Rust
        // side passes x/y through unchanged when called with absolute
        // integer coordinates (see `send_touch` body). We asked for
        // (100, 200) → both DOWN and UP should carry those exact
        // values. Regression signal if the wire encoding ever loses
        // the LSB or flips endianness (daemon reads big-endian i32).
        expect(downs[0].x).toBe(100);
        expect(downs[0].y).toBe(200);
    });
});
