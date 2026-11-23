import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import App from '../../App';
import { FakeTauriClient } from '../../services/tauriClient.fake';
import { TauriClientProvider } from '../../services/TauriClientContext';
import { I18nProvider, type Locale } from '../../i18n';
import { en } from '../../i18n/locales/en';
import { zhCN } from '../../i18n/locales/zh-CN';
const scriptFixture = vi.hoisted(() => ({ running: false }));
vi.mock('../../hooks/useScriptEngine', () => ({ useScriptEngine: () => ({
    scripts: ['fixture.rhai'], selectedScript: 'fixture.rhai', setSelectedScript: () => {},
    currentRun: scriptFixture.running ? { status: 'running', logs: [] } : null,
    refreshScripts: async () => {}, runScript: async () => {}, stopScript: async () => {}, openScriptsDir: async () => {},
}) }));
vi.mock('@tauri-apps/api/app', () => ({ getVersion: async () => '5.7.3' }));
vi.mock('../../services/splash', () => ({ dismissSplash: async () => {} }));
vi.mock('../../hooks/useDragDropInstaller', () => ({ useDragDropInstaller: () => {} }));
vi.mock('../../hooks/useScrcpyPathSelector', () => ({ useScrcpyPathSelector: () => ({ setPath: () => {}, resetPath: () => {} }) }));
vi.mock('../../hooks/useDeviceConfigs', () => ({ useDeviceConfigs: () => ({}) }));
vi.mock('../../hooks/useMultiDevice', () => ({ useMultiDevice: () => ({ selectedDevices: new Set() }) }));
vi.mock('../../hooks/useScrcpy', () => ({ useScrcpy: () => ({
    config: { scrcpyPath: '' }, devices: [], offlineDevices: [], runningDevices: [],
    scrcpyStatus: { found: true, message: '' }, setLogs: () => {}, checkScrcpy: () => {}, refreshDevices: () => {},
    isOnboardingOpen: false, setIsOnboardingOpen: () => {}, completeOnboarding: () => {},
    theme: 'ultraviolet', colorMode: 'dark', setTheme: () => {}, setColorMode: () => {},
    setConfig: () => {},
}) }));
vi.mock('../multi', async () => {
    const { useMultiDeviceContext } = await import('../../contexts/MultiDeviceContext');
    const { default: MultiToolbar } = await import('../multi/MultiToolbar');
    const { default: ScriptPanel } = await import('../multi/ScriptPanel');
    return { MultiDeviceView: () => {
        const ctx = useMultiDeviceContext();
        const devices = new Set(['device-a', 'device-b']);
        return <>
            <button disabled={!ctx.apiKeyValid}>Protected action</button><span data-testid="fixture-dir">{ctx.scriptsDir}</span>
            <MultiToolbar selectedCount={2} selectedDevices={devices} runningDevices={[]} masterDevice="device-a"
                onBatchPushFile={async () => []} onBatchInstallApk={async () => []} onBatchAdbCommand={async () => []}
                onAddDevice={() => {}} onKillAdb={() => {}} onLog={() => {}} onEnterGroupControl={() => {}} apiKeyValid={ctx.apiKeyValid} />
            <ScriptPanel selectedDevices={devices} onlineDevices={[...devices]} scriptsDir={ctx.scriptsDir}
                onScriptsDirChange={ctx.setScriptsDir} apiKeyValid={ctx.apiKeyValid} />
        </>;
    } };
});
function app(client = new FakeTauriClient(), locale: Locale = 'en') {
    return render(<I18nProvider initialLocale={locale}><TauriClientProvider value={client}><App /></TauriClientProvider></I18nProvider>);
}
beforeEach(() => {
    localStorage.clear();
    scriptFixture.running = false;
    Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', { configurable: true, value: vi.fn() });
});
describe('API key app/provider integration', () => {
    it('shows first use even with scrcpy installed, defers to a persistent prompt, and opens one settings dialog', async () => {
        app(); await screen.findByText('Configure later');
        fireEvent.click(screen.getByText('Configure later'));
        expect(screen.queryByText('Configure later')).toBeNull();
        expect(screen.getAllByText(en.apiKey.compact.unconfigured)).toHaveLength(1);
        expect(screen.queryByText(en.apiKey.intro)).toBeNull();
        expect(localStorage.getItem('scrcpy_api_key_intro_done')).toBe('true');
        fireEvent.click(screen.getByTestId('api-key-manage'));
        expect(screen.getAllByRole('dialog')).toHaveLength(1);
        expect(screen.queryByText('Configure later')).toBeNull();
    });
    it('does not bypass the API gate in E2E and preserves the scripts directory fixture', async () => {
        localStorage.setItem('__metabook_e2e__', '1'); localStorage.setItem('__metabook_e2e_scripts_dir__', '/fixtures/scripts');
        app(); await screen.findByText('Configure later');
        expect(screen.getByText('Protected action')).toBeDisabled(); expect(screen.getByTestId('fixture-dir')).toHaveTextContent('/fixtures/scripts');
    });
    it('saves through the mounted manager, immediately enables actions, and revalidates after remount', async () => {
        const client = new FakeTauriClient(); const first = app(client);
        await screen.findByText('Configure later'); fireEvent.click(screen.getByText('Configure later')); fireEvent.click(screen.getByTestId('api-key-manage'));
        fireEvent.change(screen.getByLabelText('API Key'), { target: { value: 'disposable-app-candidate' } });
        fireEvent.click(screen.getByTestId('api-key-validate'));
        await waitFor(() => expect(screen.getByTestId('api-key-save')).toBeEnabled());
        fireEvent.click(screen.getByTestId('api-key-save'));
        await waitFor(() => expect(screen.getByText('Protected action')).toBeEnabled()); first.unmount();
        app(client); await waitFor(() => expect(screen.getByText('Protected action')).toBeEnabled());
        expect(screen.queryByText('Configure later')).toBeNull();
        expect(JSON.stringify(localStorage).includes('disposable-app-candidate')).toBe(false);
    });
});


