# IPC Surface — Metabook

> **Contract**. Every entry below is registered in
> [`src-tauri/src/lib.rs`](../src-tauri/src/lib.rs) via
> `tauri::generate_handler![...]` and is invoked from TypeScript via
> `invoke("<name>", { ... })`. This file is authoritative — the runtime test
> at `src-tauri/tests/command_surface.rs` cross-checks the handler table
> against the names catalogued here.
>
> **Frozen surface**. Every refactor commit must leave this file's diff
> empty. Adding or removing a command, changing a parameter name, or
> changing a return type is a **breaking change** and requires a coordinated
> frontend update. Reorganising module locations while keeping the same
> public command names is a refactor and is fine.

Total commands registered: **44** (42 under `commands::*`, 2 inline in
`lib.rs`).

Convention: unless otherwise noted, `custom_path: Option<String>` is the
optional user-selected scrcpy install folder. Parameter names use
`camelCase` on the JS side (Tauri auto-converts from Rust `snake_case`).

---

## Version / lifecycle

### `get_app_version`
- **Module**: `src-tauri/src/lib.rs` (inline)
- **Params**: `(app: AppHandle)` — Tauri-injected, no JS args.
- **Returns**: `String` — e.g. `"5.6.2"`.

### `close_splashscreen`
- **Module**: `src-tauri/src/lib.rs` (inline)
- **Params**: `(app: AppHandle)` — no JS args.
- **Returns**: `void`. Idempotent; safe to retry.

### `check_runtime`
- **Module**: `src-tauri/src/commands/script.rs`
- **Params**: none.
- **Returns**: `Result<String, String>` — currently `Ok("Rhai built-in")`.

### `greet`
- **Module**: `src-tauri/src/commands/mod.rs`
- **Params**: `(name: string)`
- **Returns**: `String` — `"Hello, {name}! You've been greeted from Rust!"`.
- **Status**: legacy Tauri scaffolding — retained for IPC-surface stability.
  Not called by the current frontend. Safe to remove in a future breaking-change
  release; do NOT remove during pure-refactor PRs.

---

## ADB / device management

### `check_scrcpy`
- **Module**: `src-tauri/src/commands/adb.rs`
- **Params**: `custom_path?: string`
- **Returns**: `serde_json::Value` — `{ found: bool, message: string }`.

### `get_devices`
- **Module**: `src-tauri/src/commands/adb.rs`
- **Params**: `custom_path?: string`
- **Returns**: `serde_json::Value` — `{ devices: string[], offline_devices: string[] }` or `{ error: string }`.

### `get_mdns_devices`
- **Module**: `src-tauri/src/commands/adb.rs`
- **Params**: `custom_path?: string`
- **Returns**: `serde_json::Value` — mdns service list (deduped).

### `adb_connect`
- **Module**: `src-tauri/src/commands/adb.rs`
- **Params**: `(window: Window, ip: string, custom_path?: string)`
- **Returns**: `Result<serde_json::Value, string>` — `{ success: bool, message: string }`.
- Emits: `scrcpy-log`.
- 5s timeout on the underlying `adb connect`.

### `adb_disconnect`
- **Module**: `src-tauri/src/commands/adb.rs`
- **Params**: `(ip: string, custom_path?: string)`
- **Returns**: `Result<serde_json::Value, string>` — `{ success: bool, message: string }`.

### `adb_pair`
- **Module**: `src-tauri/src/commands/adb.rs`
- **Params**: `(window: Window, ip: string, code: string, custom_path?: string)`
- **Returns**: `Result<serde_json::Value, string>` — `{ success: bool, message: string }`.

### `adb_shell`
- **Module**: `src-tauri/src/commands/adb.rs`
- **Params**: `(device: string, command: string, custom_path?: string)`
- **Returns**: `serde_json::Value` — `{ success: bool, output?: string, error?: string }`.

### `push_file`
- **Module**: `src-tauri/src/commands/adb.rs`
- **Params**: `(device: string, file_path: string, custom_path?: string)`
- **Returns**: `serde_json::Value` — `{ success: bool, message: string }`.
- Destination is `/sdcard/Download/`.

### `install_apk`
- **Module**: `src-tauri/src/commands/adb.rs`
- **Params**: `(device: string, file_path: string, custom_path?: string)`
- **Returns**: `serde_json::Value` — `{ success: bool, message: string }`.

### `kill_adb`
- **Module**: `src-tauri/src/commands/adb.rs`
- **Params**: `(window: Window, custom_path?: string)`
- **Returns**: `Result<serde_json::Value, string>`.
- Runs `adb kill-server` plus OS-specific taskkill/pkill fallback.

### `run_terminal_command`
- **Module**: `src-tauri/src/commands/adb.rs`
- **Params**: `(device?: string, cmd: string, custom_path?: string)`
- **Returns**: `serde_json::Value` — `{ output?: string, error?: string }`.
- Free-form adb/scrcpy invocation with a POSIX-ish argv splitter and
  automatic `-s <serial>` injection when `device` is provided.

