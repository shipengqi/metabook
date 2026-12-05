use std::collections::HashMap;
use std::sync::Arc;
use parking_lot::Mutex;

use tauri::{State, Manager, Emitter};
use crate::domain::adb::{AdbBridge, SystemAdb};
use crate::domain::registry::{CleanupScope, DeviceRegistry, MirrorSlotEntry};
use crate::scrcpy::control_msg::ScrcpyControlMsg;
use crate::scrcpy::control_socket::ControlSocket;
use crate::scrcpy::constant::{MotionEventAction, MotionEventButtons, Keycode, KeyEventAction, MetaState};
use crate::domain::scrcpy_server::{ScrcpyServer, ServerOpts, Session};
use crate::error::{AppError, AppResult};
use tokio::net::TcpStream;
use tokio::time::{timeout, Duration};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;
use super::get_binary_path;

/// Emit a `[mirror]` diagnostic to the process-wide log sink.
///
/// The sink forwards to BOTH the launching terminal and the frontend
/// `scrcpy-log` event (see `domain/log_sink.rs` + `lib.rs` setup), so
/// read-stream failures like `read header failed: early eof` are
/// visible in the client's 「系统日志」 panel instead of only in the
/// backend console. Previously these were bare `eprintln!` calls —
/// invisible to anyone watching the UI.
#[inline]
fn mlog(device: &str, msg: impl std::fmt::Display) {
    crate::domain::log_sink::emit(format!("[mirror] {} {}", device, msg));
}

/// Hard ceiling for one video access unit read off the wire.
///
/// `size` in the 12-byte packet header is a `u32` (up to 4 GiB) and is
/// immediately handed to `Vec::resize`. Without a cap, a desynchronised
/// or corrupted stream can make us allocate gigabytes in a single step.
/// Real scrcpy frames are far below this: 8 Mbps @ 60 fps averages ~17 KiB,
/// and even a 4K keyframe burst stays under a couple of MiB.
const MAX_FRAME_BYTES: usize = 32 * 1024 * 1024;

/// Clamp a normalised `[0,1]` coordinate coming from the frontend.
///
/// `NaN` used to silently become `0` via the float→int cast; infinities
/// produced out-of-range coordinates. Both are now pinned to a valid
/// endpoint instead of producing arbitrary touch positions.
#[inline]
fn norm_ratio(v: f32) -> f32 {
    if !v.is_finite() { return 0.0; }
    v.clamp(0.0, 1.0)
}

// PR-18 follow-up: the private helpers in this module used to
// return `Result<_, String>` and rely on a `classify_mirror_error`
// prefix-matching seam at the command boundary. That classifier
// has been removed — each error site now constructs the specific
// `AppError` variant directly (SpawnFailed / AdbCli / Timeout /
// ScrcpyProtocol / BinaryNotFound). See `start_server_and_connect`
// and `start_mirror_stream_inner` for the mapping in situ.
//
// PR-12: the "start scrcpy-server" pipeline (push jar → allocate
// port → adb forward → spawn shell → peek-probe connect, ~190
// duplicated lines) is now `ScrcpyServer::start` in
// `crate::domain::scrcpy_server`. The two functions below diverge
// only *after* they hold a `Session` — headless uses the sole TCP
// as control; mirror opens a second TCP for control and reads the
// video codec preamble on the first.

/// Get device screen size via `adb shell wm size`.
///
/// PR-11b: routes through `AdbBridge::shell_output`. Signature swapped
/// from `(device, adb_path)` to `(adb, device)` because the bridge
/// carries the resolved path internally.
async fn get_device_size(adb: &SystemAdb, device: &str) -> (u32, u32) {
    let output = adb.shell_output(device, "wm size").await;
    if let Ok(o) = output {
        let text = String::from_utf8_lossy(&o.stdout);
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("Physical size: ") {
                let mut parts = rest.trim().split('x');
                if let (Some(w), Some(h)) = (parts.next(), parts.next()) {
                    if let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.parse::<u32>()) {
                        return (w, h);
                    }
                }
            }
        }
    }
    (1080, 1920) // fallback
}

/// Tear down a mirror-server whose handshake failed after `server.start()`
/// already allocated an `adb forward`.
///
/// `DeviceRegistry::evict_and_shutdown` only removes the forward when a
/// control socket is present (it reads the port off the socket). Every
/// failure below happens *before* the control socket is registered, so
/// without this helper each retry leaks one forward rule — eventually
/// exhausting the device's forward table.
async fn abort_mirror_start(
    registry: &DeviceRegistry,
    bridge: &std::sync::Arc<dyn crate::domain::adb::AdbBridge>,
    device: &str,
    port: u16,
) {
    let _ = registry
        .evict_and_shutdown(bridge, device, CleanupScope::MIRROR_SERVER)
        .await;
    let _ = bridge.forward_remove(device, port).await;
}

