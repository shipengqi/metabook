import { useEffect, useState } from "react";
import { getVersion } from '@tauri-apps/api/app';
import ApiKeySettingsModal from './components/ApiKeySettingsModal';
import Header from "./components/Header";
import ErrorBoundary from "./components/ErrorBoundary";
import OnboardingModal from "./components/OnboardingModal";
import AlertHost from "./components/AlertHost";
import { MultiDeviceView } from "./components/multi";
import { useScrcpyPathSelector } from "./hooks/useScrcpyPathSelector";
import { useDragDropInstaller } from "./hooks/useDragDropInstaller";
import { useScrcpyUpdateCheck } from "./hooks/useScrcpyUpdateCheck";
import { useTauriClient } from "./services/TauriClientContext";
import { dismissSplash } from "./services/splash";
import { MultiDeviceProvider } from "./contexts/MultiDeviceProvider";
import { useMultiDeviceContext } from "./contexts/MultiDeviceContext";

/**
 * `AppInner` is the real app body — separated from the exported `App`
 * component so that `useAlert()` (via {@link useScrcpyUpdateCheck}) and
 * `useMultiDeviceContext()` (below) can find the providers that the
 * outer `App` mounts. Everything inside this component reads from those
 * two contexts instead of taking hook returns as props.
 */
function AppInner() {
    const tauri = useTauriClient();
    const { scrcpy, multi, apiKey, apiKeySettingsOpen, openApiKeySettings, closeApiKeySettings } = useMultiDeviceContext();
    const [apiKeyIntroDismissed, setApiKeyIntroDismissed] = useState(() => {
        try { return localStorage.getItem('scrcpy_api_key_intro_done') === 'true'; } catch { return false; }
    });
    const dismissOnboarding = () => {
        setApiKeyIntroDismissed(true);
        try { localStorage.setItem('scrcpy_api_key_intro_done', 'true'); } catch { /* UI preference only. */ }
        scrcpy.setIsOnboardingOpen(false);
    };
    const manageApiKey = () => { dismissOnboarding(); openApiKeySettings(); };

    const [appVersion, setAppVersion] = useState("3.3.0");

    // Init: app version + splashscreen retry-close. Kept behind a
    // 500ms delay so the initial render commits before the splash flip
    // (avoids a visible layout flash on slow machines).
    useEffect(() => {
        const init = async () => {
            try {
                setAppVersion(await getVersion());
            } catch (e) {
                console.error("Initialization failed:", e);
            }
            await dismissSplash(tauri);
        };
        const timer = setTimeout(init, 500);
        return () => clearTimeout(timer);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);

    // Initial scrcpy probe + first device scan under whatever path
    // useScrcpy hydrated from localStorage.
    useEffect(() => {
        scrcpy.checkScrcpy(scrcpy.config.scrcpyPath);
        scrcpy.refreshDevices(scrcpy.config.scrcpyPath, true);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);

    useScrcpyUpdateCheck({
        scrcpyFound: scrcpy.scrcpyStatus.found,
        scrcpyPath: scrcpy.config.scrcpyPath,
        isDownloading: scrcpy.isDownloading,
        setConfig: scrcpy.setConfig,
        downloadScrcpy: scrcpy.downloadScrcpy,
    });

    useDragDropInstaller({
        selectedDevices: multi.selectedDevices,
        devices: scrcpy.devices,
        installApk: scrcpy.installApk,
        pushFile: scrcpy.pushFile,
    });

    const { setPath, resetPath } = useScrcpyPathSelector({
        config: scrcpy.config,
        setConfig: scrcpy.setConfig,
        checkScrcpy: scrcpy.checkScrcpy,
        appendLog: (msg) => scrcpy.setLogs((prev) => [...prev.slice(-100), msg]),
    });

    return (
        <div
            className="relative h-full font-sans selection:bg-primary selection:text-on-primary overflow-hidden flex flex-col transition-opacity duration-1000 ease-in-out"
            style={{ backgroundColor: 'var(--bg-base)', color: 'var(--text-base)', opacity: 0, animation: 'fadeIn 0.8s ease-out forwards' }}
        >
            <style>{`
                @keyframes fadeIn {
                    from { opacity: 0; transform: translateY(5px); }
                    to { opacity: 1; transform: translateY(0); }
                }
            `}</style>
            <div className="absolute inset-0 bg-[url('https://grainy-gradients.vercel.app/noise.svg')] opacity-20 pointer-events-none z-0" />
            <div className="absolute inset-0 overflow-hidden pointer-events-none z-0">
                <div className="absolute top-[-50%] left-[-50%] w-[200%] h-[200%] bg-[radial-gradient(circle_at_center,_var(--tw-gradient-stops))] from-primary/30 via-transparent to-transparent" />
            </div>

            <div className="relative z-10 flex flex-col flex-1 min-h-0">
                <Header
                    onThemeChange={scrcpy.setTheme}
                    currentTheme={scrcpy.theme}
                    colorMode={scrcpy.colorMode}
                    onColorModeChange={scrcpy.setColorMode}
                    binaryStatus={scrcpy.scrcpyStatus}
                    onDownload={scrcpy.downloadScrcpy}
                    onSetPath={setPath}
                    onResetPath={resetPath}
                    isDownloading={scrcpy.isDownloading}
                    downloadProgress={scrcpy.downloadProgress}
                    version={appVersion}
                    apiKey={apiKey}
                    onManageApiKey={manageApiKey}
                />

                <div className="flex-1 overflow-hidden min-h-0">
                    <MultiDeviceView />
                </div>
            </div>

            {apiKeySettingsOpen && <ApiKeySettingsModal apiKey={apiKey} onClose={closeApiKeySettings} />}
            <OnboardingModal
                isOpen={(scrcpy.isOnboardingOpen || (!apiKeyIntroDismissed && !apiKey.busy && apiKey.state?.configured === false)) && !apiKeySettingsOpen}
                onClose={dismissOnboarding}
                binaryStatus={scrcpy.scrcpyStatus}
                onDownload={scrcpy.downloadScrcpy}
                isDownloading={scrcpy.isDownloading}
                downloadProgress={scrcpy.downloadProgress}
                onComplete={() => { dismissOnboarding(); scrcpy.completeOnboarding(); }}
                onManageApiKey={manageApiKey}
            />
        </div>
    );
}

/**
 * `App` mounts the cross-cutting providers around {@link AppInner}:
 * error boundary, alert host, and the multi-device state provider that
 * owns `useScrcpy`, `useMultiDevice`, `useDeviceConfigs`, plus API-key
 * validation. Everything alert-consuming and context-consuming lives
 * inside.
 */
export default function App() {
    return (
        <ErrorBoundary>
            <AlertHost>
                <MultiDeviceProvider>
                    <AppInner />
                </MultiDeviceProvider>
            </AlertHost>
        </ErrorBoundary>
    );
}
