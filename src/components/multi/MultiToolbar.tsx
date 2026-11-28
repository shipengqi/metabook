import { useContext } from 'react';
import { MultiDeviceContext } from '../../contexts/MultiDeviceContext';
import { apiKeyStatusKey } from '../ApiKeyStatusText';
import React from 'react';
import { CloudUpload, Package, Terminal, CirclePlus, PowerOff, CheckCircle, XCircle, Loader, Zap, RefreshCw } from 'lucide-react';
import { open } from '@tauri-apps/plugin-dialog';
import { useI18n } from '../../i18n';
import ThemedModal from '../ThemedModal';
import { appErrorMessage } from '../../services/appError';

interface MultiToolbarProps {
  selectedCount: number;
  selectedDevices: Set<string>;
  runningDevices: string[];
  masterDevice: string | null;
  onBatchPushFile: (devices: string[], filePath: string) => Promise<any>;
  onBatchInstallApk: (devices: string[], filePath: string) => Promise<any>;
  onBatchAdbCommand: (devices: string[], cmd: string) => Promise<any>;
  onAddDevice: () => void;
  onKillAdb: () => void;
  onLog: (msg: string) => void;
  onEnterGroupControl: () => void;
  apiKeyValid: boolean;
}

type OpStatus = { state: 'idle' } | { state: 'loading'; label: string } | { state: 'done'; ok: boolean; msg: string };

function MultiToolbar({
  selectedCount,
  selectedDevices,
  masterDevice,
  onBatchPushFile,
  onBatchInstallApk,
  onBatchAdbCommand,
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
  const ctx = useContext(MultiDeviceContext);
  const mirrorHealth = ctx?.mirrorHealth;
  const mirrorFailedCount = mirrorHealth?.failedCount ?? 0;
  const keyReason = ctx ? t('apiKey.' + apiKeyStatusKey(ctx.apiKey)) : t('apiKey.unconfigured');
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
    } catch (e: unknown) {
      const errMsg = appErrorMessage(e);
      const msg = `[${label}] 错误: ${errMsg}`;
      setOpStatus({ state: 'done', ok: false, msg: errMsg });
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
        // data-testid literal ("kill-adb-confirm") mirrors
        // e2e/helpers/testids.ts::testIds.killAdbConfirm.
        actionTestid="kill-adb-confirm"
      />

      {(() => {
        const groupDisabledReason =
          !apiKeyValid ? keyReason
          : selectedCount < 2 ? '请先选择至少两台设备（含 Master）'
          : !masterDevice ? '请先点击设备卡片上的 ⭐ 指定一台 Master 设备'
          : !selectedDevices.has(masterDevice) ? 'Master 设备必须在已选中的设备中'
          : '';
        return (
          <ToolbarButton
            icon={<Zap size={12} />}
            label="群控"
            disabled={!!groupDisabledReason}
            title={groupDisabledReason || '进入群控模式'}
            onClick={onEnterGroupControl}
            variant="primary"
          />
        );
      })()}

      <div className="w-px h-5 bg-zinc-700 mx-1" />

      <ToolbarButton
        icon={<CirclePlus size={12} />}
        label={t('multi.toolbar.addDevice')}
        disabled={!apiKeyValid}
        title={!apiKeyValid ? keyReason : undefined}
        onClick={onAddDevice}
        variant="primary"
        // data-testid literal ("add-device-btn") mirrors
        // e2e/helpers/testids.ts::testIds.addDeviceBtn.
        testid="add-device-btn"
      />

      <ToolbarButton
        icon={<PowerOff size={12} />}
        label={t('sidebar.killAdb')}
        disabled={false}
        onClick={() => setShowKillConfirm(true)}
        variant="red"
        // data-testid literal ("kill-adb-btn") mirrors
        // e2e/helpers/testids.ts::testIds.killAdb.
        testid="kill-adb-btn"
      />

      <div className="w-px h-5 bg-zinc-700 mx-1" />

      <ToolbarButton
        icon={<CloudUpload size={12} />}
        label={t('multi.toolbar.sendFile')}
        disabled={!hasSelected}
        onClick={handlePushFile}
      />

      <ToolbarButton
        icon={<Package size={12} />}
        label={t('multi.toolbar.installApk')}
        disabled={!hasSelected}
        onClick={handleInstallApk}
      />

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

      <div className="flex-1" />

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

      <span className="text-[11px] text-zinc-500">
        {t('multi.toolbar.selected')} <span className="text-zinc-300 font-semibold">{selectedCount}</span> {t('multi.toolbar.devices')}
      </span>

      <button
        type="button"
        data-testid="refresh-mirrors-btn"
        aria-label={t('multi.toolbar.refreshMirrors')}
        title={mirrorFailedCount === 0
          ? t('multi.toolbar.noMirrorFailures')
          : t('multi.toolbar.refreshMirrorsHint')}
        disabled={mirrorFailedCount === 0}
        onClick={() => mirrorHealth?.retryAll()}
        className="relative flex items-center justify-center w-6 h-6 ml-1 rounded border border-zinc-700 text-zinc-400 hover:border-primary/60 hover:text-primary disabled:opacity-40 disabled:cursor-not-allowed transition-colors"
      >
        <RefreshCw size={12} />
        {mirrorFailedCount > 0 && (
          <span className="absolute -top-1 -right-1 min-w-[13px] h-[13px] px-0.5 rounded-full bg-red-500 text-white text-[9px] font-bold leading-[13px] text-center">
            {mirrorFailedCount}
          </span>
        )}
      </button>
    </div>
  );
}

