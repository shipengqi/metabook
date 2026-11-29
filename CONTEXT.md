# CONTEXT.md — Metabook domain vocabulary

The precise meaning of the words this codebase uses. Any new module,
comment, or ADR must use these terms as defined — if a concept isn't
here yet, add it, don't quietly reinvent a synonym.

Companion to [docs/README.md](docs/README.md) (documentation map) and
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

### Client ID
The stable identity of a Metabook client, generated locally (`mb-<hex>`)
and exposed to scripts as `client_id()`. The native credential store is
authoritative (`com.kb.metabook / client-id`); the app config dir mirrors a
cache so uninstalling with "delete app data" does not rotate the ID.
Sent as `X-Client-Id` so livesrv can bind one API Key to one client;
all phones driven by that client share the Key. **Not** a Device Serial:
`device_serial()` returns the phone and is used as the Task's `device_id`.

### Session
One live `scrcpy` mirroring + control connection for a Device.
Distinguished from a **Group Control window** (which has one master
Session and N follower control sockets). A Session owns:

- A TCP video stream (`start_mirror_stream`)
- A TCP control socket (`ensure_control_socket`)
- A `scrcpy-server` child process on the host (either `mirror_server`
  for a video stream or `headless_server` for control-only)
- A `DeviceSlot` entry in `DeviceRegistry` keyed by Serial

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
A remote work item fetched by a Script with the generic `http()` binding
(`POST /api/live/task/claim`, then complete/fail/heartbeat). There is no
built-in `fetch_task()`. `automation/configs/backend.json` holds only the
backend URL; the API key is read from the system keyring by `api_key()` and
the client ID by `client_id()`. Not to be confused with
`tokio::task` — always say **Task** for the Rhai-side concept.

### Livesrv SDK
A script-side deep module that wraps the livesrv **Task** endpoints, adding
the saved key and **Client ID** headers to every request. It lives in
**Script** code, not in the script engine; retry, heartbeat and payload
policy remain with the **Script** that calls it.
_Avoid_: engine-side livesrv binding, built-in Task client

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

### AdbBridge (`domain/adb.rs`)
The port trait through which the backend reaches the `adb` CLI.
Eleven methods (`push`, `install_apk`, `shell`, `shell_output`,
`connect`, `disconnect`, `pair`, `screencap_png`, `forward_remove`,
`forward_tcp`, `kill_server` — the last two added by PR-11b).
`Send + Sync + object-safe` — a compile-time canary in `adb.rs`
enforces the last property. Two adapters: **`SystemAdb`** (production,
wraps a resolved binary path, spawns real subprocesses, hides the
Windows console via `CREATE_NO_WINDOW`) and **`MockAdb`** (see below).
`SystemAdb` also has one inherent method `spawn_shell(device, argv) ->
Child` for the scrcpy-server startup path in `commands/mirror.rs` —
deliberately off the trait because returning `Child` through a
`Box<dyn ChildLike>` would be a hypothetical seam. The free function
`fanout<A: AdbBridge + Clone>` is the concurrent-per-device dispatch
primitive — not on the trait because it's a helper, not a verb.
Registered in Tauri State as `Arc<dyn AdbBridge>` via the `AdbState`
type alias (PR-11a). Every adb operation in `src/` — including
`commands/*` — routes through this State, enforced by
`tests/command_surface.rs::no_domain_reverse_deps_on_adb_command_helpers`
(scans whole `src/`, with sentinel-based exemptions for user-CLI
passthroughs). See ADR-008 (supersedes ADR-002).

### MockAdb (`testing/mock_adb.rs`)
The test adapter for `AdbBridge`. Records every call into an
`Arc<Mutex<Vec<AdbCall>>>` and returns a configurable default
`BatchResult`. Cloning shares the same recording buffer, so calls
made from `fanout`-spawned tasks are visible to the parent. Compiled
unconditionally (not `#[cfg(test)]`) so future `tests/*.rs` files
can consume it — `#[cfg(test)]` items are invisible across the
crate seam. Production code MUST NOT import from `crate::testing`.

