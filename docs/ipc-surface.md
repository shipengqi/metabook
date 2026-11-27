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

All five commands inject a WebviewWindow and reject non-main windows with
invalidConfig / api_key_window_forbidden. Window/state are not invoke arguments.
DTOs contain no secret or secret fragments. Errors retain the existing {kind,message} shape.

### get_api_key_status
- **Params**: none ({}).
- **Returns**: AppResult<ApiKeyStatus> — {configured: bool, storage: 'none'|'system', validation: 'unconfigured'|'unchecked'|'valid'|'invalid'|'network_error'|'service_error'|'config_error', lastValidatedAt: UTC RFC3339|null, revision: safe nonnegative integer}.
- **Err**: io / credential_store_unavailable or credential_store_read_failed.
- **Notes**: Initializes from storage; later reads only metadata, expires valid after 24 hours; no HTTP. Restart resets validity, timestamp and revision.

### get_client_id
- **Params**: none.
- **Returns**: string — stable client ID (`mb-<32 hex>`), persisted in the native credential store (`client-id` account) and mirrored to the app config dir as a fallback cache.
- **Err**: none. Not a secret; shown in the API key settings dialog.
- **Notes**: Same ID is sent as `X-Client-Id` on validation/task requests. Scripts can read it via `client_id()`.

### set_api_key
- **Params**: (apiKey: string).
- **Returns**: AppResult<SetApiKeyResult> — {saved: bool, validation: ApiKeyOk, state: ApiKeyStatus}.
- **Err**: invalidConfig / api_key_format_invalid; endpoint, network, timeout and storage codes below.
- **Notes**: Trim outer ASCII whitespace; require 1–4096 printable ASCII bytes (0x21–0x7e). Validate before writing; this save-time validation carries `X-Bind-Client: 1` so livesrv binds/rebinds the Key to this Windows client and disables the previous Key bound to it. Candidate or write failure preserves original credential/state; saved=true only after storage commit. Success increments revision.

### validate_api_key_candidate
- **Params**: (apiKey: string).
- **Returns**: AppResult<ApiKeyOk> — {valid: bool, status: u16, message: string}; same three safe fields.
- **Err**: invalidConfig / api_key_format_invalid; endpoint, network and timeout codes below. No storage errors.
- **Notes**: Validates the supplied candidate only. Never reads, writes, deletes, or mutates stored credential/state, never grants the app gate, and never carries `X-Bind-Client` (server-side binding is a save-only side effect). UI enables Save only after valid=true; Save still re-validates before writing. Same trim/format rules as set_api_key, same GET/X-API-Key/timeouts/status mapping as validate_api_key.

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
See [the API key spec](api-key-spec.md) for examples and [ADR-011](adr/ADR-011-user-api-key.md) for public Cargo configuration and debug E2E isolation.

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
- **Emits**: `script-log`; `script-stopped` once per run, after all device
  tasks have settled (see Emitted events below).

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
but the frontend contract depends on them. Payload shapes here are
**descriptive, not frozen**: ADR-005's three frozen items are command Ok
payloads, the `AppError` kind vocabulary, and the `{ kind, message }`
error object. `tests/command_surface.rs::emitted_event_payloads_match_rust_ts_and_docs`
cross-checks this table against the Rust emit sites and the TS `listen`
generics, so a row that drifts now fails CI instead of misleading a
consumer.

| Event                 | Payload shape                                                | Emitted from                                                                                                  | TS listen                                    |
|-----------------------|--------------------------------------------------------------|---------------------------------------------------------------------------------------------------------------|----------------------------------------------|
| `scrcpy-log`          | `string` (newline-separated lines OK)                        | `commands/adb.rs:243-304,494,517` (adb only)                                                                   | `useLogs.ts:45` `listen<string>`             |
| `device-list-changed` | `null` / unit `()`                                           | `spawn_adb_device_tracker`, `commands/adb.rs:120`                                                             | `useDeviceRegistry.ts:289` (payload ignored) |
| `stream-died`         | `string` (device serial)                                     | `commands/mirror.rs:695`                                                                                       | `DeviceStream.tsx:236` `listen<string>`      |
| `stream-released`     | `string` (device serial)                                     | `commands/mirror.rs:971`                                                                                       | `DeviceStream.tsx:213` `listen<string>`      |
| `script-log`          | `{ id: string, line: string, stream: 'stdout' \| 'stderr' }` | `runner.rs:226-233,340-347,351-357`; `bindings/mod.rs:90-105`; `bindings/screenshot.rs:144-151,186-193` (7) | `useScriptEngine.ts:20`                      |
| `script-stopped`      | `{ id: string }`                                             | `runner.rs::launch` per-run supervisor                                                                         | `useScriptEngine.ts`                         |

`scrcpy-status` used to be listed as `{ device, running }`, but no Rust
code ever emitted it — only a frontend `listen<any>` and a comment remain.
It is removed because a row with no emit site cannot be cross-checked and
is therefore a false contract. The dead frontend listener is a follow-up.

**Run terminal confirmation.** `script-stopped` carries the same `id` as
`script-log` (the shared `run_id`). It fires exactly once per run, after
every device task has settled, its per-device headless cleanup has run,
and the `run_id` has been deregistered — for **both** user cancellation
and natural completion. The frontend moves to `stopped` only on receipt;
while waiting it shows a `stopping` state with the Stop button disabled.
A 15s UI-side fallback appends a warning log line if no confirmation
arrives, and deliberately does **not** claim the stop succeeded. Cancelled
runs still emit no `script-log` line (`emit_result` suppresses them).

**Generated TypeScript types.** The Ok-payload DTOs in `commands/wire.rs`
and the `GroupInputEvent` enum in `commands/mirror.rs` are the source of
truth for `src/types/generated/*.ts`, produced by `npm run gen:ts` via the
`export-ts` Cargo feature (off by default — no runtime dependency, no
change to this wire surface). `npm run lint` and a CI `git status` check
keep the generated files current. `AppError` stays hand-written because
its kind vocabulary is frozen by ADR-005 and pinned by
`tests/error_wire.rs`; `FramePayload` stays hand-written because it travels
over a binary Tauri `Channel`, not serde JSON.

---

## Verification checklist

Before merging any refactor PR:

- [ ] `cargo test --manifest-path src-tauri/Cargo.toml` passes. In particular:
  - [ ] `tests/command_surface.rs::ipc_surface_matches_handler_table` (names in this doc match lib.rs)
  - [ ] `tests/command_surface.rs::emitted_event_payloads_match_rust_ts_and_docs` (event payloads: doc ↔ Rust emit ↔ TS listen)
  - [ ] `tests/command_surface.rs::http_binding_uses_explicit_timeouts` and `::sleep_binding_validates_finite_secs`
  - [ ] `tests/command_surface.rs::every_tauri_command_returns_appresult_or_style_n` (return-type lint)
  - [ ] `tests/command_surface.rs::no_stringly_error_erasure_in_command_bodies` (no `.map_err(|e| e.to_string())` inside command bodies)
  - [ ] `tests/error_wire.rs` (kind vocabulary + JSON shape)
- [ ] `npm run lint` (tsc --noEmit) passes.
- [ ] `npm run gen:ts` leaves `src/types/generated/` unchanged (CI enforces with `git status --porcelain`).
- [ ] `npm test` passes, including `services/__tests__/appError.test.ts`.
- [ ] Manual smoke: launch the app, connect a device (USB or wireless), start a mirror stream, run one `.rhai` script. Trigger an `adb connect` to a non-responsive IP and confirm the retry logic still fires (indicates `kind === 'timeout'` catch is reached).
