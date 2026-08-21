import { useState, useEffect, useCallback, useRef } from 'react';
import { listen } from '@tauri-apps/api/event';
import type { ScriptRun, ScriptLogLine } from '../types/scriptEngine';
import { useTauriClient } from '../services/TauriClientContext';
import { appErrorMessage } from '../services/appError';

interface UseScriptEngineParams {
  scriptsDir: string;
}

export function useScriptEngine({ scriptsDir }: UseScriptEngineParams) {
  const tauri = useTauriClient();
  const [scripts, setScripts] = useState<string[]>([]);
  const [selectedScript, setSelectedScript] = useState<string>('');
  const [currentRun, setCurrentRun] = useState<ScriptRun | null>(null);
  const logIdRef = useRef(0);

  // Listen for script log events
  useEffect(() => {
    const unlisten = listen<{ id: string; line: string; stream: 'stdout' | 'stderr' }>(
      'script-log',
      (event) => {
        const { id, line, stream } = event.payload;
        const logLine: ScriptLogLine = {
          id: String(logIdRef.current++),
          line,
          stream,
          timestamp: Date.now(),
        };
        setCurrentRun(prev => {
          if (!prev || prev.id !== id) return prev;
          return {
            ...prev,
            logs: [...prev.logs.slice(-500), logLine],
          };
        });
      }
    );
    return () => { unlisten.then(f => f()); };
  }, []);

  const refreshScripts = useCallback(async () => {
    try {
      const list = await tauri.listScripts(scriptsDir);
      setScripts(list);
      if (list.length > 0 && !selectedScript) {
        setSelectedScript(list[0]);
      }
    } catch { /* ignore */ }
  }, [scriptsDir, selectedScript, tauri]);

  useEffect(() => { refreshScripts(); }, [scriptsDir]);

  const runScript = useCallback(async (devices: string[]) => {
    if (!selectedScript || devices.length === 0) return;
    const scriptPath = `${scriptsDir}/${selectedScript}`;
    try {
      const runId = await tauri.runScript(scriptPath, devices, scriptsDir);
      setCurrentRun({
        id: runId,
        scriptName: selectedScript,
        devices,
        status: 'running',
        logs: [],
      });
    } catch (e: unknown) {
      setCurrentRun({
        id: 'error',
        scriptName: selectedScript,
        devices,
        status: 'error',
        logs: [{ id: '0', line: appErrorMessage(e), stream: 'stderr', timestamp: Date.now() }],
      });
    }
  }, [selectedScript, scriptsDir, tauri]);

  const stopScript = useCallback(async () => {
    if (!currentRun) return;
    await tauri.stopScript(currentRun.id).catch(() => {});
    setCurrentRun(prev => prev ? { ...prev, status: 'stopped' } : null);
  }, [currentRun, tauri]);

  const openScriptsDir = useCallback(async () => {
    if (!scriptsDir) return;
    await tauri.openInFinder(scriptsDir).catch(() => {});
  }, [scriptsDir, tauri]);

  return {
    scripts,
    selectedScript,
    setSelectedScript,
    currentRun,
    refreshScripts,
    runScript,
    stopScript,
    openScriptsDir,
  };
}
