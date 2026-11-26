/**
 * In-memory `TauriClient` for tests. Every method returns a plausible
 * empty-happy-path value; tests override the specific methods they care
 * about.
 *
 * # Usage
 *
 *     const client = new FakeTauriClient();
 *     client.getDevices = vi.fn().mockResolvedValue({
 *         devices: ['emulator-5554'],
 *         offline_devices: [],
 *     });
 *
 *     render(
 *         <TauriClientProvider value={client}>
 *             <MyComponent />
 *         </TauriClientProvider>
 *     );
 *
 * # Design notes
 *
 * - Methods are declared as **regular class methods** (not arrow-property
 *   fields), which means tests can freely reassign them per-instance. See
 *   the `client.getDevices = ...` pattern above.
 * - Defaults exist so that a test that forgets to override a method still
 *   sees a well-typed resolved promise instead of `undefined`.
 * - This class does NOT record calls. Tests that want call-recording
 *   should either wrap methods in `vi.fn()` or use a spy library.
 */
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
import { normalizeApiKey } from './apiKeySafety';
import type { BatchOperationResult } from '../types/multiDevice';

const OK_ADB: AdbResult = { success: true, message: '' };
const OK_ADB_CMD: AdbCommandResult = { success: true, output: '' };
const OK_TERMINAL: TerminalCommandResult = {
    success: true,
    binary: 'adb',
    stdout: '',
    stderr: '',
};
const OK_BINARY: BinaryStatus = { found: true, message: 'scrcpy (fake)' };
const OK_RENDER: RenderDriverSupport = {
    hostOs: 'fake',
    supportsRenderDriver: false,
    detectedDrivers: [],
    supportedDrivers: [],
    diagnostics: 'fake',
};

export class FakeTauriClient implements TauriClient {
    // ── Version / lifecycle ─────────────────────────────────────────────
    async getAppVersion(): Promise<string> {
        return '0.0.0-fake';
    }
    async closeSplashscreen(): Promise<void> {}
    async checkRuntime(): Promise<string> {
        return 'Rhai built-in';
    }

    // ── ADB / device management ─────────────────────────────────────────
    async checkScrcpy(_customPath?: string): Promise<BinaryStatus> {
        return OK_BINARY;
    }
    async getDevices(_customPath?: string): Promise<DevicesResponse> {
        return { devices: [], offline_devices: [] };
    }
    async getMdnsDevices(_customPath?: string): Promise<MdnsResponse> {
        return { services: [] };
    }
    async adbConnect(_ip: string, _customPath?: string): Promise<AdbResult> {
        return OK_ADB;
    }
    async adbDisconnect(_ip: string, _customPath?: string): Promise<AdbResult> {
        return OK_ADB;
    }
    async adbPair(_ip: string, _code: string, _customPath?: string): Promise<AdbResult> {
        return OK_ADB;
    }
    async adbShell(_device: string, _command: string, _customPath?: string): Promise<AdbCommandResult> {
        return OK_ADB_CMD;
    }
    async pushFile(_device: string, _filePath: string, _customPath?: string): Promise<AdbResult> {
        return OK_ADB;
    }
    async installApk(_device: string, _filePath: string, _customPath?: string): Promise<AdbResult> {
        return OK_ADB;
    }
    async killAdb(_customPath?: string): Promise<AdbResult> {
        return OK_ADB;
    }
    async runTerminalCommand(
        _cmd: string,
        _device?: string,
        _customPath?: string,
    ): Promise<TerminalCommandResult> {
        return OK_TERMINAL;
    }
    // Metadata only: never retain candidates, record calls, or use localStorage.
    private apiKeyState: ApiKeyStatus = { configured: false, storage: 'none', validation: 'unconfigured', lastValidatedAt: null, revision: 0 };
    async getApiKeyStatus(): Promise<ApiKeyStatus> {
        if (this.apiKeyState.validation === 'valid' && Date.now() - Date.parse(this.apiKeyState.lastValidatedAt ?? '') >= 86_400_000) {
            this.apiKeyState = { ...this.apiKeyState, validation: 'unchecked' };
        }
        return { ...this.apiKeyState };
    }
    async getClientId(): Promise<string> {
        return 'mb-00000000000000000000000000000001';
    }
    async setApiKey(apiKey: string): Promise<SetApiKeyResult> {
        if (!normalizeApiKey(apiKey)) throw { kind: 'invalidConfig', message: 'api_key_format_invalid' };
        this.apiKeyState = { configured: true, storage: 'system', validation: 'valid', lastValidatedAt: new Date().toISOString(), revision: this.apiKeyState.revision + 1 };
        return { saved: true, validation: { valid: true, status: 204, message: 'valid' }, state: { ...this.apiKeyState } };
    }
    async deleteApiKey(): Promise<ApiKeyStatus> {
        this.apiKeyState = { configured: false, storage: 'none', validation: 'unconfigured', lastValidatedAt: null, revision: this.apiKeyState.revision + 1 };
        return { ...this.apiKeyState };
    }
    async validateApiKeyCandidate(apiKey: string): Promise<ApiKeyValidationResult> {
        if (!normalizeApiKey(apiKey)) throw { kind: 'invalidConfig', message: 'api_key_format_invalid' };
        // Metadata only: never retain or persist the candidate.
        return { valid: true, status: 204, message: 'valid' };
    }
    async validateApiKey(): Promise<ApiKeyValidationResult> {
        if (!this.apiKeyState.configured) return { valid: false, status: 0, message: 'not_configured' };
        this.apiKeyState = { ...this.apiKeyState, validation: 'valid', lastValidatedAt: new Date().toISOString() };
        return { valid: true, status: 204, message: 'valid' };
    }
    async screencapDevice(_device: string, _customPath?: string): Promise<Uint8Array> {
        return new Uint8Array();
    }
    async batchPushFile(devices: string[], _filePath: string, _customPath?: string): Promise<BatchOperationResult[]> {
        return devices.map((d) => ({ device: d, success: true }));
    }
    async batchInstallApk(devices: string[], _filePath: string, _customPath?: string): Promise<BatchOperationResult[]> {
        return devices.map((d) => ({ device: d, success: true }));
    }
    async batchAdbCommand(devices: string[], _cmd: string, _customPath?: string): Promise<BatchOperationResult[]> {
        return devices.map((d) => ({ device: d, success: true }));
    }

