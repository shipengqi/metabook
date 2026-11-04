/**
 * `TauriClient` — the single **IPC seam** between the React frontend and the
 * Rust backend.
 *
 * # Why this module exists
 *
 * Before this file, ~30 call sites across 8 files invoked Tauri commands by
 * bare string:
 *
 *     const res = await invoke('get_devices', { customPath: ... });
 *
 * That made three things hard:
 *
 * 1. **Testing.** Every component / hook that touched a device had to mock
 *    `@tauri-apps/api/core` for tests to load. Ergonomically painful, and
 *    the mock lived in whichever test happened to need it first.
 * 2. **Renaming a command.** The name is a plain string in TS; grep is the
 *    only refactor tool.
 * 3. **Argument drift.** The `customPath: customPath || config.scrcpyPath`
 *    default was written by hand at 15+ call sites, easy to forget.
 *
 * A single typed interface pins the command surface and gives us a natural
 * seam for a Fake adapter — see {@link ./tauriClient.fake.ts}.
 *
 * # What lives here vs the two adapter files
 *
 * - This file: the **interface** and the **shared types** it uses.
 * - `tauriClient.real.ts`: the production adapter that actually calls
 *   `invoke()`. This is the ONLY module in the codebase that should import
 *   from `@tauri-apps/api/core#invoke`.
 * - `tauriClient.fake.ts`: the in-memory adapter used by tests. Returns
 *   plausible defaults for every method; each method is overridable.
 *
 * # Return-shape philosophy — post PR-18
 *
 * Every method here mirrors `AppResult<T>` on the Rust side:
 *
 * - **Resolve** → structural `Ok` payload (a `wire.rs` struct or a
 *   primitive). Fields here are named exactly as they serialise from
 *   Rust; see `src-tauri/src/commands/wire.rs`.
 * - **Reject** → an {@link AppError} object shaped `{ kind, message }`.
 *   Use `isAppError(e)` / `appErrorMessage(e)` from `./appError` at
 *   catch sites; never inspect `res.error` / `res.success` for
 *   IPC-layer failures.
 *
 * A handful of `Ok` payloads still carry a `success: boolean` field —
 * those encode **business** success (e.g. "adb ran but the device
 * refused" for `adb_connect`) rather than IPC-layer success. When you
 * see `success: false` in a resolved value, the command completed but
 * the operation it attempted didn't.
 *
 * # Contract with `docs/ipc-surface.md`
 *
 * Every method here should correspond to a `### <command_name>` section in
 * `docs/ipc-surface.md`. Removing or renaming a method WITHOUT updating
 * the doc is a bug — the Rust-side `command_surface.rs` test enforces the
 * doc-vs-handler alignment; add a matching TS test if the frontend drift
 * becomes a problem.
 */
import type { BatchOperationResult } from '../types/multiDevice';

// ── Shared return types (mirror the Rust `commands/wire.rs` structs) ────
//
// PR-18: these were previously either union-with-error-branch (Style A)
// or optional-field envelopes that let the Ok / Err shape be
// distinguished at the same value site. The Rust migration flipped Err
// onto the `Promise` reject path (as an `AppError`), so these types now
// describe **only the Ok payload**. Never inspect these values for
// error state — catch the rejected `AppError` instead.

/** Ok payload from `get_devices`. Errors reject with an {@link AppError}. */
export interface DevicesResponse {
    devices: string[];
    offline_devices: string[];
}

/** One entry from `get_mdns_devices`. Backend parses `adb mdns services` stdout. */
export interface MdnsService {
    name: string;
    service: string;
    address: string;
}

/** Ok payload from `get_mdns_devices`. */
export interface MdnsResponse {
    services: MdnsService[];
}

/**
 * Ok payload from `check_scrcpy`. `found: false` means scrcpy is not
 * installed (or exited non-zero on `--version`) — NOT an IPC error;
 * the command intentionally never rejects.
 */
export interface BinaryStatus {
    found: boolean;
    message: string;
}

/** One driver-select entry inside `RenderDriverSupport`. Matches Rust `DriverEntry`. */
export interface RenderDriverEntry {
    id: string;
    label: string;
}

/**
 * Ok payload from `get_render_drivers`. camelCase in the JSON
 * (Rust struct uses `#[serde(rename_all = "camelCase")]`).
 */
