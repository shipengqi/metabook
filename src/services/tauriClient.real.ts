/**
 * Production adapter — the ONLY module that should call `invoke()` from
 * `@tauri-apps/api/core`.
 *
 * Every method here is a **1:1 translation** of an
 * `invoke("<command>", { ...args })` call. No defaulting, no logging, no
 * error re-shaping — this file is the thinnest layer that could exist.
 * Behaviour-changing logic goes in the caller (e.g. `useScrcpy`'s
 * `customPath || config.scrcpyPath` default) or in a future hook layer.
 *
 * Why the deliberately thin design: every extra concern in this file would
 * have to be re-derived in `FakeTauriClient` for tests to stay behaviour-
 * equivalent. Keep it boring.
 */
import { invoke } from '@tauri-apps/api/core';
import type {
    AdbCommandResult,
    AdbResult,
    ApiKeyValidationResult,
    ApiKeyStatus,
    SetApiKeyResult,
    BinaryStatus,
    DeviceStreamConfig,
    DevicesResponse,
    FrameChannel,
    GroupInputEvent,
    MdnsResponse,
    RenderDriverSupport,
    ScrcpyOptionsResult,
    TauriClient,
    TerminalCommandResult,
} from './tauriClient';
import type { BatchOperationResult } from '../types/multiDevice';

/**
 * Default `TauriClient` used in production. Stateless — safe to share as a
 * module-level singleton (see `defaultTauriClient` at the bottom).
 *
 * ⚠️ Do NOT construct this in tests. Use `FakeTauriClient` and inject it
 * via `TauriClientProvider`.
 */
export class RealTauriClient implements TauriClient {
    // ── Version / lifecycle ─────────────────────────────────────────────
    getAppVersion(): Promise<string> {
        return invoke<string>('get_app_version');
    }
    closeSplashscreen(): Promise<void> {
        return invoke<void>('close_splashscreen');
    }
    checkRuntime(): Promise<string> {
        return invoke<string>('check_runtime');
    }

    // ── ADB / device management ─────────────────────────────────────────
    checkScrcpy(customPath?: string): Promise<BinaryStatus> {
        return invoke<BinaryStatus>('check_scrcpy', { customPath });
    }
    getDevices(customPath?: string): Promise<DevicesResponse> {
        return invoke<DevicesResponse>('get_devices', { customPath });
    }
    getMdnsDevices(customPath?: string): Promise<MdnsResponse> {
        return invoke<MdnsResponse>('get_mdns_devices', { customPath });
    }
    adbConnect(ip: string, customPath?: string): Promise<AdbResult> {
        return invoke<AdbResult>('adb_connect', { ip, customPath });
    }
    adbDisconnect(ip: string, customPath?: string): Promise<AdbResult> {
        return invoke<AdbResult>('adb_disconnect', { ip, customPath });
    }
    adbPair(ip: string, code: string, customPath?: string): Promise<AdbResult> {
        return invoke<AdbResult>('adb_pair', { ip, code, customPath });
    }
    adbShell(device: string, command: string, customPath?: string): Promise<AdbCommandResult> {
        return invoke<AdbCommandResult>('adb_shell', { device, command, customPath });
    }
    pushFile(device: string, filePath: string, customPath?: string): Promise<AdbResult> {
        return invoke<AdbResult>('push_file', { device, filePath, customPath });
    }
    installApk(device: string, filePath: string, customPath?: string): Promise<AdbResult> {
        return invoke<AdbResult>('install_apk', { device, filePath, customPath });
    }
    killAdb(customPath?: string): Promise<AdbResult> {
        return invoke<AdbResult>('kill_adb', { customPath });
    }
    runTerminalCommand(cmd: string, device?: string, customPath?: string): Promise<TerminalCommandResult> {
        return invoke<TerminalCommandResult>('run_terminal_command', { device, cmd, customPath });
    }
    getApiKeyStatus(): Promise<ApiKeyStatus> {
        return invoke<ApiKeyStatus>('get_api_key_status');
    }
    getClientId(): Promise<string> {
        return invoke<string>('get_client_id');
    }
    setApiKey(apiKey: string): Promise<SetApiKeyResult> {
        return invoke<SetApiKeyResult>('set_api_key', { apiKey });
    }
    deleteApiKey(): Promise<ApiKeyStatus> {
        return invoke<ApiKeyStatus>('delete_api_key');
    }
    validateApiKey(): Promise<ApiKeyValidationResult> {
        return invoke<ApiKeyValidationResult>('validate_api_key');
    }
    validateApiKeyCandidate(apiKey: string): Promise<ApiKeyValidationResult> {
        return invoke<ApiKeyValidationResult>('validate_api_key_candidate', { apiKey });
    }
    screencapDevice(device: string, customPath?: string): Promise<Uint8Array> {
        return invoke<Uint8Array>('screencap_device', { device, customPath });
    }
    batchPushFile(devices: string[], filePath: string, customPath?: string): Promise<BatchOperationResult[]> {
        return invoke<BatchOperationResult[]>('batch_push_file', { devices, filePath, customPath });
    }
    batchInstallApk(devices: string[], filePath: string, customPath?: string): Promise<BatchOperationResult[]> {
        return invoke<BatchOperationResult[]>('batch_install_apk', { devices, filePath, customPath });
    }
    batchAdbCommand(devices: string[], cmd: string, customPath?: string): Promise<BatchOperationResult[]> {
        return invoke<BatchOperationResult[]>('batch_adb_command', { devices, cmd, customPath });
    }