/// Start scrcpy-server directly via adb shell (no scrcpy client), then connect as the sole client.
/// This avoids the race condition where the scrcpy client connects before Rust can.
///
/// PR-11b: takes a concrete `&SystemAdb` (not `&Arc<dyn AdbBridge>`)
/// because the `spawn_shell` call at the end keeps a `tokio::process::Child`
/// alive — `Child` isn't `dyn`-friendly (see ADR-008 §Amendment PR-11b).
/// Mirror.rs is production-only; no mockability lost.
async fn start_server_and_connect(
    registry: &DeviceRegistry,
    adb: &SystemAdb,
    device: &str,
    headless: bool,
) -> AppResult<()> {
    // PR-12: the push-jar / find-port / adb-forward / spawn-shell /
    // peek-probe pipeline lives in `ScrcpyServer::start`. See
    // `domain/scrcpy_server.rs` for the error-variant mapping.
    let scrcpy_bin = get_binary_path("scrcpy", None);
    let server = ScrcpyServer::locate(adb.clone(), &scrcpy_bin)?;
    let session = server
        .start(
            device,
            &ServerOpts {
                log_level: "info",
                video: false,
                audio: false,
                control: true,
                tunnel_forward: true,
                cleanup: false,
                send_dummy_byte: false,
                send_device_meta: false,
                power_on: false,
                video_codec: None,
                max_size: None,
                max_fps: None,
                video_bit_rate_bps: None,
                lock_video_orientation: None,
                stay_awake: false,
                keep_active: false,
                screen_off_timeout_zero: false,
            },
        )
        .await?;
    let Session { port, tcp: stream, server_child, .. } = session;

    // Store the server process so it gets cleaned up later.
    // PR-14c: the pre-refactor `__headless__<serial>` prefix key is now
    // encoded in the `DeviceSlot::headless_server` field.
    registry.insert_headless_child(device, server_child);

    let (read_half, write_half) = stream.into_split();

    let (tx, rx) = broadcast::channel::<ScrcpyControlMsg>(64);
    let (width, height) = get_device_size(adb, device).await;
    let (actual_width, actual_height) = (width, height);
    let device_log = device.to_string();
    // PR-14c: writer task self-evicts through the registry (was
    // `Arc::clone(&state.sockets)` pre-refactor). `DeviceRegistry` is
    // itself `Arc`-backed so a clone is cheap.
    let registry_w = registry.clone();

    // Unique id for this session so the writer task only evicts its own socket,
    // not a newer session's socket that was inserted after this one was killed.
    let session_id: u64 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;

    // Keep reading so server stays alive
    let read_token = CancellationToken::new();
    let read_token_child = read_token.clone();
    let read_device_log = device_log.clone();
    // Mirror the video-path reader: when the server drops the control
    // connection the socket must be evicted, otherwise `has_control()`
    // stays true forever and `ensure_control_socket` keeps skipping
    // setup while every tap/swipe silently goes nowhere. The session_id
    // guard prevents an old, cancelled reader from evicting a newer
    // socket that replaced it.
    let registry_r = registry.clone();
    tokio::spawn(async move {
        use tokio::io::AsyncReadExt;
        let mut rh = read_half;
        let mut buf = [0u8; 256];
        loop {
            tokio::select! {
                _ = read_token_child.cancelled() => break,
                result = rh.read(&mut buf) => match result {
                    Ok(0) | Err(_) => {
                        eprintln!("[control-reader] {} server closed connection", read_device_log);
                        if registry_r.with_control(&read_device_log, |s| s.session_id)
                            == Some(session_id)
                        {
                            let _ = registry_r.evict_control(&read_device_log);
                        }
                        break;
                    }
                    Ok(_) => {}
                }
            }
        }
    });

    tokio::spawn(async move {
        use tokio::io::AsyncWriteExt;
        let mut wh = write_half;
        let mut rx = rx;
        loop {
            match rx.recv().await {
                Ok(msg) => {
                    let data: Vec<u8> = msg.into();
                    if let Err(e) = wh.write_all(&data).await {
                        eprintln!("[control-writer] {} TCP write failed: {}", device_log, e);
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => {
                    eprintln!("[control-writer] {} channel error: {:?}", device_log, e);
                    break;
                }
            }
        }
        // Only evict if the socket we see under the key still has our
        // session_id — a newer session may have replaced it after we
        // were killed but before we noticed.
        if registry_w.with_control(&device_log, |s| s.session_id) == Some(session_id) {
            eprintln!("[control-writer] {} writer task exiting, evicting socket", device_log);
            let _ = registry_w.evict_control(&device_log);
        } else {
            eprintln!("[control-writer] {} writer task exiting, socket already replaced", device_log);
        }
        let _ = wh.shutdown().await;
    });

    if let Some(old) = registry.insert_control(device, ControlSocket {
        tx: tx.clone(),
        width,
        height,
        actual_width,
        actual_height,
        headless,
        session_id,
        forward_port: port,
        read_token,
    }) {
        // A replaced socket's reader must stop: otherwise it keeps
        // draining the old TCP stream and (now that readers self-evict)
        // could race with the new session's socket.
        old.read_token.cancel();
    }
    eprintln!("[group] {} headless socket registered (port={} size={}x{})", device, port, width, height);

    Ok(())
}

/// Disconnect and remove the control socket for `device`.
///
/// PR-11b: `custom_path` is preserved in the IPC signature (frontend
/// still passes it) but is unused — the process-wide `AdbState`
/// bridge in Tauri State owns the adb path. Real work is delegated
/// to `DeviceRegistry::evict_and_shutdown` which uses the bridge.
#[tauri::command]
pub async fn disconnect_control(
    registry: State<'_, DeviceRegistry>,
    adb: State<'_, crate::domain::adb::AdbState>,
    device: String,
    custom_path: Option<String>,
) -> AppResult<()> {
    // PR-11a: `custom_path` is now definitively unused — the
    // registry-managed bridge owns the adb path. Kept in the IPC
    // signature (frozen surface) so the frontend contract doesn't
    // shift; consumed with `let _ = &custom_path` for clarity.
    let _ = &custom_path;
    let _ = registry
        .evict_and_shutdown(
            &adb,
            &device,
            CleanupScope::CONTROL | CleanupScope::HEADLESS_SERVER,
        )
        .await;
    Ok(())
}

/// Ensure the control socket for `device` is alive, starting a headless
/// scrcpy-server if not. Called from every Rhai binding that sends HID
/// events (tap/swipe/press/type_text/…) — extracted from what used to be
/// a 10-line preamble copied into 16 different closures (§2.4).
///
/// Idempotent: if a control socket already exists, this is a cheap
/// registry lookup with no side effects.
pub(crate) async fn ensure_control_alive_with_app(
    app: &tauri::AppHandle,
    device: &str,
) -> AppResult<()> {
    let registry = app.state::<DeviceRegistry>();
    // Hold the per-device start lock across the whole check → evict →
    // spawn sequence. Without it, two concurrent callers (e.g. two Rhai
    // bindings on the same device, or the group-control window fan-out
    // racing a script) both see `has_control == false`, both push a jar
    // and spawn a server; the loser's `insert_headless_child` silently
    // drops its `Child`, whose `kill_on_drop` then kills a server whose
    // control socket may already have been registered.
    //
    // No deadlock: `start_mirror_stream` is the only other holder and
    // never calls back into `ensure_control_alive_with_app`.
    let _start_guard = registry.lock_start(device).await;
    if registry.has_control(device) {
        eprintln!("[group] {} socket already alive, skip setup", device);
        return Ok(());
    }
    eprintln!("[group] {} socket missing, starting headless server...", device);
    let bridge_state = app.state::<crate::domain::adb::AdbState>();
    let bridge: std::sync::Arc<dyn crate::domain::adb::AdbBridge> =
        bridge_state.inner().clone();
    // Sweep any stale headless child left over from a killed session.
    let _ = registry
        .evict_and_shutdown(&bridge, device, CleanupScope::HEADLESS_SERVER)
        .await;
    // PR-11b: `start_server_and_connect` takes a concrete `SystemAdb`
    // (not `&dyn AdbBridge`) because `spawn_shell` returns `Child`.
    // Build a local instance — cheap `Arc<str>` clone under the hood.
    let sys_adb = SystemAdb::new(get_binary_path("adb", None));
    start_server_and_connect(&registry, &sys_adb, device, true).await
}

/// Ensure a headless control socket exists for `device` without starting a
/// video stream. Idempotent: if a socket already exists (e.g. from an active
/// card preview), returns immediately with no side effects.
///
/// Used by the group-control window to guarantee followers have a live
/// control socket without preempting their card previews.
#[tauri::command]
pub async fn ensure_control_socket(
    app: tauri::AppHandle,
    device: String,
) -> AppResult<()> {
    // `ensure_control_alive_with_app` now returns `AppResult<()>`
    // directly (post-PR-18 follow-up). Rhai bindings that reach this
    // helper via `run_control_op` stringify at their own boundary.
    ensure_control_alive_with_app(&app, &device).await
}

#[derive(serde::Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct DeviceStreamConfig {
    pub custom_path: Option<String>,
    pub max_size: Option<u32>,
    pub max_fps: Option<u32>,
    pub bitrate: Option<u32>,
    pub rotation: Option<u32>,
    pub stay_awake: Option<bool>,
    pub keep_active: Option<bool>,
    pub turn_off_screen: Option<bool>,
    pub hid_keyboard: Option<bool>,
    pub hid_mouse: Option<bool>,
}

/// Frames streamed from Rust to the frontend over a per-device tauri::ipc::Channel.
///
/// Uses `serde_bytes` on `Vec<u8>` so Tauri v2 routes it through the binary
/// IPC path (raw bytes, no base64 / no JSON string encoding).
///
/// Format expectations on the payload:
///  * H.264 Annex-B start codes are preserved (matches what scrcpy-server sends).
///  * For keyframes, any preceding config packet (SPS/PPS) is already prepended
///    inside the Rust reader loop — frontend does NOT need to reassemble.
///  * Session/resize events come via `Meta` — width/height only, no payload.
#[derive(serde::Serialize, Clone)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FramePayload {
    /// New / updated stream dimensions. Emitted on first frame and on any
    /// runtime session-header change (rotation, etc.).
    Meta { width: u32, height: u32 },
    /// One encoded video access unit.
    Frame {
        #[serde(with = "serde_bytes")]
        data: Vec<u8>,
        keyframe: bool,
    },
    /// Our stream was preempted by another consumer (e.g. the standalone
    /// control window took over). Frontend should stop decoding and show
    /// a placeholder — it can attempt to resume after `stream-released`.
    Ended,
}

