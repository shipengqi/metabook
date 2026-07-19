import React from 'react';
import { Play, Square, UploadCloud, Package, Terminal, Camera, RefreshCw, PlusCircle, PowerOff } from 'lucide-react';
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
  onBatchPushFile: (devices: string[], filePath: string) => void;
  onBatchInstallApk: (devices: string[], filePath: string) => void;
  onBatchAdbCommand: (devices: string[], cmd: string) => void;
  onSaveScreenshots: (devices: string[]) => void;
  onSetInterval: (ms: number) => void;
  onAddDevice: () => void;
  onKillAdb: () => void;
  apiKeyValid: boolean;
}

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
  apiKeyValid,
}: MultiToolbarProps) {
  const [adbCmd, setAdbCmd] = React.useState('');
  const [showAdbInput, setShowAdbInput] = React.useState(false);
  const [showKillConfirm, setShowKillConfirm] = React.useState(false);
  const { t } = useI18n();
  const selected = [...selectedDevices];
  const hasSelected = selected.length > 0;

  const handlePushFile = async () => {
    const filePath = await open({ multiple: false, title: t('multi.toolbar.selectFileToPush') });
    if (filePath && typeof filePath === 'string') {
      onBatchPushFile(selected, filePath);
    }
  };

  const handleInstallApk = async () => {
    const filePath = await open({
      multiple: false,
      title: t('multi.toolbar.selectApk'),
      filters: [{ name: 'APK', extensions: ['apk'] }],
    });
    if (filePath && typeof filePath === 'string') {
      onBatchInstallApk(selected, filePath);
    }
  };

  const handleAdbExec = () => {
    if (!adbCmd.trim()) return;
    onBatchAdbCommand(selected, adbCmd.trim());
    setAdbCmd('');
    setShowAdbInput(false);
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

      <div className="w-px h-5 bg-zinc-700 mx-1" />

      {/* Add device */}
      <ToolbarButton
        icon={<PlusCircle size={12} />}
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
        icon={<UploadCloud size={12} />}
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