    // ── scrcpy setup / update ───────────────────────────────────────────
    listScrcpyOptions(device: string, arg: string, customPath?: string): Promise<ScrcpyOptionsResult> {
        return invoke<ScrcpyOptionsResult>('list_scrcpy_options', { device, arg, customPath });
    }
    getRenderDrivers(customPath?: string): Promise<RenderDriverSupport> {
        return invoke<RenderDriverSupport>('get_render_drivers', { customPath });
    }
    getVideosDir(): Promise<string> {
        return invoke<string>('get_videos_dir');
    }
    saveReport(content: string, name: string): Promise<string> {
        return invoke<string>('save_report', { content, name });
    }
    getScrcpyBinDir(): Promise<string> {
        return invoke<string>('get_scrcpy_bin_dir');
    }
    // ── Mirror / video session ──────────────────────────────────────────
    disconnectControl(device: string, customPath?: string): Promise<void> {
        return invoke<void>('disconnect_control', { device, customPath });
    }
    ensureControlSocket(device: string): Promise<void> {
        return invoke<void>('ensure_control_socket', { device });
    }
    startMirrorStream(device: string, config: DeviceStreamConfig, onFrame: FrameChannel): Promise<[number, number]> {
        return invoke<[number, number]>('start_mirror_stream', { device, config, onFrame });
    }
    stopMirrorStream(device: string): Promise<void> {
        return invoke<void>('stop_mirror_stream', { device });
    }
    stopDeviceStream(device: string): Promise<void> {
        return invoke<void>('stop_device_stream', { device });
    }
    broadcastInput(devices: string[], event: GroupInputEvent): Promise<void> {
        return invoke<void>('broadcast_input', { devices, event });
    }
    getStreamSize(device: string): Promise<[number, number]> {
        return invoke<[number, number]>('get_stream_size', { device });
    }
    resetDeviceVideo(device: string): Promise<void> {
        return invoke<void>('reset_device_video', { device });
    }
    openDeviceWindow(master: string, targets: string[]): Promise<void> {
        return invoke<void>('open_device_window', { master, targets });
    }

    // ── Direct input (single device) ────────────────────────────────────
    sendTouch(device: string, x: number, y: number): Promise<void> {
        return invoke<void>('send_touch', { device, x, y });
    }
    sendSwipe(device: string, x1: number, y1: number, x2: number, y2: number, durationMs: number): Promise<void> {
        return invoke<void>('send_swipe', { device, x1, y1, x2, y2, durationMs });
    }
    sendText(device: string, text: string): Promise<void> {
        return invoke<void>('send_text', { device, text });
    }
    sendKey(device: string, keycode: string): Promise<void> {
        return invoke<void>('send_key', { device, keycode });
    }

    // ── Rhai script engine ──────────────────────────────────────────────
    listScripts(scriptsDir: string): Promise<string[]> {
        return invoke<string[]>('list_scripts', { scriptsDir });
    }
    runScript(scriptPath: string, devices: string[], scriptsDir: string): Promise<string> {
        return invoke<string>('run_script', { scriptPath, devices, scriptsDir });
    }
    stopScript(scriptId: string): Promise<void> {
        return invoke<void>('stop_script', { scriptId });
    }
    openInFinder(path: string): Promise<void> {
        return invoke<void>('open_in_finder', { path });
    }

    // ── Legacy ──────────────────────────────────────────────────────────
    greet(name: string): Promise<string> {
        return invoke<string>('greet', { name });
    }
}

/**
 * Module-level singleton — cheap to share since `RealTauriClient` is
 * stateless. Import this from application entry points; do NOT import it
 * in tests.
 */
export const defaultTauriClient: TauriClient = new RealTauriClient();
