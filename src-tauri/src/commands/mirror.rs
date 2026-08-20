use tauri::{State, Manager, Emitter};
use crate::domain::adb::{AdbBridge, SystemAdb};
use crate::domain::registry::{CleanupScope, DeviceRegistry, MirrorSlotEntry};
use crate::scrcpy::control_msg::ScrcpyControlMsg;
use crate::scrcpy::control_socket::ControlSocket;
use crate::scrcpy::constant::{MotionEventAction, MotionEventButtons, Keycode, KeyEventAction, MetaState};
use crate::domain::scrcpy_server::locate_server_jar;
use crate::error::{AppError, AppResult};
use tokio::net::TcpStream;
use tokio::time::{timeout, Duration};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;
use super::get_binary_path;

// Route the various `Result<T, String>` failure strings from
// `start_server_and_connect` / `find_free_port` into a specific
// AppError variant. These strings are all shaped like:
//   "adb push failed: <stderr>"
//   "Timed out waiting for scrcpy-server on port <port>"
//   "Failed to connect control socket: <io>"
//   "Failed to start scrcpy-server: <io>"
// We match a prefix to pick the closest variant; a genuine unknown
// falls into the deprecated `Other` slot so the migration is visible
// in diffs when it happens.
#[allow(deprecated)]
fn classify_mirror_error(msg: String) -> AppError {
    if msg.contains("Timed out") || msg.contains("timed out") || msg.starts_with("Timeout") {
        AppError::Timeout(msg)
    } else if msg.starts_with("adb push failed") || msg.starts_with("adb forward failed") {
        AppError::AdbCli(msg)
    } else if msg.starts_with("Failed to start scrcpy-server") {
        AppError::SpawnFailed(msg)
    } else if msg.starts_with("Failed to connect control socket")
        || msg.starts_with("Failed to read")
        || msg.starts_with("Expected session header")
    {
        AppError::ScrcpyProtocol(msg)
    } else {
        AppError::Other(msg)
    }
}