/// Live broadcast-target list for each standalone device-control window,
/// keyed by window label. The `Destroyed` handler is registered once when
/// the window is created, but the window can be navigated to a different
/// master/targets via `eval` later; a snapshot captured at registration
/// would clean up the wrong devices (and leak the new ones).
type SharedTargets = Arc<Mutex<Vec<String>>>;
type WindowTargetMap = Mutex<HashMap<String, SharedTargets>>;

static WINDOW_TARGETS: std::sync::OnceLock<WindowTargetMap> = std::sync::OnceLock::new();

fn window_targets_map() -> &'static WindowTargetMap {
    WINDOW_TARGETS.get_or_init(Default::default)
}

/// Input event sent from the Master canvas to be broadcast to all followers.
///
/// `#[serde(tag = "type")]` makes this an internally-tagged enum; ts-rs
/// (with `serde-compat`) mirrors it as a TS discriminated union, so the
/// frontend can no longer pass an untyped `unknown` to `broadcast_input`.
#[cfg_attr(feature = "export-ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "export-ts", ts(export))]
#[derive(serde::Deserialize, Clone)]
#[serde(tag = "type")]
pub enum GroupInputEvent {
    TouchDown { x: f32, y: f32 },
    TouchMove { x: f32, y: f32 },
    TouchUp   { x: f32, y: f32 },
    Text      { text: String },
    Key       { keycode: String },
}

