import { useState, useEffect, useCallback, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { ScriptRun, ScriptLogLine } from '../types/scriptEngine';

interface UseScriptEngineParams {
  scriptsDir: string;
}

export function useScriptEngine({ scriptsDir }: UseScriptEngineParams) {
  const [scripts, setScripts] = useState<string[]>([]);
  const [selectedScript, setSelectedScript] = useState<string>('');
  const [currentRun, setCurrentRun] = useState<ScriptRun | null>(null);
  const [pythonStatus, setPythonStatus] = useState<string>('');
  const logIdRef = useRef(0);

  // Check Python on mount
  useEffect(() => {
    invoke<string>('check_python')
      .then(v => setPythonStatus(v))
      .catch(() => setPythonStatus(''));
  }, []);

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
      const list = await invoke<string[]>('list_scripts', { scriptsDir });
      setScripts(list);
      if (list.length > 0 && !selectedScript) {
        setSelectedScript(list[0]);
      }
    } catch { /* ignore */ }
  }, [scriptsDir, selectedScript]);

  useEffect(() => { refreshScripts(); }, [scriptsDir]);

  const runScript = useCallback(async (devices: string[]) => {
    if (!selectedScript || devices.length === 0) return;
    const scriptPath = `${scriptsDir}/${selectedScript}`;
    try {
      const runId = await invoke<string>('run_script', {
        scriptPath,
        devices,
        scriptsDir,
      });
      setCurrentRun({
        id: runId,
        scriptName: selectedScript,
        devices,
        status: 'running',
        logs: [],
      });
    } catch (e: any) {
      setCurrentRun({
        id: 'error',
        scriptName: selectedScript,
        devices,
        status: 'error',
        logs: [{ id: '0', line: String(e), stream: 'stderr', timestamp: Date.now() }],
      });
    }
  }, [selectedScript, scriptsDir]);

  const stopScript = useCallback(async () => {
    if (!currentRun) return;
    await invoke('stop_script', { scriptId: currentRun.id }).catch(() => {});
    setCurrentRun(prev => prev ? { ...prev, status: 'stopped' } : null);
  }, [currentRun]);

  const openScriptsDir = useCallback(async () => {
    if (!scriptsDir) return;
    await invoke('open_in_finder', { path: scriptsDir }).catch(() => {});
  }, [scriptsDir]);

  return {
    scripts,
    selectedScript,
    setSelectedScript,
    currentRun,
    pythonStatus,
    refreshScripts,
    runScript,
    stopScript,
    openScriptsDir,
  };
}
