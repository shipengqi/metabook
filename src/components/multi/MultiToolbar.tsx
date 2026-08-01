import React from 'react';
import { Play, Square, CloudUpload, Package, Terminal, Camera, RefreshCw, CirclePlus, PowerOff, CheckCircle, XCircle, Loader, Zap } from 'lucide-react';
import { open } from '@tauri-apps/plugin-dialog';
import { useI18n } from '../../i18n';
import ThemedModal from '../ThemedModal';

interface MultiToolbarProps {
  selectedCount: number;
  selectedDevices: Set<string>;
  runningDevices: string[];
  screencapInterval: number;
  onBatchStart: (devices: string[]) => void;
  onBatchStop: (devices: string[]) => void;
  onBatchPushFile: (devices: string[], filePath: string) => Promise<any>;
  onBatchInstallApk: (devices: string[], filePath: string) => Promise<any>;
  onBatchAdbCommand: (devices: string[], cmd: string) => Promise<any>;
  onSaveScreenshots: (devices: string[]) => void;
  onSetInterval: (ms: number) => void;
  onAddDevice: () => void;
  onKillAdb: () => void;
  onLog: (msg: string) => void;
  onEnterGroupControl: () => void;
  apiKeyValid: boolean;
}

type OpStatus = { state: 'idle' } | { state: 'loading'; label: string } | { state: 'done'; ok: boolean; msg: string };