/// Start streaming video from scrcpy-server for the given device.
///
/// Video frames are pushed to the frontend over the caller-provided
/// `on_frame` Channel as `FramePayload` values — binary IPC, no base64 or
/// JSON serialization on the hot path (Phase 2 §2.1 in the perf plan).
///
/// # Error variants
///
/// Each internal error site constructs its specific `AppError`
/// variant directly (see the `?` and `.map_err(...)` calls in the
/// body). `AppError::ScrcpyStartTimeout(port)` for the server
/// connect timeout, `AdbCli` for adb non-zero exits, `SpawnFailed`
/// for adb spawn failures, `ScrcpyProtocol` for wire-protocol
/// violations, `BinaryNotFound` for missing scrcpy-server.jar.
#[tauri::command]
pub async fn start_mirror_stream(
    app: tauri::AppHandle,
    registry: State<'_, DeviceRegistry>,
    device: String,
    config: DeviceStreamConfig,
    // Binary channel over which frames are pushed to the frontend.
    // The consumer (the DeviceStream component) creates the channel and
    // passes it here; Rust never emits video frames globally anymore.
    on_frame: tauri::ipc::Channel<FramePayload>,
) -> AppResult<(u32, u32)> {
    // `wm size` is a plain adb query with nothing to do with the scrcpy
    // server lifecycle. Do it before taking the start lock so a stop /
    // cleanup request never has to wait for a slow adb call.
    let sys_adb = SystemAdb::new(get_binary_path("adb", config.custom_path.clone()));
    let (actual_w, actual_h) = get_device_size(&sys_adb, &device).await;

    // Serialise the whole preempt → evict → spawn → insert sequence for
    // this device. Two concurrent starts (React StrictMode double-mount
    // in dev, or a card preview racing a standalone control window)
    // would otherwise interleave: the second evicts the first's server
    // before it reads the codec id → `read codec id: early eof` →
    // spurious 「镜像不可用」 even though the second stream succeeded.
    // Held to the end of the function (dropped on every return path);
    // different devices use different mutexes so they still start in
    // parallel.
    let _start_guard = registry.lock_start(&device).await;

    // Preempt any existing stream for this device: notify the old consumer
    // (so a card preview can show a placeholder), then cancel its read loop.
    if let Some(mut entry) = registry.take_stream(&device) {
        if let Some(notify) = entry.notify_preempted.take() {
            notify();
        }
        entry.token.cancel();
    }

    // PR-11b: adb calls route through `SystemAdb`. Concrete type
    // (not `Arc<dyn AdbBridge>`) because `spawn_shell` returns `Child`.
    // Bridge in State for the registry cleanup; local SystemAdb for
    // this function's actual spawns (created before the lock above).
    let bridge_state = app.state::<crate::domain::adb::AdbState>();
    let bridge: std::sync::Arc<dyn crate::domain::adb::AdbBridge> =
        bridge_state.inner().clone();

    // Clean up stale mirror-server process (was `__mirror__<serial>`
    // pre-PR-14; now the explicit `DeviceSlot::mirror_server` field).
    // `evict_and_shutdown` does the `kill().await; wait().await;` for us.
    let _ = registry
        .evict_and_shutdown(&bridge, &device, CleanupScope::MIRROR_SERVER)
        .await;

    // PR-12: push jar / port / forward / spawn / peek-probe collapsed
    // into `ScrcpyServer::start`. tunnel_forward=true means the server
    // does `localServerSocket.accept()` in order (video, control), so
    // the first TCP conn returned in `Session.tcp` is the video stream;
    // the second TCP conn we open below (5s timeout, no peek loop) is
    // the control stream.
    let scrcpy_bin = get_binary_path("scrcpy", None);
    let server = ScrcpyServer::locate(sys_adb.clone(), &scrcpy_bin)?;
    let opts = ServerOpts {
        log_level: "info",
        video: true,
        audio: false,
        control: true,
        tunnel_forward: true,
        cleanup: false,
        send_dummy_byte: false,
        send_device_meta: false,
        power_on: !config.turn_off_screen.unwrap_or(false),
        // Explicitly request H.264 so we never silently get H.265/AV1
        // on devices that prefer a different codec by default.
        video_codec: Some("h264"),
        max_size: config.max_size.filter(|s| *s > 0),
        max_fps: config.max_fps.filter(|f| *f > 0),
        video_bit_rate_bps: config
            .bitrate
            .filter(|b| *b > 0)
            .map(|b| b.saturating_mul(1_000_000)),
        lock_video_orientation: config.rotation.and_then(|r| match r {
            90 => Some(1u32),
            180 => Some(2),
            270 => Some(3),
            _ => None,
        }),
        stay_awake: config.stay_awake.unwrap_or(false),
        keep_active: config.keep_active.unwrap_or(false),
        screen_off_timeout_zero: config.turn_off_screen.unwrap_or(false),
    };
    let session = server.start(&device, &opts).await?;
    let Session { port, tcp: video_stream, server_child, .. } = session;

    registry.insert_mirror_child(&device, server_child);

    // Second connection: control socket (server accepts video first, then control).
    // Outer `?` catches the 5s timeout → AppError::Timeout via
    // `From<tokio::time::error::Elapsed>`. Inner `?` catches the io
    // error → AppError::Io via `From<io::Error>`.
    let control_stream = match timeout(
        Duration::from_secs(5),
        TcpStream::connect(format!("127.0.0.1:{}", port)),
    )
    .await
    {
        Ok(Ok(stream)) => stream,
        Ok(Err(e)) => {
            abort_mirror_start(&registry, &bridge, &device, port).await;
            return Err(AppError::Io(e.to_string()));
        }
        Err(e) => {
            abort_mirror_start(&registry, &bridge, &device, port).await;
            return Err(AppError::from(e));
        }
    };

    // `read_exact` / `read` below require `AsyncReadExt` in scope.
    use tokio::io::AsyncReadExt;
    let (mut read_half, write_half) = video_stream.into_split();

    // Protocol (from scrcpy demuxer.c):
    // 1. Read 4-byte codec id (send_stream_meta=true by default)
    // 2. Read first 12-byte header which must be a session packet (MSB=1),
    //    containing width (bytes 4-7) and height (bytes 8-11)
    // 3. Then loop: 12-byte header + [size] bytes payload per frame

    // Step 1: codec id (4 bytes)
    // Outer `?` on Elapsed → AppError::Timeout; inner io::Error
    // gets mapped explicitly to ScrcpyProtocol because "read failed
    // on the scrcpy control socket" is a wire-protocol domain
    // failure, not a generic IO error.
    let mut codec_id_buf = [0u8; 4];
    // Read failure at this exact step is the original symptom
    // (`read codec id: early eof`) — log it inside the mapper so the
    // client panel carries the signal too, not just the returned error.
    let codec_read = timeout(Duration::from_secs(10), read_half.read_exact(&mut codec_id_buf))
        .await
        .map_err(AppError::from)
        .and_then(|r| {
            r.map_err(|e| {
                let msg = format!("read codec id: {}", e);
                mlog(&device, &msg);
                AppError::ScrcpyProtocol(msg)
            })
        });
    if let Err(e) = codec_read {
        abort_mirror_start(&registry, &bridge, &device, port).await;
        return Err(e);
    }
    let codec_id = u32::from_be_bytes(codec_id_buf);
    mlog(&device, format_args!("codec id: 0x{:08x}", codec_id));

    // Step 2: first session header (12 bytes, MSB must be 1)
    let mut session_hdr = [0u8; 12];
    let session_read = timeout(Duration::from_secs(10), read_half.read_exact(&mut session_hdr))
        .await
        .map_err(AppError::from)
        .and_then(|r| {
            r.map_err(|e| {
                let msg = format!("read session header: {}", e);
                mlog(&device, &msg);
                AppError::ScrcpyProtocol(msg)
            })
        });
    if let Err(e) = session_read {
        abort_mirror_start(&registry, &bridge, &device, port).await;
        return Err(e);
    }

    if session_hdr[0] & 0x80 == 0 {
        mlog(&device, "Expected session header (MSB=1) as first packet");
        abort_mirror_start(&registry, &bridge, &device, port).await;
        return Err(AppError::ScrcpyProtocol(
            "Expected session header (MSB=1) as first packet".to_string(),
        ));
    }
    let width  = u32::from_be_bytes([session_hdr[4], session_hdr[5], session_hdr[6], session_hdr[7]]);
    let height = u32::from_be_bytes([session_hdr[8], session_hdr[9], session_hdr[10], session_hdr[11]]);
    mlog(&device, format_args!("video {}x{}", width, height));

    // Register control socket from the second connection
    {
        let (tx, rx) = broadcast::channel::<ScrcpyControlMsg>(64);
        let session_id: u64 = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;

        // PR-14c: reader/writer tasks self-evict via the registry.
        // Both `DeviceRegistry` clones are cheap `Arc` bumps.
        let registry_w = registry.inner().clone();
        let registry_r = registry.inner().clone();
        let device_log = device.clone();

        let (ctrl_read, ctrl_write) = control_stream.into_split();

        // Keep control read half alive (server may send clipboard events etc.)
        let read_token = CancellationToken::new();
        let read_token_child = read_token.clone();
        let device_log_r = device.clone();
        let session_id_r = session_id;
        tokio::spawn(async move {
            let mut rh = ctrl_read;
            let mut buf = [0u8; 256];
            loop {
                tokio::select! {
                    _ = read_token_child.cancelled() => break,
                    result = rh.read(&mut buf) => match result {
                        Ok(0) | Err(_) => {
                            // Server closed the control connection. Evict so that
                            // ensure_control_socket can start a headless fallback
                            // instead of seeing a stale-but-present socket and skipping.
                            if registry_r.with_control(&device_log_r, |s| s.session_id) == Some(session_id_r) {
                                crate::domain::log_sink::emit(format!(
                                    "[ctrl-reader] {} server closed control conn, evicting",
                                    device_log_r
                                ));
                                let _ = registry_r.evict_control(&device_log_r);
                            }
                            break;
                        }
                        Ok(_) => {}
                    }
                }
            }
        });

        // Writer task: drain broadcast channel → write to control TCP socket
        tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            let mut wh = ctrl_write;
            let mut rx = rx;
            loop {
                match rx.recv().await {
                    Ok(msg) => {
                        let data: Vec<u8> = msg.into();
                        if let Err(e) = wh.write_all(&data).await {
                            eprintln!("[control] {} write failed ({}), removing socket", device_log, e);
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(e) => {
                        eprintln!("[control] {} rx closed ({:?}), removing socket", device_log, e);
                        break;
                    }
                }
            }
            if registry_w.with_control(&device_log, |s| s.session_id) == Some(session_id) {
                let _ = registry_w.evict_control(&device_log);
            }
            let _ = wh.shutdown().await;
        });

        if let Some(old) = registry.insert_control(&device, ControlSocket {
            tx,
            width,
            height,
            actual_width: actual_w,
            actual_height: actual_h,
            headless: false,
            session_id,
            forward_port: port,
            read_token,
        }) {
            old.read_token.cancel();
        }

        // Register virtual HID devices according to config
        use crate::scrcpy::constant::{HID_ID_KEYBOARD, HID_ID_MOUSE, HID_KEYBOARD_RDESC, HID_MOUSE_RDESC};
        let tx2 = registry.with_control(&device, |s| s.tx.clone());
        if let Some(tx) = tx2 {
            if config.hid_keyboard.unwrap_or(false) {
                let _ = tx.send(ScrcpyControlMsg::UhidCreate {
                    id: HID_ID_KEYBOARD, vendor_id: 0, product_id: 0,
                    name: "Metabook Keyboard".into(), rdesc: HID_KEYBOARD_RDESC.to_vec(),
                });
            }
            if config.hid_mouse.unwrap_or(false) {
                let _ = tx.send(ScrcpyControlMsg::UhidCreate {
                    id: HID_ID_MOUSE, vendor_id: 0, product_id: 0,
                    name: "Metabook Mouse".into(), rdesc: HID_MOUSE_RDESC.to_vec(),
                });
            }
        }
    }


    // Spawn background task: read H.264 packets and push to frontend Channel.
    let token = CancellationToken::new();
    let child_token = token.clone();
    let device_clone = device.clone();
    // Clone one Channel handle for the future preempt-notification (fired if
    // another consumer takes over this device). The original moves into the
    // spawned task for the frame push loop.
    let preempt_channel = on_frame.clone();
    let app_for_task = app.clone();

    tokio::spawn(async move {
        // Keep write_half alive so the TCP connection stays open (server closes on write EOF)
        let _write_half = write_half;

        // Each packet: 12-byte header + [size] bytes payload
        // Header layout (from demuxer.c):
        //   bytes 0-7: pts_flags (u64 big-endian)
        //     bit63=1 → session packet (no payload, width in bytes 4-7, height in bytes 8-11)
        //     bit62=1 → config packet (SPS/PPS for H264, must be merged with next keyframe)
        //     bit61=1 → key frame
        //   bytes 8-11: payload size (u32 big-endian) — only for media packets
        let mut header = [0u8; 12];
        // For H264: config packets must be prepended to the next keyframe
        let mut pending_config: Option<Vec<u8>> = None;
        // Task-local buffer pool. Only cases where a `Vec` becomes reusable
        // in this loop are keyframe merges (the config bytes get moved into
        // `merged`, leaving the payload buffer allocated-but-detached) —
        // every other frame's buffer moves into `FramePayload::Frame.data`
        // and is dropped on the frontend side. Bounded at 4 to cap steady-
        // state memory (~4 × avg-frame-size); overflow buffers are dropped.
        //
        // The pool is task-local, not `Arc<Mutex<_>>`: this whole loop is
        // a single-threaded tokio task, so any shared-ownership machinery
        // would just add overhead. If we ever want per-frame reuse via
        // ref-counted buffers, swap `FramePayload::Frame.data` to `Bytes`
        // (bumps `bytes` to a direct dep) — see plan §A alternative B.
        const POOL_CAP: usize = 4;
        let mut buf_pool: Vec<Vec<u8>> = Vec::with_capacity(POOL_CAP);

        loop {
            tokio::select! {
                _ = child_token.cancelled() => break,
                result = read_half.read_exact(&mut header) => {
                    if let Err(e) = result {
                        if !child_token.is_cancelled() {
                            mlog(&device_clone, format_args!("read header failed: {}", e));
                        }
                        break;
                    }
                    let pts_flags = u64::from_be_bytes([
                        header[0], header[1], header[2], header[3],
                        header[4], header[5], header[6], header[7],
                    ]);

                    // Session packet (MSB=1): no payload, just new dimensions.
                    // Push Meta so the frontend can resize its canvas.
                    if pts_flags & (1u64 << 63) != 0 {
                        let w = u32::from_be_bytes([header[4], header[5], header[6], header[7]]);
                        let h = u32::from_be_bytes([header[8], header[9], header[10], header[11]]);
                        mlog(&device_clone, format_args!("session update {}x{}", w, h));
                        if on_frame.send(FramePayload::Meta { width: w, height: h }).is_err() {
                            // Frontend disconnected — nothing to push to anymore.
                            break;
                        }
                        continue;
                    }

                    let size = u32::from_be_bytes([header[8], header[9], header[10], header[11]]) as usize;
                    if size == 0 { continue; }

                    // Hard ceiling on a single access unit. `size` comes
                    // straight off the wire (u32, so up to 4 GiB) and is
                    // immediately handed to `Vec::resize`. A corrupted /
                    // desynchronised stream — or a device-side encoder that
                    // mis-reports the length — would otherwise make us
                    // allocate gigabytes in one go. Real scrcpy frames are
                    // far below this: an 8 Mbps stream at 60 fps averages
                    // ~17 KiB per frame, and even a 4K keyframe burst stays
                    // under a couple of MiB.
                    if size > MAX_FRAME_BYTES {
                        mlog(&device_clone, format_args!(
                            "frame size {} exceeds {} byte cap — dropping stream",
                            size, MAX_FRAME_BYTES
                        ));
                        break;
                    }

                    // Reuse a pooled buffer if we have one (only populated on
                    // keyframe merges), otherwise allocate fresh. `resize`
                    // truncates or extends to exactly `size` and zeroes new
                    // bytes — `read_exact` overwrites all of them anyway.
                    let mut payload = buf_pool.pop().unwrap_or_default();
                    payload.clear();
                    payload.resize(size, 0);
                    if let Err(e) = read_half.read_exact(&mut payload).await {
                        if !child_token.is_cancelled() {
                            mlog(&device_clone, format_args!("read payload failed: {}", e));
                        }
                        break;
                    }

                    let is_config   = pts_flags & (1u64 << 62) != 0;
                    let is_keyframe = pts_flags & (1u64 << 61) != 0;

                    if is_config {
                        // Save config (SPS/PPS) to prepend to next keyframe (Annex-B).
                        pending_config = Some(payload);
                        continue;
                    }

                    // For keyframes, prepend any pending config packet (SPS/PPS).
                    // Keeps the Annex-B stream self-describing so the frontend can
                    // decode without a separate `description` extradata blob.
                    //
                    // The merge steals `cfg`'s allocation and leaves `payload`
                    // as a still-allocated, no-longer-needed buffer — recycle
                    // it back to the pool (up to POOL_CAP) so the next frame
                    // can skip its `vec!` allocation.
                    let final_payload = if is_keyframe {
                        if let Some(cfg) = pending_config.take() {
                            let mut merged = cfg;
                            merged.extend_from_slice(&payload);
                            if buf_pool.len() < POOL_CAP {
                                buf_pool.push(payload);
                            }
                            merged
                        } else {
                            payload
                        }
                    } else {
                        payload
                    };

                    if on_frame.send(FramePayload::Frame { data: final_payload, keyframe: is_keyframe }).is_err() {
                        // Frontend disconnected — stop reading.
                        break;
                    }
                }
            }
        }
        mlog(&device_clone, "stream task ended");
        // If the exit was not from an explicit cancellation (i.e. the TCP
        // connection dropped unexpectedly), tell any active consumer so it
        // can attempt to reconnect rather than showing a frozen frame.
        if !child_token.is_cancelled() {
            let _ = app_for_task.emit("stream-died", &device_clone);
        }
    });

    if let Some(old) = registry.insert_stream(
        &device,
        MirrorSlotEntry {
            token,
            notify_preempted: Some(Box::new(move || {
                let _ = preempt_channel.send(FramePayload::Ended);
            })),
        },
    ) {
        // Normally preempted above, but a concurrent start could have
        // slipped in — cancel its read loop so we don't leave two
        // producers pushing frames into the frontend.
        old.token.cancel();
    }

    // All state is registered now. Release the start lock before the
    // 800 ms HID settle sleep so a concurrent stop/cleanup isn't blocked
    // by a delay that has nothing to do with server startup.
    drop(_start_guard);
    if config.hid_keyboard.unwrap_or(false) || config.hid_mouse.unwrap_or(false) {
        tokio::time::sleep(Duration::from_millis(800)).await;
    }
    Ok((width, height))
}

