import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open } from "@tauri-apps/plugin-dialog";
import Header from "./components/Header";
import ErrorBoundary from "./components/ErrorBoundary";
import OnboardingModal from "./components/OnboardingModal";
import ThemedModal from "./components/ThemedModal";
import { MultiDeviceView } from "./components/multi";
import { useScrcpy } from "./hooks/useScrcpy";
import { useMultiDevice } from "./hooks/useMultiDevice";
import { useDeviceConfigs } from "./hooks/useDeviceConfigs";
import { getVersion } from '@tauri-apps/api/app';
import { useI18n } from "./i18n";
import { useApiKeyValidation } from "./hooks/useApiKeyValidation";

function App() {
  const { t } = useI18n();
  const scrcpy = useScrcpy();
  const { apiKeyValid } = useApiKeyValidation((msg) =>
    scrcpy.setLogs((prev: string[]) => [...prev.slice(-200), msg])
  );
  const { config, setConfig, setLogs, downloadScrcpy, checkScrcpy, scrcpyStatus,
          isDownloading, downloadProgress, theme, setTheme, colorMode, setColorMode,
          devices, runningDevices, pushFile, installApk,
          isOnboardingOpen, setIsOnboardingOpen, completeOnboarding,
          refreshDevices } = scrcpy;

  const multi = useMultiDevice({
    devices,
    offlineDevices: scrcpy.offlineDevices,
    runningDevices,
    scrcpyPath: config.scrcpyPath,
  });

  const deviceConfigs = useDeviceConfigs();

  const [alertState, setAlertState] = useState<{
    isOpen: boolean;
    title: string;
    message: string;
    kind: 'warning' | 'error' | 'info' | 'success';
    actionLabel?: string;
    onAction?: () => void;
    showCancel?: boolean;
    cancelLabel?: string;
    onCancel?: () => void;
  }>({
    isOpen: false, title: '', message: '', kind: 'info'
  });

  const [appVersion, setAppVersion] = useState("3.3.0");
  const [lastCheckedPath, setLastCheckedPath] = useState<string | undefined>(undefined);
  const [hasCheckedUpdate, setHasCheckedUpdate] = useState(false);
  const [scriptsDir, setScriptsDir] = useState<string>(() => localStorage.getItem('scriptsDir') ?? '');

  const handleScriptsDirChange = (dir: string) => {
    setScriptsDir(dir);
    localStorage.setItem('scriptsDir', dir);
  };

  const showAlert = (
    title: string, message: string,
    kind: 'warning' | 'error' | 'info' | 'success' = 'info',
    actionLabel = 'OK', onAction?: () => void,
    showCancel = false, cancelLabel = 'Cancel', onCancel?: () => void
  ) => {
    setAlertState({ isOpen: true, title, message, kind, actionLabel, onAction, showCancel, cancelLabel, onCancel });
  };

  useEffect(() => {
    const init = async () => {
      try {
        const v = await getVersion();
        setAppVersion(v);
      } catch (e) { console.error("Initialization failed:", e); }

      // Retry closing the splashscreen until it succeeds — on Windows the
      // webview can invoke before Tauri has fully registered the command.
      const { invoke } = await import('@tauri-apps/api/core');
      for (let i = 0; i < 10; i++) {
        try {
          await invoke('close_splashscreen');
          break;
        } catch {
          await new Promise(r => setTimeout(r, 500));
        }
      }
    };
    const timer = setTimeout(init, 500);
    return () => clearTimeout(timer);
  }, []);

  useEffect(() => {
    checkScrcpy(config.scrcpyPath);
    refreshDevices(config.scrcpyPath, true);
  }, []);

  useEffect(() => {
    if (scrcpyStatus.found && (!hasCheckedUpdate || config.scrcpyPath !== lastCheckedPath) && !isDownloading) {
      setHasCheckedUpdate(true);
      setLastCheckedPath(config.scrcpyPath);
      const runCheck = async () => {
        try {
          const { invoke } = await import('@tauri-apps/api/core');
          const updateRes: any = await invoke('check_scrcpy_update', { customPath: config.scrcpyPath });
          if (updateRes?.update_available) {
            showAlert(
              t('alerts.updateAvailableTitle'),
              t('alerts.updateAvailableMessage', { local: updateRes.local_version || 'unknown', latest: updateRes.latest_version || 'unknown' }),
              'info', t('alerts.updateBtn'),
              async () => {
                if (config.scrcpyPath) setConfig(prev => ({ ...prev, scrcpyPath: undefined }));
                await downloadScrcpy();
              },
              true, t('alerts.cancelBtn')
            );
          }
        } catch (e) { console.error("Failed to check for scrcpy updates:", e); }
      };
      runCheck();
    } else if (!scrcpyStatus.found) {
      setHasCheckedUpdate(false);
    }
  }, [scrcpyStatus.found, config.scrcpyPath, isDownloading, hasCheckedUpdate, lastCheckedPath, t]);

  // Drag-and-drop on multi mode: push to first selected device
  useEffect(() => {
    const unlisten = getCurrentWindow().listen<{ paths: string[] }>("tauri://drag-drop", (event) => {
      const selected = [...multi.selectedDevices];
      const target = selected[0] || devices[0];
      if (!target) return;
      const paths = event.payload.paths;
      if (paths?.length > 0) {
        paths.forEach(path => {
          const isApk = path.toLowerCase().endsWith('.apk');
          if (isApk) installApk(target, path);
          else pushFile(target, path);
        });
      }
    });
    return () => { unlisten.then(f => f()); };
  }, [multi.selectedDevices, devices]);

  const handleSetPath = async () => {
    try {
      let startPath = config.scrcpyPath;
      if (!startPath) {
        const { invoke } = await import('@tauri-apps/api/core');
        startPath = await invoke<string>('get_scrcpy_bin_dir').catch(() => '');
      }
      const selected = await open({ directory: true, multiple: false, defaultPath: startPath || undefined });
      if (selected && typeof selected === 'string') {
        setConfig(prev => ({ ...prev, scrcpyPath: selected }));
        setLogs(prev => [...prev.slice(-100), t('logs.customScrcpyPathSet', { path: selected })]);
        setTimeout(() => checkScrcpy(selected), 100);
      }
    } catch (e) { console.error(e); }
  };

  const handleResetPath = async () => {
    setConfig(prev => ({ ...prev, scrcpyPath: undefined }));
    setLogs(prev => [...prev.slice(-100), t('logs.customScrcpyPathCleared')]);
    setTimeout(() => checkScrcpy(undefined), 100);
  };

  return (
    <ErrorBoundary>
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
            onThemeChange={setTheme}
            currentTheme={theme}
            colorMode={colorMode}
            onColorModeChange={setColorMode}
            binaryStatus={scrcpyStatus}
            onDownload={downloadScrcpy}
            onSetPath={handleSetPath}
            onResetPath={handleResetPath}
            isDownloading={isDownloading}
            downloadProgress={downloadProgress}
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
      </div>

      <OnboardingModal
        isOpen={isOnboardingOpen}
        onClose={() => setIsOnboardingOpen(false)}
        binaryStatus={scrcpyStatus}
        onDownload={downloadScrcpy}
        isDownloading={isDownloading}
        downloadProgress={downloadProgress}
        onComplete={completeOnboarding}
      />

      <ThemedModal
        isOpen={alertState.isOpen}
        onClose={() => setAlertState(prev => ({ ...prev, isOpen: false }))}
        title={alertState.title}
        message={alertState.message}
        kind={alertState.kind}
        actionLabel={alertState.actionLabel}
        onAction={alertState.onAction}
        showCancel={alertState.showCancel}
        cancelLabel={alertState.cancelLabel}
        onCancel={alertState.onCancel}
      />
    </ErrorBoundary>
  );
}

export default App;
