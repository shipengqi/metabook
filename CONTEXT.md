# CONTEXT.md — Metabook domain vocabulary

The precise meaning of the words this codebase uses. Any new module,
comment, or ADR must use these terms as defined — if a concept isn't
here yet, add it, don't quietly reinvent a synonym.

Companion to [CLAUDE.md](CLAUDE.md) (agent-facing rules) and
[docs/adr/](docs/adr/) (architecture decisions).

---

## Frontend

### Device
An Android device visible to `adb`, identified by its **serial**
string (`emulator-5554`, `192.168.1.42:5555`, hex USB serial, …).
Not the same as the physical hardware — reboot/unplug produces a new
identity in ADB's eyes.

### Serial
The stable-per-session identifier for a Device. Always a `string` on
the wire and in TypeScript; never parsed into components. IP:port
serials come from wireless ADB; other serials from USB / emulators.

### Session
One live `scrcpy` mirroring + control connection for a Device.
Distinguished from a **Group Control window** (which has one master
Session and N follower control sockets). A Session owns:

- A TCP video stream (`start_mirror_stream`)
- A TCP control socket (`ensure_control_socket`)
- A `scrcpy-server` child process on the host
- A per-device slot in `ControlState`, `MirrorState`, `ScrcpyState`

### Script
A `.rhai` file the user selects via the Rhai runtime. Executes
against N Devices concurrently (each on its own `spawn_blocking`
thread). Emits `script-log` events with a shared `run_id`.

### Coord
A named `(rx, ry)` pair in `automation/configs/ui_coords.json` with
each component in `[0.0, 1.0]`. Resolved to pixel `(x, y)` per
Device via `resolve_coord` — the same key gives different pixel
coordinates for a 1080×2400 phone vs a 2400×1080 tablet.

### Task
A remote work item fetched by a Script via `fetch_task(name)`. The
backend URL and API key live in `automation/configs/backend.json`.
Not to be confused with `tokio::task` — always say **Task** for the
Rhai-side concept.

### Snapshot / Screencap
A raw PNG from `adb exec-out screencap -p` for one Device. Legacy
Windows adb.exe corrupted these with CRLF; the CRLF reversal in
`domain::adb::strip_legacy_crlf` restores byte-clean PNGs.

### Group
A user-created collection of Serials, persisted in
`localStorage.scrcpy_multi_groups`. `activeGroupId === 'all'` is the
implicit "no filter" pseudo-group. Groups are frontend-only; the
Rust side sees only individual Serials.

### ScrcpyPath
The optional user-set folder that contains the `scrcpy` executable.
`None` / empty string means "use bundled or system PATH." Stored in
`ScrcpyConfig.scrcpyPath` and threaded to every Tauri command as
`customPath`.

### ScrcpyConfig
The per-run scrcpy launch options (bitrate, fps, resolution, HID
flags, path). Owned by `useScrcpyConfig`, persisted debounced to
`localStorage.scrcpy_config`. Per-device overrides live in
`useDeviceConfigs`.

---

## Rust backend

### AdbClient (`domain/adb.rs`)
The typed façade over the `adb` CLI. One per resolved binary path.
Owns argv construction, `CREATE_NO_WINDOW` on Windows, `push`,
`install_apk`, `shell`, `connect`, `disconnect`, `pair`,
`screencap_png`, and `fanout` (concurrent per-device dispatch).

### BinaryResolver (`domain/binary.rs`)
Locates `adb` / `scrcpy` / `app_process` via a 5-tier fallback
(custom folder → bundled resource → exe-dir sibling → cwd sibling →
system PATH). Memoises resolutions when no custom folder is
supplied. One instance per app process, held by a `OnceLock` in
`commands/mod.rs`.

### ControlChannel (planned — currently `ControlSocket`)
The value stored in `ControlState.sockets` for one active Session.
Bundles: a `broadcast::Sender<ScrcpyControlMsg>`, the video
dimensions, an `adb forward` host port, an `adb_path`, and a
`session_id` used to evict stale sockets when a new Session takes
over the same Device.