// React.memo prevents toolbar re-renders when unrelated parent state changes.
export default React.memo(MultiToolbar);

function ToolbarButton({
  icon,
  label,
  disabled,
  onClick,
  variant = 'default',
  active,
  title,
  testid,
}: {
  icon: React.ReactNode;
  label: string;
  disabled?: boolean;
  onClick: () => void;
  variant?: 'default' | 'green' | 'red' | 'primary';
  active?: boolean;
  title?: string;
  /**
   * Optional `data-testid` value forwarded to the inner `<button>`.
   * Kept out of the production CSS surface (see ADR-010) — only e2e
   * specs read this attribute. Consumers pass the kebab-case value
   * directly; the constant lives in `e2e/helpers/testids.ts`.
   */
  testid?: string;
}) {
  const base = 'flex items-center gap-1.5 px-2.5 py-1 rounded text-[11px] font-medium transition-all border cursor-pointer disabled:cursor-not-allowed';
  const colors =
    variant === 'green' ? 'border-green-700 text-green-400 hover:bg-green-900/40 disabled:border-zinc-700 disabled:text-zinc-600' :
    variant === 'red' ? 'border-red-800 text-red-400 hover:bg-red-900/40 disabled:border-zinc-700 disabled:text-zinc-600' :
    variant === 'primary' ? 'border-primary/60 text-primary hover:bg-primary/20 disabled:border-zinc-700 disabled:text-zinc-600' :
    active ? 'border-primary text-primary bg-primary/20' :
    'border-zinc-700 text-zinc-400 hover:bg-zinc-700/50 hover:text-zinc-200 disabled:text-zinc-600 disabled:cursor-not-allowed';

  // When disabled, browsers suppress `title` tooltips on the <button>. Wrap in
  // a <span> that carries the title so the reason shows on hover either way.
  const btn = (
    <button
      className={`${base} ${colors}`}
      disabled={disabled}
      onClick={onClick}
      title={disabled ? undefined : title}
      data-testid={testid}
    >
      {icon}
      {label}
    </button>
  );
  if (disabled && title) {
    return <span title={title} className="inline-flex">{btn}</span>;
  }
  return btn;
}