/// Stop the video stream for a device.
///
/// PR-14c: this is the "stop, don't emit" pathway — it cancels the read
/// loop and tears down control + mirror-server, but deliberately does
/// NOT fire `notify_preempted` and does NOT emit `stream-released`.
/// See `cleanup_device_stream` for the emit variant.
#[tauri::command]
pub async fn stop_mirror_stream(
    registry: State<'_, DeviceRegistry>,
    adb: State<'_, crate::domain::adb::AdbState>,
    device: String,
) -> AppResult<()> {
    // Match `cleanup_device_stream`: both stop entry points must hold the
    // same per-device start lock, otherwise this one can tear down a
    // mirror-server that an in-flight `start_mirror_stream` has just
    // spawned but not yet registered.
    let _start_guard = registry.lock_start(&device).await;
    if let Some(entry) = registry.take_stream(&device) {
        entry.token.cancel();
    }
    let _ = registry
        .evict_and_shutdown(
            &adb,
            &device,
            CleanupScope::CONTROL | CleanupScope::MIRROR_SERVER,
        )
        .await;
    Ok(())
}

/// Stop video stream, remove control socket, and kill the mirror server process.
///
/// Emits a `stream-released` event when done so any device-preview UI that
/// was showing a "in use elsewhere" placeholder can attempt to reconnect.
#[tauri::command]
pub async fn stop_device_stream(
    app: tauri::AppHandle,
    // PR-14c: `registry` is injected but the actual work is delegated
    // to `cleanup_device_stream(&app, ...)` which resolves it from
    // `AppHandle` (also called from the window Destroyed handler in
    // `open_device_window`, which has no `State` context).
    _registry: State<'_, DeviceRegistry>,
    device: String,
) -> AppResult<()> {
    cleanup_device_stream(&app, &device).await;
    Ok(())
}