export default function MultiToolbar({
  selectedCount,
  selectedDevices,
  runningDevices,
  screencapInterval,
  onBatchStart,
  onBatchStop,
  onBatchPushFile,
  onBatchInstallApk,
  onBatchAdbCommand,
  onSaveScreenshots,
  onSetInterval,
  onAddDevice,
  onKillAdb,
  onLog,
  onEnterGroupControl,
  apiKeyValid,
}: MultiToolbarProps) {
  const [adbCmd, setAdbCmd] = React.useState('');
  const [showAdbInput, setShowAdbInput] = React.useState(false);
  const [showKillConfirm, setShowKillConfirm] = React.useState(false);
  const [opStatus, setOpStatus] = React.useState<OpStatus>({ state: 'idle' });
  const { t } = useI18n();
  const selected = [...selectedDevices];
  const hasSelected = selected.length > 0;

  const withStatus = async (label: string, fn: () => Promise<any[]>) => {
    setOpStatus({ state: 'loading', label });
    try {
      const results: any[] = await fn();
      const failed = results.filter(r => !r.success);
      if (failed.length === 0) {
        const msg = `[${label}] 成功 (${results.length} 台设备)`;
        setOpStatus({ state: 'done', ok: true, msg: `${label} ✓` });
        onLog(msg);
      } else {
        failed.forEach((r: any) => onLog(`[${label}] ${r.device}: ${r.error || 'failed'}`));
        const errMsg = failed.map((r: any) => `${r.device}: ${r.error || 'failed'}`).join(', ');
        setOpStatus({ state: 'done', ok: false, msg: errMsg });
      }
    } catch (e: any) {
      const msg = `[${label}] 错误: ${String(e)}`;
      setOpStatus({ state: 'done', ok: false, msg: String(e) });
      onLog(msg);
    }
    setTimeout(() => setOpStatus({ state: 'idle' }), 3000);
  };

  const handlePushFile = async () => {
    const filePath = await open({ multiple: false, title: t('multi.toolbar.selectFileToPush') });
    if (filePath && typeof filePath === 'string') {
      await withStatus(t('multi.toolbar.sendFile'), () => onBatchPushFile(selected, filePath));
    }
  };

  const handleInstallApk = async () => {
    const filePath = await open({
      multiple: false,
      title: t('multi.toolbar.selectApk'),
      filters: [{ name: 'APK', extensions: ['apk'] }],
    });
    if (filePath && typeof filePath === 'string') {
      await withStatus(t('multi.toolbar.installApk'), () => onBatchInstallApk(selected, filePath));
    }
  };

  const handleAdbExec = async () => {
    if (!adbCmd.trim()) return;
    const cmd = adbCmd.trim();
    setAdbCmd('');
    setShowAdbInput(false);
    await withStatus(`shell: ${cmd}`, () => onBatchAdbCommand(selected, cmd));
  };

  return (
    <div className="flex items-center gap-2 px-3 py-2 border-b border-zinc-700 glass flex-wrap">
      <ThemedModal
        isOpen={showKillConfirm}
        onClose={() => setShowKillConfirm(false)}
        kind="warning"
        title={t('sidebar.killAdb')}
        message={t('sidebar.killAdbTitle')}
        showCancel
        cancelLabel={t('common.cancel')}
        actionLabel={t('sidebar.killAdb')}
        onAction={onKillAdb}
      />

      {/* Batch start */}
      <ToolbarButton
        icon={<Play size={12} />}
        label={t('multi.toolbar.batchStart')}
        disabled={!hasSelected || !apiKeyValid}
        onClick={() => onBatchStart(selected.filter(d => !runningDevices.includes(d)))}
        variant="green"
      />

      {/* Batch stop */}
      <ToolbarButton
        icon={<Square size={12} />}
        label={t('multi.toolbar.batchStop')}
        disabled={!hasSelected || !apiKeyValid}
        onClick={() => onBatchStop(selected.filter(d => runningDevices.includes(d)))}
        variant="red"
      />

      {/* Group control */}
      <ToolbarButton
        icon={<Zap size={12} />}
        label="群控"
        disabled={selectedCount < 1}
        onClick={onEnterGroupControl}
        variant="primary"
      />

      <div className="w-px h-5 bg-zinc-700 mx-1" />

      {/* Add device */}
      <ToolbarButton
        icon={<CirclePlus size={12} />}
        label={t('multi.toolbar.addDevice')}
        disabled={!apiKeyValid}
        onClick={onAddDevice}
        variant="primary"
      />

      {/* Kill ADB */}
      <ToolbarButton
        icon={<PowerOff size={12} />}
        label={t('sidebar.killAdb')}
        disabled={false}
        onClick={() => setShowKillConfirm(true)}
        variant="red"
      />

      <div className="w-px h-5 bg-zinc-700 mx-1" />

      {/* Send file */}
      <ToolbarButton
        icon={<CloudUpload size={12} />}
        label={t('multi.toolbar.sendFile')}
        disabled={!hasSelected}
        onClick={handlePushFile}
      />

      {/* Install APK */}
      <ToolbarButton
        icon={<Package size={12} />}
        label={t('multi.toolbar.installApk')}
        disabled={!hasSelected}
        onClick={handleInstallApk}
      />

      {/* ADB Shell */}
      <div className="relative">
        <ToolbarButton
          icon={<Terminal size={12} />}
          label={t('multi.toolbar.adbShell')}
          disabled={!hasSelected}
          onClick={() => setShowAdbInput(v => !v)}
          active={showAdbInput}
        />
        {showAdbInput && (
          <div className="absolute top-full left-0 mt-1 z-50 bg-zinc-800 border border-zinc-600 rounded-lg shadow-xl p-2 flex gap-2" style={{ minWidth: 280 }}>
            <input
              className="flex-1 text-xs bg-zinc-700 text-white px-2 py-1 rounded border border-zinc-600 outline-none font-mono"
              placeholder={t('multi.toolbar.adbShellPlaceholder')}
              value={adbCmd}
              autoFocus
              onChange={e => setAdbCmd(e.target.value)}
              onKeyDown={e => { if (e.key === 'Enter') handleAdbExec(); if (e.key === 'Escape') setShowAdbInput(false); }}
            />
            <button
              className="text-xs bg-primary hover:bg-primary/80 text-on-primary px-2 rounded transition-colors"
              onClick={handleAdbExec}
            >
              {t('multi.toolbar.execute')}
            </button>
          </div>
        )}
      </div>

      {/* Save screenshots */}
      <ToolbarButton
        icon={<Camera size={12} />}
        label={t('multi.toolbar.saveScreenshots')}
        disabled={!hasSelected}
        onClick={() => onSaveScreenshots(selected)}
      />

      <div className="flex-1" />

      {/* Op status */}
      {opStatus.state !== 'idle' && (
        <div className={`flex items-center gap-1.5 text-[11px] px-2 py-0.5 rounded border ${
          opStatus.state === 'loading' ? 'border-zinc-600 text-zinc-400' :
          opStatus.ok ? 'border-green-700 text-green-400' : 'border-red-700 text-red-400'
        }`}>
          {opStatus.state === 'loading' && <Loader size={11} className="animate-spin" />}
          {opStatus.state === 'done' && opStatus.ok && <CheckCircle size={11} />}
          {opStatus.state === 'done' && !opStatus.ok && <XCircle size={11} />}
          <span className="max-w-[240px] truncate">
            {opStatus.state === 'loading' ? opStatus.label : opStatus.msg}
          </span>
        </div>
      )}

      {/* Selected count */}
      <span className="text-[11px] text-zinc-500">
        {t('multi.toolbar.selected')} <span className="text-zinc-300 font-semibold">{selectedCount}</span> {t('multi.toolbar.devices')}
      </span>

      {/* Screencap interval */}
      <div className="flex items-center gap-1.5">
        <RefreshCw size={10} className="text-zinc-500" />
        <select
          className="text-[11px] bg-zinc-800 text-zinc-300 border border-zinc-700 rounded px-1 py-0.5 outline-none"
          value={screencapInterval}
          onChange={e => onSetInterval(Number(e.target.value))}
        >
          <option value={1000}>1s</option>
          <option value={2000}>2s</option>
          <option value={3000}>3s</option>
          <option value={5000}>5s</option>
          <option value={10000}>10s</option>
        </select>
      </div>
    </div>
  );
}

function ToolbarButton({
  icon,
  label,
  disabled,
  onClick,
  variant = 'default',
  active,
}: {
  icon: React.ReactNode;
  label: string;
  disabled?: boolean;
  onClick: () => void;
  variant?: 'default' | 'green' | 'red' | 'primary';
  active?: boolean;
}) {
  const base = 'flex items-center gap-1.5 px-2.5 py-1 rounded text-[11px] font-medium transition-all border cursor-pointer disabled:cursor-not-allowed';
  const colors =
    variant === 'green' ? 'border-green-700 text-green-400 hover:bg-green-900/40 disabled:border-zinc-700 disabled:text-zinc-600' :
    variant === 'red' ? 'border-red-800 text-red-400 hover:bg-red-900/40 disabled:border-zinc-700 disabled:text-zinc-600' :
    variant === 'primary' ? 'border-primary/60 text-primary hover:bg-primary/20' :
    active ? 'border-primary text-primary bg-primary/20' :
    'border-zinc-700 text-zinc-400 hover:bg-zinc-700/50 hover:text-zinc-200 disabled:text-zinc-600 disabled:cursor-not-allowed';

  return (
    <button className={`${base} ${colors}`} disabled={disabled} onClick={onClick}>
      {icon}
      {label}
    </button>
  );
}