/// Find a free local TCP port.
fn find_free_port() -> Result<u16, String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    Ok(listener.local_addr().map_err(|e| e.to_string())?.port())
}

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
) -> Result<(), String> {
    // Find scrcpy-server next to the scrcpy binary (bundled/portable
    // layout) or at `<prefix>/share/scrcpy/scrcpy-server` (Homebrew).
    // See domain/scrcpy_server.rs for the two-fallback rationale.
    let scrcpy_bin = get_binary_path("scrcpy", None);
    let server_jar = locate_server_jar(&scrcpy_bin)?;
    let server_jar_str = server_jar.to_string_lossy().to_string();
    eprintln!("[start_server] pushing {} to device {}", server_jar_str, device);

    // Push server to device via `AdbBridge::push`.
    let push_result = adb
        .push(
            device,
            std::path::Path::new(&server_jar_str),
            "/data/local/tmp/scrcpy-server.jar",
        )
        .await;
    if !push_result.success {
        return Err(format!(
            "adb push failed: {}",
            push_result.error.unwrap_or_default()
        ));
    }
    eprintln!("[start_server] push ok");

    // Pick a free local port and a random scid (must fit in Java signed int, i.e. < 0x80000000)
    let port = find_free_port()?;
    let scid: u32 = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos()) & 0x7FFFFFFFu32;
    let scid_hex = format!("{:08x}", scid);
    let socket_name = format!("localabstract:scrcpy_{}", scid_hex);
    let fwd = adb
        .forward_tcp(device, port, &socket_name)
        .await
        .map_err(|e| format!("adb forward failed: {}", e))?;
    if !fwd.status.success() {
        return Err(format!("adb forward failed: {}", String::from_utf8_lossy(&fwd.stderr)));
    }

    // Start scrcpy-server in background via adb shell.
    // send_device_meta=false and send_dummy_byte=false simplify the handshake:
    // server sends nothing on connect, we just wait for control messages.
    // stdin=null is critical: adb shell closes the remote shell when its stdin reaches EOF.
    // Without it, the Tauri process's stdin (which may be closed) would kill the server.
    //
    // PR-11b: `SystemAdb::spawn_shell` is inherent, not on the trait —
    // returning `Child` through a `Box<dyn ChildLike>` would be a
    // hypothetical seam ADR-002 forbids.
    let scid_param = format!("scid={}", scid_hex);
    let server_child = adb
        .spawn_shell(
            device,
            &[
                "CLASSPATH=/data/local/tmp/scrcpy-server.jar",
                "app_process", "/",
                "com.genymobile.scrcpy.Server", "4.1",
                &scid_param,
                "log_level=info",
                "video=false",
                "audio=false",
                "control=true",
                "tunnel_forward=true",
                "power_on=false",
                "cleanup=false",
                "send_dummy_byte=false",
                "send_device_meta=false",
            ],
        )
        .await
        .map_err(|e| format!("Failed to start scrcpy-server: {}", e))?;

    // Store the server process so it gets cleaned up later.
    // PR-14c: the pre-refactor `__headless__<serial>` prefix key is now
    // encoded in the `DeviceSlot::headless_server` field.
    registry.insert_headless_child(device, server_child);

    // Connect with retry (JVM takes ~500ms to init).
    // With send_dummy_byte=false and send_device_meta=false the server sends
    // nothing after accepting — use a peek probe to distinguish "server not
    // ready yet" (EOF, connection closed immediately) from "server ready and
    // silently waiting" (peek times out with no bytes available).
    use tokio::io::AsyncReadExt;
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    let stream = loop {
        if std::time::Instant::now() >= deadline {
            return Err(format!("Timed out waiting for scrcpy-server on port {}", port));
        }
        let s = match timeout(
            Duration::from_millis(300),
            TcpStream::connect(format!("127.0.0.1:{}", port)),
        ).await {
            Ok(Ok(s)) => s,
            _ => { tokio::time::sleep(Duration::from_millis(100)).await; continue; }
        };
        let mut probe = [0u8; 1];
        match timeout(Duration::from_millis(600), s.peek(&mut probe)).await {
            Ok(Ok(0)) => {
                // EOF: server closed the connection — JVM not ready yet, retry
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
            // Timeout (no bytes, server sends nothing) or data → server ready
            Ok(Ok(_)) | Ok(Err(_)) | Err(_) => break s,
        }
    };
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
    tokio::spawn(async move {
        let mut rh = read_half;
        let mut buf = [0u8; 256];
        loop {
            tokio::select! {
                _ = read_token_child.cancelled() => break,
                result = rh.read(&mut buf) => match result {
                    Ok(0) | Err(_) => {
                        eprintln!("[control-reader] {} server closed connection", read_device_log);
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

    registry.insert_control(device, ControlSocket {
        tx: tx.clone(),
        width,
        height,
        actual_width,
        actual_height,
        headless,
        session_id,
        forward_port: port,
        read_token,
    });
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
) -> Result<(), String> {
    let registry = app.state::<DeviceRegistry>();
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
    // `ensure_control_alive_with_app` remains on the String surface
    // because Rhai bindings also call it via `run_control_op` (see
    // `commands/script.rs`). Convert at the seam here.
    ensure_control_alive_with_app(&app, &device)
        .await
        .map_err(classify_mirror_error)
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

/// Input event sent from the Master canvas to be broadcast to all followers.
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
/// PR-18 note: this command's ~13 internal `return Err(format!(...))`
/// sites are wrapped by `start_mirror_stream_inner` (below) and then
/// classified into `AppError::{Timeout, AdbCli, SpawnFailed, ScrcpyProtocol, Other}`
/// via `classify_mirror_error`. A future refactor should push the
/// classification down into `start_server_and_connect` so each error
/// site chooses its own variant directly.
#[tauri::command]
pub async fn start_mirror_stream(
    app: tauri::AppHandle,
    registry: State<'_, DeviceRegistry>,
    device: String,
    config: DeviceStreamConfig,
    on_frame: tauri::ipc::Channel<FramePayload>,
) -> AppResult<(u32, u32)> {
    start_mirror_stream_inner(app, registry, device, config, on_frame)
        .await
        .map_err(classify_mirror_error)
}

async fn start_mirror_stream_inner(
    app: tauri::AppHandle,
    registry: State<'_, DeviceRegistry>,
    device: String,
    config: DeviceStreamConfig,
    // Binary channel over which frames are pushed to the frontend.
    // The consumer (the DeviceStream component) creates the channel and
    // passes it here; Rust never emits video frames globally anymore.
    on_frame: tauri::ipc::Channel<FramePayload>,
) -> Result<(u32, u32), String> {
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
    // this function's actual spawns.
    let sys_adb = SystemAdb::new(get_binary_path("adb", config.custom_path.clone()));
    let bridge_state = app.state::<crate::domain::adb::AdbState>();
    let bridge: std::sync::Arc<dyn crate::domain::adb::AdbBridge> =
        bridge_state.inner().clone();

    // Clean up stale mirror-server process (was `__mirror__<serial>`
    // pre-PR-14; now the explicit `DeviceSlot::mirror_server` field).
    // `evict_and_shutdown` does the `kill().await; wait().await;` for us.
    let _ = registry
        .evict_and_shutdown(&bridge, &device, CleanupScope::MIRROR_SERVER)
        .await;

    // Locate scrcpy-server jar (see domain/scrcpy_server.rs).
    let scrcpy_bin = get_binary_path("scrcpy", None);
    let server_jar = locate_server_jar(&scrcpy_bin)?;
    let server_jar_str = server_jar.to_string_lossy().to_string();

    // Push server to device via `AdbBridge::push`.
    let push_result = sys_adb
        .push(
            &device,
            std::path::Path::new(&server_jar_str),
            "/data/local/tmp/scrcpy-server.jar",
        )
        .await;
    if !push_result.success {
        return Err(format!(
            "adb push failed: {}",
            push_result.error.unwrap_or_default()
        ));
    }

    let port = find_free_port()?;
    let scid: u32 = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos()) & 0x7FFFFFFFu32;
    let scid_hex = format!("{:08x}", scid);
    let socket_name = format!("localabstract:scrcpy_{}", scid_hex);

    let fwd = sys_adb
        .forward_tcp(&device, port, &socket_name)
        .await
        .map_err(|e| format!("adb forward failed: {}", e))?;
    if !fwd.status.success() {
        return Err(format!("adb forward failed: {}", String::from_utf8_lossy(&fwd.stderr)));
    }

    // Start scrcpy-server with video=true, control=true
    // tunnel_forward=true: server does localServerSocket.accept() in order: video, control
    // We will make two TCP connections: first for video, second for control
    let scid_param = format!("scid={}", scid_hex);
    // Build dynamic scrcpy-server args from config. `spawn_shell`
    // prepends `-s <device> shell` for us — `server_args` is just the
    // shell command's argv.
    let mut server_args: Vec<String> = vec![
        "CLASSPATH=/data/local/tmp/scrcpy-server.jar".into(),
        "app_process".into(), "/".into(),
        "com.genymobile.scrcpy.Server".into(), "4.1".into(),
        scid_param.clone(),
        "log_level=info".into(),
        "video=true".into(),
        "audio=false".into(),
        "control=true".into(),
        "tunnel_forward=true".into(),
        "cleanup=false".into(),
        "send_device_meta=false".into(),
        "send_dummy_byte=false".into(),
        // Explicitly request H.264 so we never silently get H.265/AV1 on
        // devices that prefer a different codec by default.
        "video_codec=h264".into(),
    ];
    if let Some(s) = config.max_size { if s > 0 { server_args.push(format!("max_size={}", s)); } }
    if let Some(f) = config.max_fps  { if f > 0 { server_args.push(format!("max_fps={}", f)); } }
    if let Some(b) = config.bitrate  { if b > 0 { server_args.push(format!("video_bit_rate={}000000", b)); } }
    if let Some(r) = config.rotation {
        let idx = match r { 90 => Some(1u32), 180 => Some(2), 270 => Some(3), _ => None };
        if let Some(i) = idx { server_args.push(format!("lock_video_orientation={}", i)); }
    }
    let power_on = if config.turn_off_screen.unwrap_or(false) { "false" } else { "true" };
    server_args.push(format!("power_on={}", power_on));
    if config.stay_awake.unwrap_or(false)      { server_args.push("stay_awake=true".into()); }
    if config.keep_active.unwrap_or(false)     { server_args.push("keep_active=true".into()); }
    if config.turn_off_screen.unwrap_or(false) { server_args.push("screen_off_timeout=0".into()); }

    // `spawn_shell` takes `&[&str]`; convert the owned Vec<String>.
    let server_argv: Vec<&str> = server_args.iter().map(|s| s.as_str()).collect();
    let server_child = sys_adb
        .spawn_shell(&device, &server_argv)
        .await
        .map_err(|e| format!("Failed to start scrcpy-server: {}", e))?;

    registry.insert_mirror_child(&device, server_child);

    // Connect with retry (JVM takes ~500ms to init).
    // After TCP connect, peek 1 byte with a short timeout:
    //   - EOF (0 bytes)  → server not ready yet, retry
    //   - timeout        → server is ready (send_dummy_byte=false so nothing expected)
    use tokio::io::AsyncReadExt;
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    let video_stream = loop {
        if std::time::Instant::now() >= deadline {
            return Err(format!("Timed out waiting for scrcpy-server on port {}", port));
        }
        let s = match timeout(
            Duration::from_millis(300),
            TcpStream::connect(format!("127.0.0.1:{}", port)),
        ).await {
            Ok(Ok(s)) => s,
            _ => { tokio::time::sleep(Duration::from_millis(100)).await; continue; }
        };
        let mut probe = [0u8; 1];
        match timeout(Duration::from_millis(600), s.peek(&mut probe)).await {
            Ok(Ok(0)) => {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
            Ok(Ok(_)) | Ok(Err(_)) | Err(_) => break s,
        }
    };

    // Second connection: control socket (server accepts video first, then control)
    let control_stream = timeout(
        Duration::from_secs(5),
        TcpStream::connect(format!("127.0.0.1:{}", port)),
    ).await
    .map_err(|_| "Timeout connecting control socket".to_string())?
    .map_err(|e| format!("Failed to connect control socket: {}", e))?;

    let (mut read_half, write_half) = video_stream.into_split();

    // Protocol (from scrcpy demuxer.c):
    // 1. Read 4-byte codec id (send_stream_meta=true by default)
    // 2. Read first 12-byte header which must be a session packet (MSB=1),
    //    containing width (bytes 4-7) and height (bytes 8-11)
    // 3. Then loop: 12-byte header + [size] bytes payload per frame

    // Step 1: codec id (4 bytes)
    let mut codec_id_buf = [0u8; 4];
    timeout(Duration::from_secs(10), read_half.read_exact(&mut codec_id_buf))
        .await
        .map_err(|_| "Timeout reading codec id".to_string())?
        .map_err(|e| format!("Failed to read codec id: {}", e))?;
    let codec_id = u32::from_be_bytes(codec_id_buf);
    eprintln!("[mirror] {} codec id: 0x{:08x}", device, codec_id);

    // Step 2: first session header (12 bytes, MSB must be 1)
    let mut session_hdr = [0u8; 12];
    timeout(Duration::from_secs(10), read_half.read_exact(&mut session_hdr))
        .await
        .map_err(|_| "Timeout reading session header".to_string())?
        .map_err(|e| format!("Failed to read session header: {}", e))?;

    if session_hdr[0] & 0x80 == 0 {
        return Err("Expected session header (MSB=1) as first packet".to_string());
    }
    let width  = u32::from_be_bytes([session_hdr[4], session_hdr[5], session_hdr[6], session_hdr[7]]);
    let height = u32::from_be_bytes([session_hdr[8], session_hdr[9], session_hdr[10], session_hdr[11]]);
    eprintln!("[mirror] {} video {}x{}", device, width, height);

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
                                eprintln!("[ctrl-reader] {} server closed control conn, evicting", device_log_r);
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

        let (actual_w, actual_h) = get_device_size(&sys_adb, &device).await;
        registry.insert_control(&device, ControlSocket {
            tx,
            width,
            height,
            actual_width: actual_w,
            actual_height: actual_h,
            headless: false,
            session_id,
            forward_port: port,
            read_token,
        });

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
        // Wait for Android to register HID devices (only if any HID device was registered)
        if config.hid_keyboard.unwrap_or(false) || config.hid_mouse.unwrap_or(false) {
            tokio::time::sleep(Duration::from_millis(800)).await;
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

        loop {
            tokio::select! {
                _ = child_token.cancelled() => break,
                result = read_half.read_exact(&mut header) => {
                    if let Err(e) = result {
                        if !child_token.is_cancelled() {
                            eprintln!("[mirror] {} read header failed: {}", device_clone, e);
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
                        eprintln!("[mirror] {} session update {}x{}", device_clone, w, h);
                        if on_frame.send(FramePayload::Meta { width: w, height: h }).is_err() {
                            // Frontend disconnected — nothing to push to anymore.
                            break;
                        }
                        continue;
                    }

                    let size = u32::from_be_bytes([header[8], header[9], header[10], header[11]]) as usize;
                    if size == 0 { continue; }

                    let mut payload = vec![0u8; size];
                    if let Err(e) = read_half.read_exact(&mut payload).await {
                        if !child_token.is_cancelled() {
                            eprintln!("[mirror] {} read payload failed: {}", device_clone, e);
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
                    let final_payload = if is_keyframe {
                        if let Some(cfg) = pending_config.take() {
                            let mut merged = cfg;
                            merged.extend_from_slice(&payload);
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
        eprintln!("[mirror] {} stream task ended", device_clone);
        // If the exit was not from an explicit cancellation (i.e. the TCP
        // connection dropped unexpectedly), tell any active consumer so it
        // can attempt to reconnect rather than showing a frozen frame.
        if !child_token.is_cancelled() {
            let _ = app_for_task.emit("stream-died", &device_clone);
        }
    });

    registry.insert_stream(
        &device,
        MirrorSlotEntry {
            token,
            notify_preempted: Some(Box::new(move || {
                let _ = preempt_channel.send(FramePayload::Ended);
            })),
        },
    );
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
                x: (*x * w as f32) as i32, y: (*y * h as f32) as i32,
                w: w as u16, h: h as u16,
                pressure: pressure_down,
                action_button: MotionEventButtons::PRIMARY,
                buttons: MotionEventButtons::PRIMARY,
            },
            GroupInputEvent::TouchMove { x, y } => ScrcpyControlMsg::InjectTouchEvent {
                action: MotionEventAction::Move,
                pointer_id: u64::MAX,
                x: (*x * w as f32) as i32, y: (*y * h as f32) as i32,
                w: w as u16, h: h as u16,
                pressure: pressure_down,
                action_button: MotionEventButtons::empty(),
                buttons: MotionEventButtons::PRIMARY,
            },
            GroupInputEvent::TouchUp { x, y } => ScrcpyControlMsg::InjectTouchEvent {
                action: MotionEventAction::Up,
                pointer_id: u64::MAX,
                x: (*x * w as f32) as i32, y: (*y * h as f32) as i32,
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

    // If a window with this label already exists, navigate it to the new URL
    // so updated master/targets take effect. set_focus() alone leaves the old
    // broadcastTargets stale — the React component never sees the new params.
    if let Some(win) = app.get_webview_window(&label) {
        let url_js = serde_json::to_string(&url).unwrap_or_else(|_| "\"\"".to_string());
        let _ = win.eval(format!("window.location.href = {}", url_js));
        let _ = win.set_focus();
        return Ok(());
    }

    // `?` uses `From<tauri::Error> for AppError` → currently
    // `AppError::Other` (transitional). A future PR should promote
    // window-init errors to a dedicated variant if this becomes
    // a common source of user-visible failures.
    let window = tauri::WebviewWindowBuilder::new(&app, &label, tauri::WebviewUrl::App(url.into()))
        .title(format!("Control — {}", master))
        .inner_size(540.0, 960.0)
        .min_inner_size(270.0, 480.0)
        .resizable(true)
        .build()?;

    // Clean up ALL target streams when the standalone window is closed —
    // the webview JS environment is torn down before React can run its
    // useEffect cleanup, so we must do this from the Rust side.
    //
    // Skip any device that currently has its own active master window:
    // closing window A must not destroy the streams of window B just because
    // B's master was a follower in A's original target list.
    let cleanup_targets = targets.clone();
    let cleanup_app = app.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::Destroyed = event {
            let targets = cleanup_targets.clone();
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