### ControlSocket
Current name of the type described under **ControlChannel**; a
future PR-14 (`DeviceRegistry`) may rename it. Interchangeable with
"per-device control state slot" in comments.

### DeviceRegistry (planned)
A future single-`Mutex<HashMap<Serial, DeviceSlot>>` that folds the
four current per-device HashMaps (`ScrcpyState`, `ControlState`,
`MirrorState`, `ScriptState`) into one lock. See ADR-004 for the
deferred rationale.

### RunContext (`commands/script.rs`)
The per-Script run state held in a thread-local (`RUN_CTX`). Every
Rhai binding reads from it via `with_run_ctx(...)`. Contains: the
`AppHandle`, the current Device serial, the scripts dir, the
`run_id`, and the cancellation token.

### AppError / AppResult (`src/error.rs`)
The typed error surface introduced by PR-7. Serialises as
`{ kind, message }` with `kind` in camelCase. New code returns
`AppResult<T>`; legacy commands still using stringly-typed errors
or `serde_json::Value` envelopes migrate individually. See ADR-005
for the IPC-contract-freeze rule.

---

## IPC layer

### Command
A `#[tauri::command]` function registered in
`lib.rs::invoke_handler![...]`. Callable from TypeScript via
`invoke("<name>", { ... })`. All 44 are catalogued in
`docs/ipc-surface.md`; the `command_surface.rs` test enforces
name-set consistency.

### Envelope
A command's return-value JSON shape. Three legacy styles coexist:

- `serde_json::Value` `{ success, message }` — most legacy ADB
  commands.
- `Result<T, String>` — modern commands.
- `Result<Value, String>` — hybrid.

**Frozen** until PR-7's `AppError` migration finishes. Adding a new
envelope style is not allowed.

### TauriClient (`src/services/tauriClient.ts`)
The single seam through which every TypeScript component reaches
the Rust backend. One method per command, typed. Two adapters:
`RealTauriClient` (production, wraps `invoke`) and `FakeTauriClient`
(tests). Consumed via `useTauriClient()` inside
`<TauriClientProvider>`. See ADR-001.

---

## Aggregating hooks (frontend)

### useScrcpy
The **aggregator** hook that composes five domain hooks:
`useBinaryStatus`, `useDeviceRegistry`, `useScrcpyConfig`, `useLogs`,
`useTheme`. Its return type is the shape every consumer sees. Was
567 lines pre-refactor; now ~140 with the logic in the five
sub-hooks.

### useDeviceRegistry
The frontend-side registry of Devices. Owns the `devices`,
`offlineDevices`, `runningDevices`, `activeDevice`, `historyDevices`
lists plus pair/connect/disconnect and the auto-connect toggle.
Not to be confused with the future Rust-side **DeviceRegistry**.

### useMultiDevice
Multi-device-mode UX state: selection set, Groups, batch fan-out
methods. Layered above `useDeviceRegistry` — takes the device
lists as inputs and derives filtered/visible/selectable subsets.

### MultiDeviceContext / MultiDeviceProvider
The React Context that publishes the aggregated app state (scrcpy +
multi + deviceConfigs + scriptsDir + apiKeyValid) to every
component under `<MultiDeviceView>`. Provider is mounted once in
`App.tsx`; consumers throw if used outside it.

---

## Terms explicitly avoided

- **"Service"** — too generic, always name the concrete module.
- **"Boundary"** — reserved for DDD's bounded context (which we
  don't currently use). Say **seam** or **interface**.
- **"Adapter"** vs **"implementation"** — a module can be a small
  adapter with a large implementation (production `RealTauriClient`)
  or a large adapter with a small implementation (`FakeTauriClient`).
  Use "adapter" when the seam is the topic.
- **"Unit"** / **"Component"** — for TS components use
  **Component**; for design-of-code use **Module**.
- **"Device"** for the Rust-side scrcpy Session — always say
  **Session**. A Device may have 0 or 1 Sessions.
