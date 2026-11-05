import { useContext } from 'react';
import { MultiDeviceContext } from '../../contexts/MultiDeviceContext';
import { apiKeyStatusKey } from '../ApiKeyStatusText';
import React from 'react';
import { Play, Square, RefreshCw, FolderOpen, FolderSearch } from 'lucide-react';
import { open } from '@tauri-apps/plugin-dialog';
import { useScriptEngine } from '../../hooks/useScriptEngine';
import { BtnTooltip } from '../Tooltip';
import { useI18n } from '../../i18n';

interface ScriptPanelProps {
  selectedDevices: Set<string>;
  onlineDevices: string[];
  scriptsDir: string;
  onScriptsDirChange: (dir: string) => void;
  apiKeyValid: boolean;
}

export default function ScriptPanel({ selectedDevices, onlineDevices, scriptsDir, onScriptsDirChange, apiKeyValid }: ScriptPanelProps) {
  const {
    scripts,
    selectedScript,
    setSelectedScript,
    currentRun,
    refreshScripts,
    runScript,
    stopScript,
    openScriptsDir,
  } = useScriptEngine({ scriptsDir });

  const logEndRef = React.useRef<HTMLDivElement>(null);

  React.useEffect(() => {
    logEndRef.current?.scrollIntoView({ behavior: 'smooth' });
  }, [currentRun?.logs]);

  // `stopping` must count as "busy" too, otherwise the Run button
  // reappears while the backend is still cancelling and the user could
  // start a second run against the same devices.
  const isRunning = currentRun?.status === 'running' || currentRun?.status === 'stopping';
  const isStopping = currentRun?.status === 'stopping';
  const selectedList = [...selectedDevices].filter(d => onlineDevices.includes(d));
  const { t } = useI18n();
  const ctx = useContext(MultiDeviceContext);
  const keyReason = ctx ? t('apiKey.' + apiKeyStatusKey(ctx.apiKey)) : t('apiKey.unconfigured');
  const [isRefreshing, setIsRefreshing] = React.useState(false);

  const handleRefresh = async () => {
    setIsRefreshing(true);
    await refreshScripts();
    setIsRefreshing(false);
  };

  const handleSelectDir = async () => {
    const selected = await open({ directory: true, multiple: false, title: t('multi.scriptPanel.selectDirDialogTitle') });
    if (selected && typeof selected === 'string') {
      onScriptsDirChange(selected);
    }
  };

  return (
    <div className="flex flex-col h-full">
      {/* Header */}
      <div className="flex items-center gap-2 px-3 py-2 border-b border-zinc-800/60 flex-shrink-0">
        <div className="flex-1" />

        {/* Controls */}
        <div className="flex items-center gap-2">
          {/* Script selector */}
          {/* data-testid literal ("script-list") mirrors
              `e2e/helpers/testids.ts::testIds.scriptList`. See
              ADR-010 §Conventions — testids.ts is test-only and must
              not be imported from src/. */}
          <select
            data-testid="script-list"
            className="text-[11px] bg-zinc-800 text-zinc-300 border border-zinc-700 rounded px-1.5 py-0.5 outline-none max-w-[160px]"
            value={selectedScript}
            onChange={e => setSelectedScript(e.target.value)}
            disabled={isRunning}
          >
            {scripts.length === 0 && <option value="">{t('multi.scriptPanel.noScripts')}</option>}
            {scripts.map(s => <option key={s} value={s}>{s}</option>)}
          </select>

          <BtnTooltip text={t('multi.scriptPanel.refreshScripts')}>
            <button
              className="text-zinc-500 hover:text-zinc-300 transition-colors disabled:opacity-40"
              onClick={handleRefresh}
              disabled={isRefreshing}
            >
              <RefreshCw size={12} className={isRefreshing ? 'animate-spin' : ''} />
            </button>
          </BtnTooltip>

          <BtnTooltip text={scriptsDir ? t('multi.scriptPanel.openDir', { dir: scriptsDir }) : t('multi.scriptPanel.openDirDefault')}>
            <button
              className="text-zinc-500 hover:text-zinc-300 transition-colors disabled:opacity-30 disabled:cursor-not-allowed"
              onClick={openScriptsDir}
              disabled={!scriptsDir}
            >
              <FolderOpen size={12} />
            </button>
          </BtnTooltip>

          <BtnTooltip text={t('multi.scriptPanel.selectDir')}>
            <button
              className="text-zinc-500 hover:text-zinc-300 transition-colors"
              onClick={handleSelectDir}
            >
              <FolderSearch size={12} />
            </button>
          </BtnTooltip>

          {/* Device count indicator */}
          <span className="text-[10px] text-zinc-500">
            {t('multi.scriptPanel.targetDevices')} <span className="text-zinc-300 font-semibold">{selectedList.length}</span> {t('multi.scriptPanel.devices')}
          </span>

          {/* Run / Stop */}
          {isRunning ? (
            <button
              // data-testid literal ("script-stop-btn") mirrors
              // e2e/helpers/testids.ts::testIds.scriptStopBtn.
              data-testid="script-stop-btn"
              className="flex items-center gap-1 px-2.5 py-1 rounded text-[11px] font-medium border border-red-800 text-red-400 hover:bg-red-900/40 transition-all disabled:opacity-40 disabled:cursor-not-allowed"
              onClick={stopScript}
              disabled={isStopping}
            >
              <Square size={11} fill="currentColor" /> {t(isStopping ? 'multi.scriptPanel.stopping' : 'multi.scriptPanel.stop')}
            </button>
          ) : (
            <button
              data-testid="script-run-btn"
              title={!apiKeyValid ? keyReason : (!selectedScript || selectedList.length === 0) ? t('apiKey.scriptReason') : undefined}
              className="flex items-center gap-1 px-2.5 py-1 rounded text-[11px] font-medium border border-green-700 text-green-400 hover:bg-green-900/40 transition-all disabled:border-zinc-700 disabled:text-zinc-600 disabled:cursor-not-allowed"
              onClick={() => runScript(selectedList)}
              disabled={!selectedScript || selectedList.length === 0 || !apiKeyValid}
            >
              <Play size={11} /> {t('multi.scriptPanel.run')}
            </button>
          )}
        </div>
      </div>

      {/* Scripts dir hint */}
      {!scriptsDir && (
        <div className="text-[10px] text-zinc-400 px-3 py-1.5 bg-zinc-800/60 border-b border-zinc-700/50 flex items-center gap-1">
          {t('multi.scriptPanel.selectDirHint')}
          <FolderSearch size={10} className="inline text-zinc-300" />
          {t('multi.scriptPanel.selectDirHint2')}
        </div>
      )}

      {/* Log area */}
      <div data-testid="script-log" className="flex-1 overflow-y-auto px-3 py-2 font-mono">
        {!currentRun && (
          <div className="text-[10px] text-zinc-600 text-center mt-4">
            {t('multi.scriptPanel.emptyHint')}
          </div>
        )}
        {currentRun?.logs.map(log => (
          <div
            key={log.id}
            className={`text-[10px] leading-5 ${log.stream === 'stderr' ? 'text-red-400' : 'text-zinc-300'}`}
          >
            {log.line}
          </div>
        ))}
        <div ref={logEndRef} />
      </div>
    </div>
  );
}