/// Broadcast an input event to multiple follower devices simultaneously.
#[tauri::command]
pub async fn broadcast_input(
    registry: State<'_, DeviceRegistry>,
    devices: Vec<String>,
    event: GroupInputEvent,
) -> AppResult<()> {
    // Snapshot (tx, w, h) for each device that has an active control
    // socket. Missing devices are logged. Each `with_control` call is a
    // short critical section — atomicity across devices is NOT
    // preserved (was preserved pre-PR-14 by a single map lock) but is
    // not required: broadcast is a best-effort fan-out and the frontend
    // never sees the intermediate state.
    let mut senders: Vec<(tokio::sync::broadcast::Sender<ScrcpyControlMsg>, u32, u32)> =
        Vec::with_capacity(devices.len());
    let mut missing: Vec<&str> = Vec::new();
    for d in &devices {
        match registry.with_control(d, |s| (s.tx.clone(), s.width, s.height)) {
            Some(t) => senders.push(t),
            None => missing.push(d.as_str()),
        }
    }
    if !missing.is_empty() {
        eprintln!(
            "[group] broadcast_input: {}/{} sockets ready, MISSING: {:?}",
            senders.len(),
            devices.len(),
            missing
        );
    }

    let pressure_down = half::f16::from_f32(1.0);

    for (tx, w, h) in senders {
        let msg = match &event {
            GroupInputEvent::TouchDown { x, y } => ScrcpyControlMsg::InjectTouchEvent {
                action: MotionEventAction::Down,
                pointer_id: u64::MAX,
                x: (norm_ratio(*x) * w as f32) as i32, y: (norm_ratio(*y) * h as f32) as i32,
                w: w as u16, h: h as u16,
                pressure: pressure_down,
                action_button: MotionEventButtons::PRIMARY,
                buttons: MotionEventButtons::PRIMARY,
            },
            GroupInputEvent::TouchMove { x, y } => ScrcpyControlMsg::InjectTouchEvent {
                action: MotionEventAction::Move,
                pointer_id: u64::MAX,
                x: (norm_ratio(*x) * w as f32) as i32, y: (norm_ratio(*y) * h as f32) as i32,
                w: w as u16, h: h as u16,
                pressure: pressure_down,
                action_button: MotionEventButtons::empty(),
                buttons: MotionEventButtons::PRIMARY,
            },
            GroupInputEvent::TouchUp { x, y } => ScrcpyControlMsg::InjectTouchEvent {
                action: MotionEventAction::Up,
                pointer_id: u64::MAX,
                x: (norm_ratio(*x) * w as f32) as i32, y: (norm_ratio(*y) * h as f32) as i32,
                w: w as u16, h: h as u16,
                pressure: half::f16::ZERO,
                action_button: MotionEventButtons::PRIMARY,
                buttons: MotionEventButtons::empty(),
            },
            GroupInputEvent::Text { text } => ScrcpyControlMsg::InjectText {
                text: text.clone(),
            },
            GroupInputEvent::Key { keycode } => {
                let kc = match keycode.to_uppercase().as_str() {
                    "HOME"        => Keycode::Home,
                    "BACK"        => Keycode::Back,
                    "RECENT"      => Keycode::AppSwitch,
                    "POWER"       => Keycode::Power,
                    "VOLUME_UP"   => Keycode::VolumeUp,
                    "VOLUME_DOWN" => Keycode::VolumeDown,
                    "ENTER"       => Keycode::Enter,
                    other => {
                        eprintln!("[broadcast_input] unknown keycode: {}", other);
                        continue;
                    }
                };
                let _ = tx.send(ScrcpyControlMsg::InjectKeycode {
                    action: KeyEventAction::Down,
                    keycode: kc.clone(),
                    repeat: 0,
                    metastate: MetaState::NONE,
                });
                ScrcpyControlMsg::InjectKeycode {
                    action: KeyEventAction::Up,
                    keycode: kc,
                    repeat: 0,
                    metastate: MetaState::NONE,
                }
            }
        };
        let _ = tx.send(msg);
    }
    Ok(())
}