### `validate_api_key`
- **Module**: `src-tauri/src/commands/adb.rs`
- **Params**: `(api_key: string, url: string)`
- **Returns**: `serde_json::Value` — `{ valid: bool, message?: string }`.
- HTTP GET with the `X-API-Key` header.

### `screencap_device`
- **Module**: `src-tauri/src/commands/adb.rs`
- **Params**: `(device: string, custom_path?: string)`
- **Returns**: `Result<Uint8Array, string>` — raw PNG bytes from `adb exec-out screencap -p`.

### `batch_push_file`
- **Module**: `src-tauri/src/commands/adb.rs`
- **Params**: `(devices: string[], file_path: string, custom_path?: string)`
- **Returns**: `Result<BatchResult[], string>`.

### `batch_install_apk`
- **Module**: `src-tauri/src/commands/adb.rs`
- **Params**: `(devices: string[], file_path: string, custom_path?: string)`
- **Returns**: `Result<BatchResult[], string>`.

### `batch_adb_command`
- **Module**: `src-tauri/src/commands/adb.rs`
- **Params**: `(devices: string[], cmd: string, custom_path?: string)`
- **Returns**: `Result<BatchResult[], string>`.

---

## scrcpy setup / update

### `list_scrcpy_options`
- **Module**: `src-tauri/src/commands/setup.rs`
- **Params**: `(device: string, arg: string, custom_path?: string)`
- **Returns**: `serde_json::Value` — `{ output?: string, error?: string }`.
- E.g. `arg = "--list-encoders"`, `--list-cameras`.

### `get_render_drivers`
- **Module**: `src-tauri/src/commands/setup.rs`
- **Params**: `custom_path?: string`
- **Returns**: `serde_json::Value` — `{ hostOs, supportsRenderDriver, supportedDrivers }`.

### `download_scrcpy`
- **Module**: `src-tauri/src/commands/setup.rs`
- **Params**: `(window: Window)`
- **Returns**: `Result<(), string>`.
- Emits: `scrcpy-status` events with `type: "downloading" | "download-progress" | "download-complete"`.

### `get_videos_dir`
- **Module**: `src-tauri/src/commands/setup.rs`
- **Params**: `(app_handle: AppHandle)`
- **Returns**: `Result<string, string>` — resolved Tauri Videos directory.

### `save_report`
- **Module**: `src-tauri/src/commands/setup.rs`
- **Params**: `(app_handle: AppHandle, content: string, name: string)`
- **Returns**: `Result<string, string>` — final path written under Downloads/.

### `get_scrcpy_bin_dir`
- **Module**: `src-tauri/src/commands/setup.rs`
- **Params**: none.
- **Returns**: `Result<string, string>` — resolved `<exe_dir>/scrcpy-bin` (or the exe dir itself).

### `check_scrcpy_update`
- **Module**: `src-tauri/src/commands/setup.rs`
- **Params**: `custom_path?: string`
- **Returns**: `serde_json::Value` — `{ update_available: bool, local_version?, latest_version? }`.

---

## Mirror / video session

### `disconnect_control`
- **Module**: `src-tauri/src/commands/mirror.rs`
- **Params**: `(state: ControlState, scrcpy_state: ScrcpyState, device: string, custom_path?: string)`
- **Returns**: `Result<(), string>`.
- Removes control socket, kills headless server, `adb forward --remove`.

### `ensure_control_socket`
- **Module**: `src-tauri/src/commands/mirror.rs`
- **Params**: `(app: AppHandle, device: string)`
- **Returns**: `Result<(), string>`. Idempotent.

### `start_mirror_stream`
- **Module**: `src-tauri/src/commands/mirror.rs`
- **Params**: `(app, control_state, scrcpy_state, mirror_state, device: string, config: DeviceStreamConfig, on_frame: Channel<FramePayload>)`
- **Returns**: `Result<[width: u32, height: u32], string>`.
- Preempts any existing stream for the same device.
- `DeviceStreamConfig` (camelCase JSON):
  ```
  { customPath?, maxSize?, maxFps?, bitrate?, rotation?, ... }
  ```
- `FramePayload` variants: `Meta { width, height }`, `Frame { ... }`, `Released`, ...

### `stop_mirror_stream`
- **Module**: `src-tauri/src/commands/mirror.rs`
- **Params**: `(mirror_state, scrcpy_state, control_state, device: string)`
- **Returns**: `Result<(), string>`.

### `stop_device_stream`
- **Module**: `src-tauri/src/commands/mirror.rs`
- **Params**: `(app, _mirror, _scrcpy, _control, device: string)` — three State args unused (kept for backwards-compat).
- **Returns**: `Result<(), string>`.

### `broadcast_input`
- **Module**: `src-tauri/src/commands/mirror.rs`
- **Params**: `(state: ControlState, devices: string[], event: GroupInputEvent)`
- **Returns**: `Result<(), string>`.

### `get_stream_size`
- **Module**: `src-tauri/src/commands/mirror.rs`
- **Params**: `(state: ControlState, device: string)`
- **Returns**: `[width: u32, height: u32]` — `[0, 0]` when no active stream.

