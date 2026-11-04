# IPC Surface — Metabook

> **Contract**. Every entry below is registered in
> [`src-tauri/src/lib.rs`](../src-tauri/src/lib.rs) via
> `tauri::generate_handler![...]` and is invoked from TypeScript via
> `invoke("<name>", { ... })`. This file is authoritative — the runtime tests
> at `src-tauri/tests/command_surface.rs` cross-check the handler table,
> return-type shapes, and error-erasure rules against what's catalogued here.
>
> **PR-18 fully migrated this surface to `AppResult<T>`.** Every command's
> Rust signature returns `AppResult<T>` where `T` is a struct in
> `src-tauri/src/commands/wire.rs` (or a primitive / tuple / unit for Style-N
> commands). Rejection carries an `AppError { kind, message }` on the wire —
> see [ADR-005](adr/ADR-005-app-error-with-ipc-freeze.md) with the PR-18
> Amendment. The frontend catches errors via `services/appError.ts`.
>
> **What "frozen" means now**. Adding or removing a command, changing a
> parameter name, or changing the *Ok payload* shape of any command below is
> a breaking change and requires a coordinated frontend update. Adding a new
> `AppError` variant is additive on the wire (`{kind, message}` shape is
> preserved) but should still land in the same PR as the frontend
> `AppErrorKind` union entry — the tests
> `error_wire.rs::kind_values_are_stable_camel_case` on the Rust side and
> `appError.test.ts` on the TS side pin the vocabulary.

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
- **Returns**: `String` — e.g. `"5.6.2"`. Style-N (infallible).

### `close_splashscreen`
- **Module**: `src-tauri/src/lib.rs` (inline)
- **Params**: `(app: AppHandle)` — no JS args.
- **Returns**: `void`. Idempotent; safe to retry. Style-N.

### `check_runtime`
- **Module**: `src-tauri/src/commands/script.rs`
- **Params**: none.
- **Returns**: `AppResult<String>` — currently `Ok("Rhai built-in")`.

### `greet`
- **Module**: `src-tauri/src/commands/mod.rs`
- **Params**: `(name: string)`
- **Returns**: `String` — `"Hello, {name}! You've been greeted from Rust!"`. Style-N.
- **Status**: legacy Tauri scaffolding — retained for IPC-surface stability.

---

## ADB / device management

Ok payload structs live in `src-tauri/src/commands/wire.rs`.

### `check_scrcpy`
- **Params**: `customPath?: string`
- **Returns**: `AppResult<BinaryStatus>` — `{ found: bool, message: string }`.
- **Notes**: `found: false` is Ok, not Err — it means scrcpy isn't installed
  or `--version` exited non-zero. IPC-layer failures never occur here.

### `get_devices`
- **Params**: `customPath?: string`
- **Returns**: `AppResult<DevicesOk>` — `{ devices: string[], offline_devices: string[] }`.
  Note the `offline_devices` key stays **snake_case** on the wire for
  historical frontend compatibility.
- **Err**: `AppError::SpawnFailed` (adb missing), `AppError::AdbCli` (non-zero exit).

### `get_mdns_devices`
- **Params**: `customPath?: string`
- **Returns**: `AppResult<MdnsOk>` — `{ services: MdnsService[] }` where
  `MdnsService = { name: string, service: string, address: string }`.
- **Err**: `AppError::SpawnFailed`, `AppError::AdbCli`.

