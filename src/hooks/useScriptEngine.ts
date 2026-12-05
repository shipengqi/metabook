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
 * If it fires we deliberately do NOT set `status: 'stopped'`: that
 * would remount the Run button and let the user start a SECOND script
 * against devices where the first one may still be executing. We also
 * do NOT stay in `stopping` forever — that leaves the Stop button
 * disabled with no way out short of restarting the app.
 *
 * Instead we return to `running` (the truthful state: we have no
 * evidence the script stopped), append a stderr warning, and re-enable
 * Stop so the user can retry the cancellation. A late
 * `script-stopped` still settles the run normally via the listener.
 */
export const STOP_CONFIRM_TIMEOUT_MS = 15_000;

/** Bounded so a long-lived session cannot accumulate run ids forever. */
const TERMINAL_IDS_LIMIT = 32;
const PENDING_LOGS_MAX_RUNS = 32;
const PENDING_LOGS_MAX_LINES = 100;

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
  // Bumped on every scriptsDir change so an in-flight listScripts from the
  // previous directory cannot overwrite the new directory's list/selection.
  const dirGenerationRef = useRef(0);
  const logIdRef = useRef(0);
  const stopTimerRef = useRef<PendingStop | null>(null);
  // Terminal confirmations can arrive BEFORE `run_script`'s promise
  // resolves and React commits `currentRun.id` (a run that fails every
  // device preflight settles in ~100ms; runner.rs's 100ms fan-out delay
  // is a hedge, not a guarantee on a slow WebView). Dropping that event
  // wedges the UI in `running`/`stopping` forever. Buffer the ids so
  // `runScript` / `stopScript` can settle once they catch up.
  const terminalRunIdsRef = useRef<Set<string>>(new Set());
  // `script-log` is gated on `currentRun.id` for the same reason: lines
  // emitted inside the first 100ms of a run can beat the IPC round-trip.
  // Buffer them per run id and flush into `currentRun.logs` when the id
  // is known, so a fast `[sleep] entering` heartbeat is never lost.
  const currentRunIdRef = useRef<string | null>(null);
  const pendingLogsRef = useRef<Map<string, ScriptLogLine[]>>(new Map());

  const bufferLog = useCallback((id: string, line: ScriptLogLine) => {
    const map = pendingLogsRef.current;
    const lines = map.get(id) ?? [];
    lines.push(line);
    if (lines.length > PENDING_LOGS_MAX_LINES) lines.splice(0, lines.length - PENDING_LOGS_MAX_LINES);
    map.set(id, lines);
    if (map.size > PENDING_LOGS_MAX_RUNS) {
      const oldest = map.keys().next().value;
      if (oldest !== undefined) map.delete(oldest);
    }
  }, []);

  const takePendingLogs = useCallback((id: string): ScriptLogLine[] => {
    const lines = pendingLogsRef.current.get(id) ?? [];
    pendingLogsRef.current.delete(id);
    return lines;
  }, []);

  const rememberTerminal = useCallback((id: string) => {
    const ids = terminalRunIdsRef.current;
    ids.add(id);
    if (ids.size > TERMINAL_IDS_LIMIT) {
      const oldest = ids.values().next().value;
      if (oldest !== undefined) ids.delete(oldest);
    }
  }, []);

  const clearStopTimer = useCallback((id?: string) => {
    const pending = stopTimerRef.current;
    if (!pending) return;
    if (id !== undefined && pending.runId !== id) return;
    clearTimeout(pending.timer);
    stopTimerRef.current = null;
  }, []);

  // A tight `print` loop can emit hundreds of lines per frame. Batch them
  // into one state update per animation frame: the old code did an O(n)
  // array copy + setState per line, which could saturate React and the
  // IPC listener at the same time. Order and the 500-line cap are kept.
  const batchedLogsRef = useRef<Array<{ id: string; line: ScriptLogLine }>>([]);
  const logRafRef = useRef<number>(0);

  const flushLogs = useCallback(() => {
    logRafRef.current = 0;
    const pending = batchedLogsRef.current;
    batchedLogsRef.current = [];
    if (pending.length === 0) return;
    setCurrentRun(prev => {
      if (!prev) return prev;
      const accepted = pending
        .filter(p => p.id === prev.id)
        .map(p => p.line);
      if (accepted.length === 0) return prev;
      return { ...prev, logs: [...prev.logs, ...accepted].slice(-500) };
    });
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
        if (currentRunIdRef.current !== id) {
          bufferLog(id, logLine);
          return;
        }
        batchedLogsRef.current.push({ id, line: logLine });
        if (logRafRef.current === 0) {
          logRafRef.current = requestAnimationFrame(flushLogs);
        }
      }
    );
    return () => {
      unlisten.then(f => f());
      if (logRafRef.current !== 0) {
        cancelAnimationFrame(logRafRef.current);
        logRafRef.current = 0;
      }
      flushLogs(); // don't drop lines received just before unmount
    };
  }, [bufferLog, flushLogs]);

  // Terminal confirmation for a run — emitted by the Rust per-run
  // supervisor after every device task settled, cleanup ran, and the
  // run_id was deregistered. Fires for cancellation AND natural
  // completion, so the UI no longer stays "running" forever after a
  // script finishes on its own.
  useEffect(() => {
    const unlisten = listen<{ id: string }>('script-stopped', (event) => {
      const { id } = event.payload;
      // Record the id even when there is no matching `currentRun` yet.
      rememberTerminal(id);
      clearStopTimer(id);
      setCurrentRun(prev =>
        prev && prev.id === id && (prev.status === 'running' || prev.status === 'stopping')
          ? { ...prev, status: 'stopped' }
          : prev
      );
    });
    return () => { unlisten.then(f => f()); };
  }, [clearStopTimer, rememberTerminal]);

  // Never leave a timer running after unmount.
  useEffect(() => () => clearStopTimer(), [clearStopTimer]);

  const refreshScripts = useCallback(async () => {
    const generation = dirGenerationRef.current;
    try {
      const list = await tauri.listScripts(scriptsDir);
      if (generation !== dirGenerationRef.current) return;
      setScripts(list);
      // A selection is only meaningful relative to the directory it came
      // from. Keep it when the refreshed list still contains it, otherwise
      // repair it to the first script (or clear it when the list is empty).
      setSelectedScript(prev => (prev && list.includes(prev) ? prev : (list[0] ?? '')));
    } catch { /* ignore */ }
  }, [scriptsDir, tauri]);

  useEffect(() => {
    dirGenerationRef.current += 1;
    // Switching directories invalidates the old relative script name. Clear
    // immediately so Run is disabled until the new list arrives — otherwise
    // `${scriptsDir}/${selectedScript}` points at a nonexistent file and the
    // backend reports "Cannot stat script: ... (os error 3)".
    setScripts([]);
    setSelectedScript('');
    refreshScripts();
  }, [scriptsDir, refreshScripts]);

  const runScript = useCallback(async (devices: string[]) => {
    if (!selectedScript || devices.length === 0) return;
    // A previous run's pending confirmation must not resolve the new run.
    clearStopTimer();
    const scriptPath = `${scriptsDir}/${selectedScript}`;
    try {
      const runId = await tauri.runScript(scriptPath, devices, scriptsDir);
      // Publish the id BEFORE rendering: any log line that raced ahead
      // of this promise has been buffered and can now be flushed.
      currentRunIdRef.current = runId;
      setCurrentRun({
        id: runId,
        scriptName: selectedScript,
        devices,
        // The backend may already have emitted `script-stopped` for a
        // run that never got past device preflight. The listener stored
        // the id; honour it instead of showing a Run that is stuck.
        status: terminalRunIdsRef.current.has(runId) ? 'stopped' : 'running',
        logs: takePendingLogs(runId),
      });
    } catch (e: unknown) {
      currentRunIdRef.current = 'error';
      setCurrentRun({
        id: 'error',
        scriptName: selectedScript,
        devices,
        status: 'error',
        logs: [{ id: '0', line: appErrorMessage(e), stream: 'stderr', timestamp: Date.now() }],
      });
    }
  }, [selectedScript, scriptsDir, tauri, clearStopTimer, takePendingLogs]);

  const stopScript = useCallback(async () => {
    const run = currentRun;
    if (!run || run.status !== 'running') return;
    const runId = run.id;

    // Defensive guard. With the current `runScript` logic this branch is
    // unreachable (an already-terminal id lands as status `stopped`, and
    // the early return above handles that). It stays as a safety net for
    // any future path that can leave `running` while the backend has
    // already deregistered the id: Rust's `stop_script` is idempotent for
    // unknown ids and emits nothing, so calling it would wedge `stopping`
    // until the fuse — which deliberately never claims success.
    if (terminalRunIdsRef.current.has(runId)) {
      clearStopTimer(runId);
      setCurrentRun(prev =>
        prev && prev.id === runId ? { ...prev, status: 'stopped' } : prev
      );
      return;
    }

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
        // Recover to an operable state. `running` is honest (the
        // backend never confirmed termination) and re-enables Stop,
        // whereas `stopped` would remount Run and risk a concurrent
        // second script on the same devices.
        return {
          ...prev,
          status: 'running',
          logs: [...prev.logs.slice(-500), warning],
        };
      });
      if (stopTimerRef.current?.runId === runId) {
        stopTimerRef.current = null;
      }
    }, STOP_CONFIRM_TIMEOUT_MS);
    stopTimerRef.current = { runId, timer };

    // `stop_script` stays idempotent `AppResult<()>`: an unknown / already
    // finished id resolves Ok but produces no confirmation event. The
    // fuse above is what keeps the UI honest AND operable in that case.
    await tauri.stopScript(runId).catch(() => {});
    // The confirmation may have landed while the invoke was in flight.
    if (terminalRunIdsRef.current.has(runId)) {
      clearStopTimer(runId);
      setCurrentRun(prev =>
        prev && prev.id === runId ? { ...prev, status: 'stopped' } : prev
      );
    }
  }, [currentRun, tauri, t, clearStopTimer]);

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