### BinaryResolver (`domain/binary.rs`)
Locates `adb` / `scrcpy` / `app_process` via a 5-tier fallback
(custom folder → bundled resource → exe-dir sibling → cwd sibling →
system PATH). Memoises resolutions when no custom folder is
supplied. One instance per app process, held by a `OnceLock` in
`commands/mod.rs`.

### ControlSocket (`scrcpy/control_socket.rs`)
The value stored in `DeviceSlot.control` for one active Session.
Bundles: a `broadcast::Sender<ScrcpyControlMsg>`, the video
dimensions (`width`/`height`) plus the physical device dimensions
(`actual_width`/`actual_height`), an `adb forward` host port, an
`adb_path`, a `headless` flag, and a `session_id` used to evict
stale sockets when a new Session takes over the same Device.

### DeviceRegistry (`domain/registry.rs`)
The single `Mutex<HashMap<String, DeviceSlot>>` that owns every
per-device Session artifact. Replaced the four pre-PR-14 states
(`ScrcpyState`, `ControlState`, `MirrorState`, `ScriptState` — the
last renamed to `ScriptRuns` and moved out because a script run
isn't per-device). Cheap to clone: outer `Arc` so background
reader/writer tasks in `commands/mirror.rs` can self-evict without
routing back through `tauri::State`.

### DeviceSlot (`domain/registry.rs`)
Everything the app knows about one Device, keyed by Serial in
`DeviceRegistry`. Four typed `Option` slots (replacing the pre-PR-14
`__mirror__<serial>` / `__headless__<serial>` prefix-string keys):

- `mirror_server: Option<Child>` — scrcpy-server for the video Session
- `headless_server: Option<Child>` — scrcpy-server for a control-only Session
- `control: Option<ControlSocket>` — see above
- `stream: Option<MirrorSlotEntry>` — see below

Empty slots are pruned automatically after every `take_*` /
`evict_and_shutdown`, so `HashMap::len()` == "how many devices have
live state right now."

### MirrorSlotEntry (`domain/registry.rs`)
Per-Session video-stream registration held in `DeviceSlot.stream`.
Renamed from `crate::MirrorStreamEntry` (pre-PR-14). Fields:

- `token: CancellationToken` — cancels the read/decode loop
- `notify_preempted: Option<Box<dyn FnOnce() + Send + 'static>>` —
  fired exactly once when a new Session takes over. Type-erased on
  purpose so `FramePayload` (in `commands/mirror.rs`) doesn't leak
  into the domain layer.

### CleanupScope (`domain/registry.rs`)
`bitflags` selector passed to `DeviceRegistry::evict_and_shutdown`:
`CONTROL` / `MIRROR_SERVER` / `HEADLESS_SERVER` / `STREAM` / `ALL`.
Each cleanup call site composes the scope for its shutdown
semantics — `disconnect_control` uses `CONTROL | HEADLESS_SERVER`,
`stop_mirror_stream` uses `CONTROL | MIRROR_SERVER`,
`cleanup_device_stream` uses all three server + control flags.

### ScriptRuns (`domain/scripts/state.rs`)
Live Rhai runs, keyed by `run_id`. Value is the shared cancel token
cloned into every per-device task fanned out from the same
`run_script` call. Renamed from `crate::ScriptState` in PR-14e.
Deliberately outside `DeviceRegistry`: a run spans N devices with
one shared cancel, not one-per-device (plan §B4).

### RunContext (`domain/scripts/engine.rs`)
The per-Script per-Device state held in a thread-local (`RUN_CTX`).
Every Rhai binding reads from it via `with_run_ctx(...)`. Contains:
the `AppHandle`, the current Device serial, the scripts dir, the
`run_id`, and the run's cancellation token (a clone of the one
stored in `ScriptRuns`).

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
A command's return-value JSON shape. Since PR-18 there is exactly one:
`AppResult<T>` — Ok is `T` (a `commands/wire.rs` struct or a Style-N
primitive: `String`, `()`, `(u32,u32)`, `Vec<u8>`, `Vec<BatchResult>`),
Err is `{ kind, message }` via `AppError`. See ADR-005 for the
IPC-contract-freeze rule. Adding a new envelope style is not allowed;
`tests/command_surface.rs` enforces this.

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
