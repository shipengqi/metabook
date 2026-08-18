import { useEffect, useState } from "react";
import { getVersion } from '@tauri-apps/api/app';
import Header from "./components/Header";
import ErrorBoundary from "./components/ErrorBoundary";
import OnboardingModal from "./components/OnboardingModal";
import AlertHost from "./components/AlertHost";
import { MultiDeviceView } from "./components/multi";
import { useScrcpy } from "./hooks/useScrcpy";
import { useMultiDevice } from "./hooks/useMultiDevice";
import { useDeviceConfigs } from "./hooks/useDeviceConfigs";
import { useApiKeyValidation } from "./hooks/useApiKeyValidation";
import { useScrcpyPathSelector } from "./hooks/useScrcpyPathSelector";
import { useDragDropInstaller } from "./hooks/useDragDropInstaller";
import { useScrcpyUpdateCheck } from "./hooks/useScrcpyUpdateCheck";
import { useTauriClient } from "./services/TauriClientContext";
import { dismissSplash } from "./services/splash";

/**
 * `AppInner` is the real app body — it's separated from the exported
 * `App` component so that `useAlert()` (via {@link useScrcpyUpdateCheck})
 * can find the `<AlertHost>` context that the outer `App` mounts.
 * Everything inside this component may call `useAlert()`.
 */
function AppInner() {
    const tauri = useTauriClient();
    const scrcpy = useScrcpy();
    // API-key validator logs use a wider (200-line) window than the
    // default `useLogs` buffer — historical behaviour preserved from
    // the pre-refactor App.tsx.
    const { apiKeyValid } = useApiKeyValidation((msg: string) =>
        scrcpy.setLogs((prev) => [...prev.slice(-200), msg])
    );

    const multi = useMultiDevice({
        devices: scrcpy.devices,
        offlineDevices: scrcpy.offlineDevices,
        runningDevices: scrcpy.runningDevices,
        scrcpyPath: scrcpy.config.scrcpyPath,
    });

    const deviceConfigs = useDeviceConfigs();

    const [appVersion, setAppVersion] = useState("3.3.0");
    const [scriptsDir, setScriptsDir] = useState<string>(() => localStorage.getItem('scriptsDir') ?? '');

    const handleScriptsDirChange = (dir: string) => {
        setScriptsDir(dir);
        localStorage.setItem('scriptsDir', dir);
    };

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
                />

                <div className="flex-1 overflow-hidden min-h-0">
                    <MultiDeviceView
                        multi={multi}
                        scrcpy={scrcpy}
                        deviceConfigs={deviceConfigs}
                        scriptsDir={scriptsDir}
                        onScriptsDirChange={handleScriptsDirChange}
                        apiKeyValid={apiKeyValid}
                    />
                </div>
            </div>

            <OnboardingModal
                isOpen={scrcpy.isOnboardingOpen}
                onClose={() => scrcpy.setIsOnboardingOpen(false)}
                binaryStatus={scrcpy.scrcpyStatus}
                onDownload={scrcpy.downloadScrcpy}
                isDownloading={scrcpy.isDownloading}
                downloadProgress={scrcpy.downloadProgress}
                onComplete={scrcpy.completeOnboarding}
            />
        </div>
    );
}

/**
 * `App` mounts the cross-cutting providers (error boundary and alert
 * host) around {@link AppInner}. Everything alert-consuming lives inside.
 */
export default function App() {
    return (
        <ErrorBoundary>
            <AlertHost>
                <AppInner />
            </AlertHost>
        </ErrorBoundary>
    );
}
