import { useState, useEffect, useCallback, useRef } from 'react';
import { listen } from '@tauri-apps/api/event';
import type { ScriptRun, ScriptLogLine } from '../types/scriptEngine';
import { useTauriClient } from '../services/TauriClientContext';
import { appErrorMessage } from '../services/appError';
import { useI18n } from '../i18n';

interface UseScriptEngineParams {
  scriptsDir: string;
}

/**
 * UI-side safety fuse while waiting for the backend's terminal
 * confirmation. This is NOT a script runtime limit: the timer starts
 * only when the user clicks Stop, so a script that runs for hours stays
 * in `running` and is never affected. It bounds the *cancellation*
 * chain instead (`on_progress` is per VM op, `sleep` polls every 100ms,
 * the `http` binding has a 10s total timeout, then cleanup runs).
 *
 * If it fires we deliberately do NOT set `status: 'stopped'` — that
 * would just reproduce the old "Stop looks successful but the script
 * keeps running" bug, 15 seconds later. We keep `stopping` (button
 * stays disabled) and append a stderr warning line.
 */
export const STOP_CONFIRM_TIMEOUT_MS = 15_000;

interface PendingStop {
  runId: string;
  timer: ReturnType<typeof setTimeout>;
}

export function useScriptEngine({ scriptsDir }: UseScriptEngineParams) {
  const tauri = useTauriClient();
  const { t } = useI18n();
  const [scripts, setScripts] = useState<string[]>([]);
  const [selectedScript, setSelectedScript] = useState<string>('');
  const [currentRun, setCurrentRun] = useState<ScriptRun | null>(null);
  const logIdRef = useRef(0);
  const stopTimerRef = useRef<PendingStop | null>(null);

  const clearStopTimer = useCallback((id?: string) => {
    const pending = stopTimerRef.current;
    if (!pending) return;
    if (id !== undefined && pending.runId !== id) return;
    clearTimeout(pending.timer);
    stopTimerRef.current = null;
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

  // Terminal confirmation for a run — emitted by the Rust per-run
  // supervisor after every device task settled, cleanup ran, and the
  // run_id was deregistered. Fires for cancellation AND natural
  // completion, so the UI no longer stays "running" forever after a
  // script finishes on its own.
  useEffect(() => {
    const unlisten = listen<{ id: string }>('script-stopped', (event) => {
      const { id } = event.payload;
      clearStopTimer(id);
      setCurrentRun(prev =>
        prev && prev.id === id && (prev.status === 'running' || prev.status === 'stopping')
          ? { ...prev, status: 'stopped' }
          : prev
      );
    });
    return () => { unlisten.then(f => f()); };
  }, [clearStopTimer]);

  // Never leave a timer running after unmount.
  useEffect(() => () => clearStopTimer(), [clearStopTimer]);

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
    // A previous run's pending confirmation must not resolve the new run.
    clearStopTimer();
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
  }, [selectedScript, scriptsDir, tauri, clearStopTimer]);

  const stopScript = useCallback(async () => {
    const run = currentRun;
    if (!run || run.status !== 'running') return;
    const runId = run.id;

    setCurrentRun(prev =>
      prev && prev.id === runId ? { ...prev, status: 'stopping' } : prev
    );

    const timer = setTimeout(() => {
      setCurrentRun(prev => {
        if (!prev || prev.id !== runId || prev.status !== 'stopping') return prev;
        const warning: ScriptLogLine = {
          id: String(logIdRef.current++),
          line: t('multi.scriptPanel.stopUnconfirmed'),
          stream: 'stderr',
          timestamp: Date.now(),
        };
        return { ...prev, logs: [...prev.logs.slice(-500), warning] };
      });
      if (stopTimerRef.current?.runId === runId) {
        stopTimerRef.current = null;
      }
    }, STOP_CONFIRM_TIMEOUT_MS);
    stopTimerRef.current = { runId, timer };

    // `stop_script` stays idempotent `AppResult<()>`: an unknown / already
    // finished id resolves Ok but produces no confirmation event. The
    // timeout above is what keeps the UI honest in that case.
    await tauri.stopScript(runId).catch(() => {});
  }, [currentRun, tauri, t]);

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