/// Return the current stream dimensions for a device (0,0 if no active stream).
#[tauri::command]
pub fn get_stream_size(
    registry: State<'_, DeviceRegistry>,
    device: String,
) -> (u32, u32) {
    registry
        .with_control(&device, |s| (s.width, s.height))
        .unwrap_or((0, 0))
}

/// Send ResetVideo to the device's encoder so it emits a fresh keyframe.
/// Call this after the frontend listener is confirmed ready.
#[tauri::command]
pub fn reset_device_video(
    registry: State<'_, DeviceRegistry>,
    device: String,
) -> AppResult<()> {
    registry.with_control(&device, |s| {
        let _ = s.tx.send(ScrcpyControlMsg::ResetVideo);
    });
    Ok(())
}

/// Open a new Tauri webview window for device control.
/// `master` is the device whose video stream to display.
/// `targets` is the list of devices to broadcast input to (includes master).
#[tauri::command]
pub async fn open_device_window(
    app: tauri::AppHandle,
    master: String,
    targets: Vec<String>,
) -> AppResult<()> {
    let label = format!("device-{}", master.replace([':', '.'], "-"));
    let targets_param = targets.join(",");
    let url = format!("/device-window?master={}&targets={}", master, targets_param);
    eprintln!("[group] open_device_window master={} targets={:?} url={}", master, targets, url);

    // Share the target list with the window's (one-time) Destroyed handler.
    // If this call reuses an existing window, the handler sees the NEW
    // targets rather than the ones from when the window was first built.
    let shared_targets = {
        let mut map = window_targets_map().lock();
        map.entry(label.clone())
            .or_insert_with(|| Arc::new(Mutex::new(Vec::new())))
            .clone()
    };
    *shared_targets.lock() = targets.clone();

    // If a window with this label already exists, navigate it to the new URL
    // so updated master/targets take effect. set_focus() alone leaves the old
    // broadcastTargets stale — the React component never sees the new params.
    if let Some(win) = app.get_webview_window(&label) {
        let url_js = serde_json::to_string(&url).unwrap_or_else(|_| "\"\"".to_string());
        let _ = win.eval(format!("window.location.href = {}", url_js));
        let _ = win.set_focus();
        return Ok(());
    }

    let window = tauri::WebviewWindowBuilder::new(&app, &label, tauri::WebviewUrl::App(url.into()))
        .title(format!("Control — {}", master))
        .inner_size(540.0, 960.0)
        .min_inner_size(270.0, 480.0)
        .resizable(true)
        .build()
        .map_err(|e| AppError::WindowInit(e.to_string()))?;

    // Clean up ALL target streams when the standalone window is closed —
    // the webview JS environment is torn down before React can run its
    // useEffect cleanup, so we must do this from the Rust side.
    //
    // Skip any device that currently has its own active master window:
    // closing window A must not destroy the streams of window B just because
    // B's master was a follower in A's original target list.
    let cleanup_targets = shared_targets;
    let cleanup_app = app.clone();
    let cleanup_label = label.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::Destroyed = event {
            let targets = cleanup_targets.lock().clone();
            window_targets_map().lock().remove(&cleanup_label);
            let app = cleanup_app.clone();
            tauri::async_runtime::spawn(async move {
                for device in &targets {
                    let label = format!("device-{}", device.replace([':', '.'], "-"));
                    if app.get_webview_window(&label).is_some() {
                        continue;
                    }
                    cleanup_device_stream(&app, device).await;
                }
            });
        }
    });

    Ok(())
}