    // ── scrcpy setup / update ───────────────────────────────────────────
    async listScrcpyOptions(
        _device: string,
        _arg: string,
        _customPath?: string,
    ): Promise<ScrcpyOptionsResult> {
        return { success: true, output: '' };
    }
    async getRenderDrivers(_customPath?: string): Promise<RenderDriverSupport> {
        return OK_RENDER;
    }
    async getVideosDir(): Promise<string> {
        return '/fake/videos';
    }
    async saveReport(_content: string, name: string): Promise<string> {
        return `/fake/downloads/${name}`;
    }
    async getScrcpyBinDir(): Promise<string> {
        return '/fake/scrcpy-bin';
    }
    // ── Mirror / video session ──────────────────────────────────────────
    async disconnectControl(_device: string, _customPath?: string): Promise<void> {}
    async ensureControlSocket(_device: string): Promise<void> {}
    async startMirrorStream(
        _device: string,
        _config: DeviceStreamConfig,
        _onFrame: FrameChannel,
    ): Promise<[number, number]> {
        return [0, 0];
    }
    async stopMirrorStream(_device: string): Promise<void> {}
    async stopDeviceStream(_device: string): Promise<void> {}
    async broadcastInput(_devices: string[], _event: GroupInputEvent): Promise<void> {}
    async getStreamSize(_device: string): Promise<[number, number]> {
        return [0, 0];
    }
    async resetDeviceVideo(_device: string): Promise<void> {}
    async openDeviceWindow(_master: string, _targets: string[]): Promise<void> {}

    // ── Direct input (single device) ────────────────────────────────────
    async sendTouch(_device: string, _x: number, _y: number): Promise<void> {}
    async sendSwipe(
        _device: string,
        _x1: number,
        _y1: number,
        _x2: number,
        _y2: number,
        _durationMs: number,
    ): Promise<void> {}
    async sendText(_device: string, _text: string): Promise<void> {}
    async sendKey(_device: string, _keycode: string): Promise<void> {}

    // ── Rhai script engine ──────────────────────────────────────────────
    async listScripts(_scriptsDir: string): Promise<string[]> {
        return [];
    }
    async runScript(_scriptPath: string, _devices: string[], _scriptsDir: string): Promise<string> {
        return 'fake-run-id';
    }
    async stopScript(_scriptId: string): Promise<void> {}
    async openInFinder(_path: string): Promise<void> {}

    // ── Legacy ──────────────────────────────────────────────────────────
    async greet(name: string): Promise<string> {
        return `Hello, ${name}! (fake)`;
    }
}