export interface RenderDriverSupport {
    hostOs: string;
    supportsRenderDriver: boolean;
    detectedDrivers: string[];
    supportedDrivers: RenderDriverEntry[];
    diagnostics: string;
}

/**
 * Ok payload shared by `adb_connect` / `adb_pair` / `adb_disconnect`
 * / `kill_adb` / `push_file` / `install_apk`.
 *
 * `success: false` here is **business** failure (e.g. "cannot connect
 * to 192.168.1.10" from adb) — the command completed and adb ran.
 * IPC-layer failures (spawn, timeout) reject with an {@link AppError}
 * instead. See `useDeviceRegistry.ts` for the retry logic that
 * discriminates the two.
 */
export interface AdbResult {
    success: boolean;
    message: string;
}

/** Ok payload from `adb_shell`. */
export interface AdbCommandResult {
    success: boolean;
    output: string;
}

/** Ok payload from `run_terminal_command`. */
export interface TerminalCommandResult {
    success: boolean;
    binary: 'adb' | 'scrcpy' | string;
    stdout: string;
    stderr: string;
}

/**
 * Ok payload from `list_scrcpy_options`. `output` is stdout + stderr
 * concatenated (scrcpy prints its `--list-*` payloads to stderr).
 * `success: false` means non-zero exit; the caller may still parse
 * `output` for partial results.
 */
export interface ScrcpyOptionsResult {
    success: boolean;
    output: string;
}

/** Ok payload from `validate_api_key`. */
export type ApiKeyValidationState = 'unconfigured' | 'unchecked' | 'valid' | 'invalid' | 'network_error' | 'service_error' | 'config_error';
export interface ApiKeyStatus {
    configured: boolean;
    storage: 'none' | 'system';
    validation: ApiKeyValidationState;
    lastValidatedAt: string | null;
    revision: number;
}
export interface SetApiKeyResult {
    saved: boolean;
    validation: ApiKeyValidationResult;
    state: ApiKeyStatus;
}

export interface ApiKeyValidationResult {
    valid: boolean;
    status: number;
    message: string;
}

/**
 * Ok payload from `check_scrcpy_update`. Field names are snake_case on
 * the wire (unchanged from pre-PR-18 for frontend-consumer stability).
 *
 * `message` is populated only on informational branches (e.g.
 * "Scrcpy not installed or not working" or a version-check network
 * failure that we render as a banner rather than an alert).
 */
export interface ScrcpyUpdateInfo {
    update_available: boolean;
    local_version: string | null;
    latest_version: string | null;
    message?: string;
}

/**
 * Config passed to `start_mirror_stream`. camelCase across the wire.
 *
 * Every field is `| null | undefined` — this mirrors the frontend's
 * `StreamConfig` (see components/group/DeviceStream.tsx) where fields
 * are populated by `?? null` off localStorage / config lookups. Rust's
 * `#[serde(default)]` accepts both.
 *
 * Kept intentionally structural (not `[k: string]: unknown`) so that
 * `StreamConfig` — the DeviceStream-side alias — remains assignable.
 * Add new optional fields explicitly when the Rust struct grows.
 */
export interface DeviceStreamConfig {
    customPath?: string | null;
    maxSize?: number | null;
    maxFps?: number | null;
    bitrate?: number | null;
    rotation?: number | null;
    stayAwake?: boolean | null;
    keepActive?: boolean | null;
    turnOffScreen?: boolean | null;
    hidKeyboard?: boolean | null;
    hidMouse?: boolean | null;
}

/**
 * Opaque handle for the binary IPC channel that streams frames. We take
 * `unknown` here so this module doesn't depend on `@tauri-apps/api/core`;
 * only the Real adapter and DeviceStream (until PR-2 migrates it) know
 * about the actual `Channel<FramePayload>` type.
 */
export type FrameChannel = unknown;

// ── The interface itself ────────────────────────────────────────────────
//
// Ordered to mirror docs/ipc-surface.md section-for-section for easy audit.

export interface TauriClient {
    // ── Version / lifecycle ─────────────────────────────────────────────
    /** Get the app version string, e.g. "5.6.2". */
    getAppVersion(): Promise<string>;
    /** Idempotently close the splashscreen and reveal the main window. */
    closeSplashscreen(): Promise<void>;
    /** Currently returns `"Rhai built-in"`. Reserved for future runtime selection. */
    checkRuntime(): Promise<string>;