/// Shared cleanup logic used both by the `stop_device_stream` command and by
/// the standalone control-window close handler in `open_device_window`.
///
/// Cancels the mirror read loop, removes the control socket + adb forward,
/// kills the scrcpy-server child, and emits `stream-released` so any
/// preempted card preview can attempt to resume.
async fn cleanup_device_stream(app: &tauri::AppHandle, device: &str) {
    let registry = app.state::<DeviceRegistry>();
    let bridge_state = app.state::<crate::domain::adb::AdbState>();
    let bridge: std::sync::Arc<dyn crate::domain::adb::AdbBridge> =
        bridge_state.inner().clone();

    // Same per-device lock as `start_mirror_stream`: a StrictMode
    // cleanup (or a window close) racing an in-flight start must not
    // evict the server between its spawn and its codec-id read.
    let _start_guard = registry.lock_start(device).await;

    // Fire `notify_preempted` + cancel BEFORE the async teardown so the
    // frontend `Ended` Channel message arrives before `stream-released`.
    if let Some(entry) = registry.take_stream(device) {
        if let Some(notify) = entry.notify_preempted {
            notify();
        }
        entry.token.cancel();
    }
    let _ = registry
        .evict_and_shutdown(
            &bridge,
            device,
            CleanupScope::CONTROL
                | CleanupScope::MIRROR_SERVER
                | CleanupScope::HEADLESS_SERVER,
        )
        .await;
    // Give the frontend a moment to process the `Ended` Channel message
    // (which sets preempted=true) before the `stream-released` event
    // fires the restart check. Without this delay, the two arrive
    // out-of-order and the card won't resume after the group-control
    // window closes.
    tokio::time::sleep(Duration::from_millis(50)).await;
    let _ = app.emit("stream-released", device);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frontend coordinates are normalised `[0,1]` ratios. Out-of-range
    /// and non-finite values must not leak into injected touch positions.
    #[test]
    fn norm_ratio_pins_bad_coordinates() {
        assert_eq!(norm_ratio(0.5), 0.5);
        assert_eq!(norm_ratio(0.0), 0.0);
        assert_eq!(norm_ratio(1.0), 1.0);
        assert_eq!(norm_ratio(-0.1), 0.0);
        assert_eq!(norm_ratio(1.1), 1.0);
        assert_eq!(norm_ratio(f32::NAN), 0.0);
        assert_eq!(norm_ratio(f32::INFINITY), 0.0);
        assert_eq!(norm_ratio(f32::NEG_INFINITY), 0.0);
    }

    /// The frame cap must stay comfortably above real 4K keyframes but
    /// far below the 4 GiB a corrupt header could claim.
    #[test]
    fn frame_cap_is_a_sane_ceiling() {
        // Bind to a local so clippy's `assertions_on_constants` doesn't
        // fire — the point is to document the intended magnitude.
        let cap = MAX_FRAME_BYTES;
        assert_eq!(cap, 32 * 1024 * 1024);
        assert!(cap > 4 * 1024 * 1024);
        assert!(cap < u32::MAX as usize / 100);
    }
}