### `reset_device_video`
- **Module**: `src-tauri/src/commands/mirror.rs`
- **Params**: `(state: ControlState, device: string)`
- **Returns**: `Result<(), string>`.
- Sends `ScrcpyControlMsg::ResetVideo` so a re-attached listener gets a fresh keyframe.

### `open_device_window`
- **Module**: `src-tauri/src/commands/mirror.rs`
- **Params**: `(app: AppHandle, master: string, targets: string[])`
- **Returns**: `Result<(), string>`.
- Opens a `WebviewWindow` at `/device-window?master=<...>&targets=<csv>`.

---

## Direct input (single device)

### `send_touch`
- **Module**: `src-tauri/src/commands/input.rs`
- **Params**: `(state: ControlState, device: string, x: i32, y: i32)`
- **Returns**: `Result<(), string>`. Down then Up 50ms apart.

### `send_swipe`
- **Module**: `src-tauri/src/commands/input.rs`
- **Params**: `(state: ControlState, device: string, x1, y1, x2, y2, duration_ms: u32)`
- **Returns**: `Result<(), string>`. Move events every 10ms.

### `send_text`
- **Module**: `src-tauri/src/commands/input.rs`
- **Params**: `(state: ControlState, device: string, text: string)`
- **Returns**: `Result<(), string>`.

### `send_key`
- **Module**: `src-tauri/src/commands/input.rs`
- **Params**: `(state: ControlState, device: string, keycode: string)`
- **Returns**: `Result<(), string>`. Accepts `"HOME"`, `"BACK"`, `"RECENT"`, `"POWER"`, ...

---

## Rhai script engine

### `list_scripts`
- **Module**: `src-tauri/src/commands/script.rs`
- **Params**: `(scripts_dir: string)`
- **Returns**: `Result<string[], string>` — paths relative to `scripts_dir`, e.g. `"dy/full_comment.rhai"`. Skips `lib/`, `configs/`, hidden dirs, `__pycache__`.

### `run_script`
- **Module**: `src-tauri/src/commands/script.rs`
- **Params**: `(script_state, script_path: string, devices: string[], scripts_dir: string, app_handle)`
- **Returns**: `Result<string, string>` — a `run_id` shared by all device tasks.
- Emits: `script-log`.

### `stop_script`
- **Module**: `src-tauri/src/commands/script.rs`
- **Params**: `(script_state, script_id: string)`
- **Returns**: `Result<(), string>`. Cancels the shared token.

### `open_in_finder`
- **Module**: `src-tauri/src/commands/script.rs`
- **Params**: `(path: string)`
- **Returns**: `Result<(), string>`. Per-OS reveal in file manager.

---

## Emitted events (Rust → frontend)

For completeness — these are `app.emit(...)` targets, not `#[tauri::command]`s, but the frontend contract depends on them:

| Event                    | Payload shape                                                | Emitted from                                    |
|--------------------------|--------------------------------------------------------------|-------------------------------------------------|
| `scrcpy-log`             | `string` (newline-separated lines OK)                        | adb.rs, setup.rs, mirror.rs, script.rs           |
| `scrcpy-status`          | `{ device, running }` OR `{ type: "downloading" \| "download-progress" \| "download-complete", ... }` | setup.rs (download), mirror.rs (status)          |
| `device-list-changed`    | `string[]`                                                    | `spawn_adb_device_tracker` in commands/adb.rs    |
| `stream-died`            | `{ device: string, reason?: string }`                        | mirror.rs                                       |
| `stream-released`        | `{ device: string }`                                         | mirror.rs                                       |
| `script-log`             | `{ run_id, device?, line }`                                  | script.rs                                       |
| `download-progress`      | `{ percent: number }` (legacy — may be replaced by `scrcpy-status`) | setup.rs                                        |

---

## Return-envelope styles in current code

Three legacy styles coexist. New commands must not introduce a fourth.

1. **`serde_json::Value` with success envelope**: `{ success: bool, message: string }` — most legacy ADB commands. From Tauri's perspective the call never fails.
2. **`Result<T, String>`**: modern commands (mirror, input, script, batch, save_report, get_videos_dir, download_scrcpy). Rejection surfaces as a JS-side `Promise` reject with the string.
3. **`Result<serde_json::Value, String>`**: hybrid — `adb_connect`, `adb_pair`, `adb_disconnect`, `kill_adb`, `batch_*`.

**Frozen contract**: once `AppError` is introduced by PR-7 of the refactor plan, its `Serialize` impl must reproduce whichever legacy envelope each command currently emits. A per-command "typical success shape" and "typical error shape" pair should be pinned here.

---

## Verification checklist

Before merging any refactor PR:

- [ ] `git diff docs/ipc-surface.md` prints nothing.
- [ ] `cargo test --manifest-path src-tauri/Cargo.toml --test command_surface` passes.
- [ ] Manual smoke: launch the app, connect a device (USB or wireless), start a mirror stream, run one `.rhai` script. See CLAUDE.md for the full three-pillar walkthrough.