describe('API key prompt consolidation', () => {
    it.each(['en', 'zh-CN'] as const)('shows one header prompt and configuration entry with both panels visible: %s', async locale => {
        const copy = locale === 'en' ? en : zhCN;
        localStorage.setItem('scrcpy_api_key_intro_done', 'true');
        app(new FakeTauriClient(), locale);
        await screen.findByText(copy.apiKey.compact.unconfigured);
        expect(screen.getAllByText(copy.apiKey.compact.unconfigured)).toHaveLength(1);
        expect(screen.getAllByRole('button', { name: copy.apiKey.manage })).toHaveLength(1);
        expect(screen.queryByText(copy.apiKey.intro)).toBeNull();
        for (const button of [screen.getByTestId('add-device-btn'), screen.getByRole('button', { name: '群控' }), screen.getByTestId('script-run-btn')]) {
            expect(button).toBeDisabled();
            expect(button.closest('[title]')).toHaveAttribute('title', copy.apiKey.unconfigured);
        }
        expect(screen.getByTestId('kill-adb-btn')).toBeEnabled();
        fireEvent.click(screen.getByTestId('api-key-status'));
        expect(screen.getByRole('dialog', { name: copy.apiKey.title })).toBeInTheDocument();
        expect(screen.getByLabelText(copy.apiKey.input)).toHaveAttribute('type', 'password');
    });
    it('enables the existing gated controls after saving through the header', async () => {
        localStorage.setItem('scrcpy_api_key_intro_done', 'true');
        app(); await screen.findByText(en.apiKey.compact.unconfigured);
        fireEvent.click(screen.getByTestId('api-key-manage'));
        fireEvent.change(screen.getByLabelText(en.apiKey.input), { target: { value: 'disposable-prompt-candidate' } });
        fireEvent.click(screen.getByTestId('api-key-validate'));
        await waitFor(() => expect(screen.getByTestId('api-key-save')).toBeEnabled());
        fireEvent.click(screen.getByTestId('api-key-save'));
        await waitFor(() => expect(screen.getByTestId('add-device-btn')).toBeEnabled());
        expect(screen.getByRole('button', { name: '群控' })).toBeEnabled();
        expect(screen.getByTestId('script-run-btn')).toBeEnabled();
        await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
        expect(screen.queryByText(en.apiKey.compact.unconfigured)).toBeNull();
        expect(screen.getAllByText(en.apiKey.compact.valid)).toHaveLength(1);
    });
    it('keeps stopping an already running script available without a configured key', async () => {
        localStorage.setItem('scrcpy_api_key_intro_done', 'true');
        scriptFixture.running = true;
        app(); await screen.findByText(en.apiKey.compact.unconfigured);
        expect(screen.getByTestId('script-stop-btn')).toBeEnabled();
        expect(screen.getByTestId('add-device-btn')).toBeDisabled();
        expect(screen.getAllByText(en.apiKey.compact.unconfigured)).toHaveLength(1);
    });
});