### `adb_connect`
- **Params**: `(window: Window, ip: string, customPath?: string)`
- **Returns**: `AppResult<AdbOk>` — `{ success: bool, message: string }`.
- **Ok semantics**: `success: true` = device connected; `success: false` = adb
  ran but the device refused (`res.message` contains the adb stderr string
  used by `useDeviceRegistry`'s retry heuristic).
- **Err**: `AppError::Timeout` (5s adb-connect timeout — triggers retry),
  `AppError::SpawnFailed`.
- **Emits**: `scrcpy-log`.

### `adb_disconnect`
- **Params**: `(ip: string, customPath?: string)`
- **Returns**: `AppResult<AdbOk>`.
- **Err**: `AppError::SpawnFailed`.

### `adb_pair`
- **Params**: `(window: Window, ip: string, code: string, customPath?: string)`
- **Returns**: `AppResult<AdbOk>` — `success: true` iff adb reported "Successfully paired".
- **Err**: `AppError::SpawnFailed`.
- **Emits**: `scrcpy-log`.

### `adb_shell`
- **Params**: `(device: string, command: string, customPath?: string)`
- **Returns**: `AppResult<AdbShellOk>` — `{ success: bool, output: string }`.
- **Err**: `AppError::SpawnFailed`.

### `push_file`
- **Params**: `(device: string, filePath: string, customPath?: string)`
- **Returns**: `AppResult<AdbOk>` — `{ success: bool, message: string }`.
  `success: true` uses `message: "File pushed to Downloads"`; failures carry
  adb stderr in `message`.
- **Destination**: `/sdcard/Download/`.

### `install_apk`
- **Params**: `(device: string, filePath: string, customPath?: string)`
- **Returns**: `AppResult<AdbOk>` — `success: true` uses `message: "Installed"`.

### `kill_adb`
- **Params**: `(window: Window, customPath?: string)`
- **Returns**: `AppResult<AdbOk>` — `success: true` uses `message: "ADB Stack Terminated"`.
- **Err**: `AppError::SpawnFailed` (adb kill-server failed to spawn).
- **Notes**: Runs `adb kill-server` then a taskkill/pkill fallback (OS-specific).

### `run_terminal_command`
- **Params**: `(device?: string, cmd: string, customPath?: string)`
- **Returns**: `AppResult<TerminalOk>` — `{ success: bool, binary: string, stdout: string, stderr: string }`.
- **Err**: `AppError::InvalidConfig` (empty command), `AppError::SpawnFailed`.

## User API key (coordinated contract change, ADR-011)

All four commands inject a WebviewWindow and reject non-main windows with
invalidConfig / api_key_window_forbidden. Window/state are not invoke arguments.
DTOs contain no secret or secret fragments. Errors retain the existing {kind,message} shape.

### get_api_key_status
- **Params**: none ({}).
- **Returns**: AppResult<ApiKeyStatus> — {configured: bool, storage: 'none'|'system', validation: 'unconfigured'|'unchecked'|'valid'|'invalid'|'network_error'|'service_error'|'config_error', lastValidatedAt: UTC RFC3339|null, revision: safe nonnegative integer}.
- **Err**: io / credential_store_unavailable or credential_store_read_failed.
- **Notes**: Initializes from storage; later reads only metadata, expires valid after 24 hours; no HTTP. Restart resets validity, timestamp and revision.

### set_api_key
- **Params**: (apiKey: string).
- **Returns**: AppResult<SetApiKeyResult> — {saved: bool, validation: ApiKeyOk, state: ApiKeyStatus}.
- **Err**: invalidConfig / api_key_format_invalid; endpoint, network, timeout and storage codes below.
- **Notes**: Trim outer ASCII whitespace; require 1–4096 printable ASCII bytes (0x21–0x7e). Validate before writing. Candidate or write failure preserves original credential/state; saved=true only after storage commit. Success increments revision.

### validate_api_key
- **Params**: none ({}); removed apiKey/url arguments.
- **Returns**: AppResult<ApiKeyOk> — {valid: bool, status: u16, message: string}; exactly the existing three fields.
- **Notes**: Reads current system credential and trusted Rust endpoint. No credential resolves {valid:false,status:0,message:'not_configured'} with no HTTP. GET/X-API-Key, no redirects, connect 5s/total 10s; ignores response body.
- **HTTP codes**: 2xx / valid; 401,403 / invalid_key; 429 / rate_limited; 5xx / service_unavailable; other / unexpected_status. status preserves remote HTTP number.
- **Err**: network / api_key_network_unavailable; timeout / api_key_validation_timeout; invalidConfig / api_key_endpoint_not_configured or api_key_endpoint_invalid; io / credential_store_unavailable or credential_store_read_failed.
- **State**: HTTP/network attempts update lastValidatedAt; configuration/storage failures do not refresh it. Current-key failures revoke valid; candidate failures do not. Fetch full status after validation. Operations are serialized; external edits during HTTP cannot grant the replacement credential valid state.

### delete_api_key
- **Params**: none ({}).
- **Returns**: AppResult<ApiKeyStatus> — unconfigured, storage=none, lastValidatedAt=null; revision increments even on repeated deletion.
- **Err**: io / credential_store_unavailable or credential_store_delete_failed.
- **Notes**: Failure preserves original state. No HTTP; no impact on existing device/script processes.

Storage write errors use io / credential_store_write_failed; unavailable/locked/access-denied
storage uses io / credential_store_unavailable. No raw keyring/reqwest error text is exposed.
See api-spec.md for examples and ADR-011 for public Cargo configuration and debug E2E isolation.

### `screencap_device`
- **Params**: `(device: string, customPath?: string)`
- **Returns**: `AppResult<Uint8Array>` — raw PNG bytes.
- **Err**: `AppError::AdbCli`.

### `batch_push_file`
- **Params**: `(devices: string[], filePath: string, customPath?: string)`
- **Returns**: `AppResult<BatchResult[]>` — per-device `{ device, success, error? }`.
- **Notes**: Per-device failures are Ok (surface in `error` field);
  the outer Result is always Ok in the current implementation.

### `batch_install_apk`
- **Params**: `(devices: string[], filePath: string, customPath?: string)`
- **Returns**: `AppResult<BatchResult[]>`.

### `batch_adb_command`
- **Params**: `(devices: string[], cmd: string, customPath?: string)`
- **Returns**: `AppResult<BatchResult[]>`.

---

## scrcpy setup / update

### `list_scrcpy_options`
- **Params**: `(device: string, arg: string, customPath?: string)`
- **Returns**: `AppResult<ScrcpyOptionsOk>` — `{ success: bool, output: string }`.
- **Err**: `AppError::SpawnFailed`.

### `get_render_drivers`
- **Params**: `customPath?: string`
- **Returns**: `AppResult<RenderDriversOk>` — camelCase over the wire:
  `{ hostOs, supportsRenderDriver, detectedDrivers[], supportedDrivers[{id,label}], diagnostics }`.
- **Err**: `AppError::SpawnFailed`.

### `download_scrcpy`
- **Params**: `(window: Window)`
- **Returns**: `AppResult<()>`.
- **Err**: `AppError::InvalidConfig` (unknown OS/arch), `AppError::Network`,
  `AppError::Io` (from zip / tar / fs).
- **Emits**: `scrcpy-status` events with `type: "downloading" | "download-progress" | "download-complete"`.

### `get_videos_dir`
- **Params**: `(app_handle: AppHandle)`
- **Returns**: `AppResult<String>` — resolved Tauri Videos directory.
- **Err**: `AppError::PathResolve`.

### `save_report`
- **Params**: `(app_handle: AppHandle, content: string, name: string)`
- **Returns**: `AppResult<String>` — final path written under Downloads/.
- **Err**: `AppError::PathResolve` (Downloads dir), `AppError::Io` (write failure).

### `get_scrcpy_bin_dir`
- **Params**: none.
- **Returns**: `AppResult<String>` — resolved `<exe_dir>/scrcpy-bin` (or the exe dir itself).

### `check_scrcpy_update`
- **Params**: `customPath?: string`
- **Returns**: `AppResult<UpdateCheckOk>` — snake_case over the wire:
  `{ update_available: bool, local_version: string | null, latest_version: string | null, message?: string }`.
  The optional `message` is populated only on informational branches
  ("Scrcpy not installed or not working", "Could not fetch latest release: ...").
  Genuine network failures still resolve here — the command never rejects.

---

## Mirror / video session

### `disconnect_control`
- **Params**: `(device: string, customPath?: string)`
- **Returns**: `AppResult<()>`.
- **Notes**: Removes control socket, kills headless server, `adb forward --remove`.

### `ensure_control_socket`
- **Params**: `(app: AppHandle, device: string)`
- **Returns**: `AppResult<()>`. Idempotent.
- **Err**: same as `start_mirror_stream` — routes through the same
  `start_server_and_connect` helper.

### `start_mirror_stream`
- **Params**: `(app, device: string, config: DeviceStreamConfig, on_frame: Channel<FramePayload>)`
- **Returns**: `AppResult<[u32, u32]>` — `(width, height)` from the session header.
- **Err**: `AppError::ScrcpyStartTimeout` (port-tagged; server didn't come
  up in 15s), `AppError::Timeout` (control-socket connect / codec read /
  session-header read), `AppError::AdbCli` (adb push or forward non-zero
  exit), `AppError::SpawnFailed` (adb / scrcpy-server spawn),
  `AppError::ScrcpyProtocol` (codec-id or session-header read /
  MSB flag), `AppError::BinaryNotFound` (missing scrcpy-server.jar).
- **Preempts** any existing stream for the same device.
- `DeviceStreamConfig` (camelCase JSON):
  ```
  { customPath?, maxSize?, maxFps?, bitrate?, rotation?, ... }
  ```
- `FramePayload` variants: `Meta { width, height }`, `Frame { data, keyframe }`, `Ended`.

### `stop_mirror_stream`
- **Params**: `(device: string)`
- **Returns**: `AppResult<()>`.

### `stop_device_stream`
- **Params**: `(app, device: string)`
- **Returns**: `AppResult<()>`.

### `broadcast_input`
- **Params**: `(devices: string[], event: GroupInputEvent)`
- **Returns**: `AppResult<()>`.

### `get_stream_size`
- **Params**: `(device: string)`
- **Returns**: `[u32, u32]` — Style-N; `[0, 0]` when no active stream.

### `reset_device_video`
- **Params**: `(device: string)`
- **Returns**: `AppResult<()>`.

### `open_device_window`
- **Params**: `(app: AppHandle, master: string, targets: string[])`
- **Returns**: `AppResult<()>`.
- **Err**: `AppError::WindowInit` (WebviewWindowBuilder::build failure).
- **Notes**: Opens a `WebviewWindow` at `/device-window?master=<...>&targets=<csv>`.

---

## Direct input (single device)

### `send_touch`
- **Params**: `(device: string, x: i32, y: i32)`
- **Returns**: `AppResult<()>`. Down then Up 50ms apart.
- **Err**: `AppError::DeviceNotConnected`.

### `send_swipe`
- **Params**: `(device: string, x1, y1, x2, y2, durationMs: u32)`
- **Returns**: `AppResult<()>`. Move events every 10ms.
- **Err**: `AppError::DeviceNotConnected`.

### `send_text`
- **Params**: `(device: string, text: string)`
- **Returns**: `AppResult<()>`.
- **Err**: `AppError::DeviceNotConnected`.

### `send_key`
- **Params**: `(device: string, keycode: string)`
- **Returns**: `AppResult<()>`. Accepts `"HOME"`, `"BACK"`, `"RECENT"`, `"POWER"`, ...
- **Err**: `AppError::DeviceNotConnected`, `AppError::InvalidConfig` (unknown keycode).

---

## Rhai script engine

### `list_scripts`
- **Params**: `(scriptsDir: string)`
- **Returns**: `AppResult<string[]>` — paths relative to `scripts_dir`.
- **Err**: `AppError::Io`.

### `run_script`
- **Params**: `(scriptPath: string, devices: string[], scriptsDir: string, app_handle)`
- **Returns**: `AppResult<String>` — a `run_id` shared by all device tasks.
- **Err**: `AppError::Script`.
- **Emits**: `script-log`.

### `stop_script`
- **Params**: `(scriptId: string)`
- **Returns**: `AppResult<()>`. Idempotent — unknown ids are silently ignored.

### `open_in_finder`
- **Params**: `(path: string)`
- **Returns**: `AppResult<()>`. Per-OS reveal in file manager.
- **Err**: `AppError::SpawnFailed`.

---

## Error contract (post-PR-18)

Every command returning `AppResult<T>` rejects the JS `Promise` with an
`AppError`-shaped object on the wire:

```json
{ "kind": "adbCli", "message": "adb: no devices found" }
```

The `kind` vocabulary (locked by
`src-tauri/tests/error_wire.rs::kind_values_are_stable_camel_case`
and mirrored in `src/services/appError.ts::AppErrorKind`):

| kind | Rust variant | Typical origin |
|---|---|---|
| `deviceNotConnected` | `AppError::DeviceNotConnected(String)` | control socket closed / no scrcpy-server on device |
| `binaryNotFound` | `AppError::BinaryNotFound(String)` | (currently unused at IPC layer; reserved) |
| `scrcpyStartTimeout` | `AppError::ScrcpyStartTimeout(u16)` | scrcpy-server didn't accept connections on port — payload is the port number |
| `timeout` | `AppError::Timeout(String)` | adb-connect 5s timeout, control socket read timeout, etc. |
| `spawnFailed` | `AppError::SpawnFailed(String)` | external process (adb / scrcpy / open) never started |
| `adbCli` | `AppError::AdbCli(String)` | adb ran but returned non-zero exit; payload is stderr |
| `scrcpyProtocol` | `AppError::ScrcpyProtocol(String)` | scrcpy control-socket protocol violation |
| `script` | `AppError::Script(String)` | Rhai runtime error surfaced by `run_script` |
| `invalidConfig` | `AppError::InvalidConfig(String)` | malformed input (unknown keycode, empty command, unrecognised OS) |
| `pathResolve` | `AppError::PathResolve(String)` | Tauri `Manager::path()` resolver failure (video_dir, download_dir, resource_dir) |
| `windowInit` | `AppError::WindowInit(String)` | `WebviewWindowBuilder::build` failure |
| `io` | `AppError::Io(String)` | filesystem / zip / tar extraction |
| `network` | `AppError::Network(String)` | reqwest send/build error |
| `other` | `AppError::Other(String)` | reserved safety valve; no production callers as of PR-18 follow-up |

Ok-branch `success: bool` fields (survivors of the pre-PR-18 envelopes) do
**not** encode IPC failure — they encode *business* failure:

- `AdbOk.success: false` on `adb_connect` = "adb ran but the device refused".
  IPC-layer failures are `Err(AppError::*)` instead.
- Similarly for `adb_pair`, `push_file`, `install_apk`, `kill_adb`.
- `BinaryStatus.found: false` on `check_scrcpy` = "scrcpy isn't installed".

The `useDeviceRegistry` retry heuristic depends on this distinction: it
inspects `AdbOk.message` for `"failed to connect"` / `"cannot connect"`
substrings (business failure) AND catches `AppError::Timeout` (IPC failure)
to trigger the disconnect-and-reconnect retry.

---

## Emitted events (Rust → frontend)

For completeness — these are `app.emit(...)` targets, not `#[tauri::command]`s,
but the frontend contract depends on them:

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

## Verification checklist

Before merging any refactor PR:

- [ ] `cargo test --manifest-path src-tauri/Cargo.toml` passes. In particular:
  - [ ] `tests/command_surface.rs::ipc_surface_matches_handler_table` (names in this doc match lib.rs)
  - [ ] `tests/command_surface.rs::every_tauri_command_returns_appresult_or_style_n` (return-type lint)
  - [ ] `tests/command_surface.rs::no_stringly_error_erasure_in_command_bodies` (no `.map_err(|e| e.to_string())` inside command bodies)
  - [ ] `tests/error_wire.rs` (kind vocabulary + JSON shape)
- [ ] `npm run lint` (tsc --noEmit) passes.
- [ ] `npm test` passes, including `services/__tests__/appError.test.ts` and the `checkScrcpyUpdate` default shape.
- [ ] Manual smoke: launch the app, connect a device (USB or wireless), start a mirror stream, run one `.rhai` script. Trigger an `adb connect` to a non-responsive IP and confirm the retry logic still fires (indicates `kind === 'timeout'` catch is reached).