    // ── ADB / device management ─────────────────────────────────────────
    checkScrcpy(customPath?: string): Promise<BinaryStatus>;
    getDevices(customPath?: string): Promise<DevicesResponse>;
    getMdnsDevices(customPath?: string): Promise<MdnsResponse>;
    adbConnect(ip: string, customPath?: string): Promise<AdbResult>;
    adbDisconnect(ip: string, customPath?: string): Promise<AdbResult>;
    adbPair(ip: string, code: string, customPath?: string): Promise<AdbResult>;
    // `adbShell` returns `AdbCommandResult { success, output }`.
    adbShell(device: string, command: string, customPath?: string): Promise<AdbCommandResult>;
    // `pushFile` / `installApk` return `AdbResult { success, message }`
    // (business success/failure, with a human-readable message).
    pushFile(device: string, filePath: string, customPath?: string): Promise<AdbResult>;
    installApk(device: string, filePath: string, customPath?: string): Promise<AdbResult>;
    killAdb(customPath?: string): Promise<AdbResult>;
    runTerminalCommand(cmd: string, device?: string, customPath?: string): Promise<TerminalCommandResult>;
    getApiKeyStatus(): Promise<ApiKeyStatus>;
    setApiKey(apiKey: string): Promise<SetApiKeyResult>;
    deleteApiKey(): Promise<ApiKeyStatus>;
    validateApiKey(): Promise<ApiKeyValidationResult>;
    /** Raw PNG bytes from `adb exec-out screencap -p`. */
    screencapDevice(device: string, customPath?: string): Promise<Uint8Array>;
    batchPushFile(devices: string[], filePath: string, customPath?: string): Promise<BatchOperationResult[]>;
    batchInstallApk(devices: string[], filePath: string, customPath?: string): Promise<BatchOperationResult[]>;
    batchAdbCommand(devices: string[], cmd: string, customPath?: string): Promise<BatchOperationResult[]>;

    // ── scrcpy setup / update ───────────────────────────────────────────
    listScrcpyOptions(device: string, arg: string, customPath?: string): Promise<ScrcpyOptionsResult>;
    getRenderDrivers(customPath?: string): Promise<RenderDriverSupport>;
    /** Kicks off a download; progress arrives via the `scrcpy-status` event. */
    downloadScrcpy(): Promise<void>;
    getVideosDir(): Promise<string>;
    saveReport(content: string, name: string): Promise<string>;
    getScrcpyBinDir(): Promise<string>;
    checkScrcpyUpdate(customPath?: string): Promise<ScrcpyUpdateInfo>;

    // ── Mirror / video session ──────────────────────────────────────────
    disconnectControl(device: string, customPath?: string): Promise<void>;
    ensureControlSocket(device: string): Promise<void>;
    /** Returns `[width, height]`. Frames arrive over the passed `Channel<FramePayload>`. */
    startMirrorStream(device: string, config: DeviceStreamConfig, onFrame: FrameChannel): Promise<[number, number]>;
    stopMirrorStream(device: string): Promise<void>;
    stopDeviceStream(device: string): Promise<void>;
    /** Fan-out one input event across all follower devices. `event` shape is scrcpy-side (`{ type: "TouchDown", x, y }` etc.). */
    broadcastInput(devices: string[], event: unknown): Promise<void>;
    /** Returns `[w, h]`; `[0, 0]` when no active stream for that device. */
    getStreamSize(device: string): Promise<[number, number]>;
    /** Signals a keyframe request so a re-attached listener sees a fresh frame. */
    resetDeviceVideo(device: string): Promise<void>;
    openDeviceWindow(master: string, targets: string[]): Promise<void>;

    // ── Direct input (single device) ────────────────────────────────────
    sendTouch(device: string, x: number, y: number): Promise<void>;
    sendSwipe(device: string, x1: number, y1: number, x2: number, y2: number, durationMs: number): Promise<void>;
    sendText(device: string, text: string): Promise<void>;
    sendKey(device: string, keycode: string): Promise<void>;

    // ── Rhai script engine ──────────────────────────────────────────────
    listScripts(scriptsDir: string): Promise<string[]>;
    runScript(scriptPath: string, devices: string[], scriptsDir: string): Promise<string>;
    stopScript(scriptId: string): Promise<void>;
    openInFinder(path: string): Promise<void>;

    // ── Legacy ──────────────────────────────────────────────────────────
    /** Legacy Tauri scaffolding — retained for IPC-surface stability. Not called by the app. */
    greet(name: string): Promise<string>;
}
