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

// ── Shared return types (generated from the Rust wire structs) ──────────
//
// These Ok payloads used to be hand-written interfaces mirroring
// `src-tauri/src/commands/wire.rs`. They are now derived from the Rust
// types by `npm run gen:ts` (ts-rs, `export-ts` Cargo feature) and
// re-exported under their historical names via `./generated.ts`, so no
// consumer needs to change. `GroupInputEvent` is new: it replaces the
// old `event: unknown` on `broadcastInput` with a discriminated union.
//
// Err still rejects with an `AppError`; these types describe **only the
// Ok payload**. Never inspect them for error state — catch the rejected
// `AppError` instead.
import type {
    AdbCommandResult,
    AdbResult,
    BinaryStatus,
    DevicesResponse,
    GroupInputEvent,
    MdnsResponse,
    RenderDriverSupport,
    ScrcpyOptionsResult,
    TerminalCommandResult,
} from './generated';

export type {
    AdbCommandResult,
    AdbResult,
    BinaryStatus,
    DevicesResponse,
    GroupInputEvent,
    MdnsResponse,
    MdnsService,
    RenderDriverEntry,
    RenderDriverSupport,
    ScrcpyOptionsResult,
    TerminalCommandResult,
} from './generated';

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
    /** Stable Windows client ID used to bind a livesrv API Key. */
    getClientId(): Promise<string>;
    setApiKey(apiKey: string): Promise<SetApiKeyResult>;
    deleteApiKey(): Promise<ApiKeyStatus>;
    validateApiKey(): Promise<ApiKeyValidationResult>;
    /** Validate a candidate without storing it or changing app state. */
    validateApiKeyCandidate(apiKey: string): Promise<ApiKeyValidationResult>;
    /** Raw PNG bytes from `adb exec-out screencap -p`. */
    screencapDevice(device: string, customPath?: string): Promise<Uint8Array>;
    batchPushFile(devices: string[], filePath: string, customPath?: string): Promise<BatchOperationResult[]>;
    batchInstallApk(devices: string[], filePath: string, customPath?: string): Promise<BatchOperationResult[]>;
    batchAdbCommand(devices: string[], cmd: string, customPath?: string): Promise<BatchOperationResult[]>;

    // ── scrcpy setup ────────────────────────────────────────────────────
    listScrcpyOptions(device: string, arg: string, customPath?: string): Promise<ScrcpyOptionsResult>;
    getRenderDrivers(customPath?: string): Promise<RenderDriverSupport>;
    getVideosDir(): Promise<string>;
    saveReport(content: string, name: string): Promise<string>;
    getScrcpyBinDir(): Promise<string>;

    // ── Mirror / video session ──────────────────────────────────────────
    disconnectControl(device: string, customPath?: string): Promise<void>;
    ensureControlSocket(device: string): Promise<void>;
    /** Returns `[width, height]`. Frames arrive over the passed `Channel<FramePayload>`. */
    startMirrorStream(device: string, config: DeviceStreamConfig, onFrame: FrameChannel): Promise<[number, number]>;
    stopMirrorStream(device: string): Promise<void>;
    stopDeviceStream(device: string): Promise<void>;
    /** Fan-out one input event across all follower devices. */
    broadcastInput(devices: string[], event: GroupInputEvent): Promise<void>;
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
