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
 *   from `@tauri-apps/api/core#invoke` — enforcement is by convention
 *   during PR-2 migration; a lint rule may follow.
 * - `tauriClient.fake.ts`: the in-memory adapter used by tests. Returns
 *   plausible defaults for every method; each method is overridable.
 *
 * # Return-shape philosophy
 *
 * The Rust side still emits three different envelope styles (see
 * `docs/ipc-surface.md`). This client does NOT unify them — that would be
 * a breaking IPC change. Methods keep the exact return shape that
 * `invoke()` produces. When PR-7 introduces `AppError` on the Rust side,
 * this file's types can tighten without touching call sites.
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

// ── Shared return types (mirror the Rust structs; keep in sync) ──────────

/** Payload from `get_devices`. */
export type DevicesResponse =
    | { devices: string[]; offline_devices: string[]; error?: undefined }
    | { error: string; devices?: undefined; offline_devices?: undefined };

/** One entry from `get_mdns_devices`. Backend parses `adb mdns services` stdout. */
export interface MdnsService {
    name: string;
    service: string;
    address: string;
}

/**
 * Payload from `get_mdns_devices`. PR-11b: this type previously
 * aliased `DevicesResponse`, which was a mismatch — the Rust handler
 * returns `{ error, services }`. Fixed here to match runtime shape.
 * No live consumer destructures `services`, so this is a type-only
 * correction with zero runtime effect.
 */
export type MdnsResponse =
    | { error: false; services: MdnsService[] }
    | { error: true; message: string };

/** Payload from `check_scrcpy`. */
export interface BinaryStatus {
    found: boolean;
    message: string;
}

/** Payload from `get_render_drivers`. camelCase in the JSON (matches Rust `#[serde(rename_all = "camelCase")]`). */
export interface RenderDriverSupport {
    hostOs: string;
    supportsRenderDriver: boolean;
    supportedDrivers: Array<{ value: string; label?: string }>;
}

/** Envelope shared by adb_connect / adb_pair / adb_disconnect. */
export interface AdbResult {
    success: boolean;
    message: string;
}

/** Envelope from adb_shell / push_file / install_apk. */
export interface AdbCommandResult {
    success: boolean;
    message?: string;
    output?: string;
    error?: string;
}

/** Envelope from run_terminal_command. */
export interface TerminalCommandResult {
    success: boolean;
    binary?: 'adb' | 'scrcpy' | string;
    stdout?: string;
    stderr?: string;
    message?: string;
}

/** Envelope from list_scrcpy_options. */
export interface ScrcpyOptionsResult {
    success?: boolean;
    output?: string;
    error?: string;
    message?: string;
}

/** Envelope from validate_api_key. */
export interface ApiKeyValidationResult {
    valid: boolean;
    status: number;
    message: string;
}

/** Envelope from check_scrcpy_update. Field names as-emitted by Rust. */
export interface ScrcpyUpdateInfo {
    update_available: boolean;
    local_version?: string;
    latest_version?: string;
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
    adbShell(device: string, command: string, customPath?: string): Promise<AdbCommandResult>;
    pushFile(device: string, filePath: string, customPath?: string): Promise<AdbCommandResult>;
    installApk(device: string, filePath: string, customPath?: string): Promise<AdbCommandResult>;
    killAdb(customPath?: string): Promise<AdbResult>;
    runTerminalCommand(cmd: string, device?: string, customPath?: string): Promise<TerminalCommandResult>;
    validateApiKey(apiKey: string, url: string): Promise<ApiKeyValidationResult>;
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
