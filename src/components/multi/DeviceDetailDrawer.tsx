import React from 'react';
import { X, Maximize2, Info, Settings, RefreshCw } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import type { ScrcpyConfig } from '../../hooks/useScrcpy';
import ControlPanel from '../ControlPanel';
import SessionBehavior from '../SessionBehavior';
import { useI18n } from '../../i18n';

interface DeviceDetailDrawerProps {
  serial: string | null;
  onClose: () => void;
  effectiveConfig: ScrcpyConfig;
  onConfigChange: (partial: Partial<ScrcpyConfig>) => void;
}

export default function DeviceDetailDrawer({
  serial,
  onClose,
  effectiveConfig,
  onConfigChange,
}: DeviceDetailDrawerProps) {
  const [activeTab, setActiveTab] = React.useState<'config' | 'info'>('config');
  const [deviceInfo, setDeviceInfo] = React.useState<Record<string, string>>({});
  const [applyState, setApplyState] = React.useState<'idle' | 'loading' | 'ok' | 'error'>('idle');
  const { t } = useI18n();

  const isOpen = serial !== null;

  React.useEffect(() => {
    if (activeTab === 'info' && serial) {
      loadDeviceInfo(serial);
    }
  }, [activeTab, serial]);

  const loadDeviceInfo = async (s: string) => {
    const run = async (cmd: string) => {
      try {
        const res: any = await invoke('run_terminal_command', { device: s, cmd, customPath: effectiveConfig.scrcpyPath });
        if (res && typeof res === 'object' && 'stdout' in res) return (res.stdout as string).trim() || '—';
        return typeof res === 'string' ? res.trim() : '—';
      } catch { return '—'; }
    };
    const [size, sdk, brand, model] = await Promise.all([
      run('shell wm size'),
      run('shell getprop ro.build.version.sdk'),
      run('shell getprop ro.product.brand'),
      run('shell getprop ro.product.model'),
    ]);
    setDeviceInfo({ size, sdk, brand, model });
  };

  const setConfig = (c: ScrcpyConfig) => {
    onConfigChange(c);
  };

  if (!isOpen) return null;

  const shortSerial = serial && serial.length > 18 ? serial.slice(0, 16) + '…' : serial;

  return (
    <>
      <div className="fixed inset-0 z-40 bg-black/50 backdrop-blur-sm" onClick={onClose} />

      <div className="fixed right-0 top-0 h-full w-[420px] z-50 glass border-l border-zinc-800 flex flex-col shadow-2xl animate-in slide-in-from-right duration-200">
        {/* Header */}
        <div className="flex items-center justify-between px-4 py-3 border-b border-zinc-800 flex-shrink-0">
          <div className="flex items-center gap-2 min-w-0">
            <span className="text-[11px] font-black uppercase tracking-widest text-zinc-300 truncate">{shortSerial}</span>
          </div>
          <button onClick={onClose} className="text-zinc-500 hover:text-white transition-colors flex-shrink-0">
            <X size={16} />
          </button>
        </div>

        {/* Tabs */}
        <div className="px-4 pt-3 flex-shrink-0">
          <div className="bg-black/40 p-1 rounded-lg flex gap-1 border border-zinc-800/50">
            <button
              onClick={() => setActiveTab('config')}
              className={`flex-1 py-1.5 text-[9px] font-black uppercase tracking-widest flex items-center justify-center gap-1.5 rounded-md transition-all ${activeTab === 'config' ? 'bg-primary text-on-primary shadow-lg' : 'text-zinc-500 hover:text-zinc-300'}`}
            >
              <Settings size={10} /> {t('multi.deviceDetailDrawer.mirrorConfig')}
            </button>
            <button
              onClick={() => setActiveTab('info')}
              className={`flex-1 py-1.5 text-[9px] font-black uppercase tracking-widest flex items-center justify-center gap-1.5 rounded-md transition-all ${activeTab === 'info' ? 'bg-primary text-on-primary shadow-lg' : 'text-zinc-500 hover:text-zinc-300'}`}
            >
              <Info size={10} /> {t('multi.deviceDetailDrawer.deviceInfo')}
            </button>
          </div>
        </div>

        {/* Content */}
        <div className="flex-1 overflow-y-auto custom-scrollbar">
          {activeTab === 'config' && (
            <div className="px-4 py-3 space-y-4">
              <ControlPanel
                config={effectiveConfig}
                setConfig={setConfig}
                isRunning={false}
              />
              <SessionBehavior
                config={effectiveConfig}
                setConfig={setConfig}
              />
            </div>
          )}

          {activeTab === 'info' && (
            <div className="px-4 py-4 space-y-3">
              {Object.entries(deviceInfo).length === 0 ? (
                <div className="text-[11px] text-zinc-600 text-center py-8">{t('multi.deviceDetailDrawer.loading')}</div>
              ) : (
                [
                  { label: t('multi.deviceDetailDrawer.brand'), value: deviceInfo.brand },
                  { label: t('multi.deviceDetailDrawer.model'), value: deviceInfo.model },
                  { label: t('multi.deviceDetailDrawer.resolution'), value: deviceInfo.size },
                  { label: 'Android SDK', value: deviceInfo.sdk },
                  { label: 'Serial', value: serial },
                ].map(({ label, value }) => (
                  <div key={label} className="flex items-center justify-between py-2 border-b border-zinc-800/40">
                    <span className="text-[10px] text-zinc-500 font-bold uppercase tracking-wider">{label}</span>
                    <span className="text-[11px] text-zinc-300 font-mono">{value}</span>
                  </div>
                ))
              )}
            </div>
          )}
        </div>

        {/* Footer */}
        <div className="px-4 py-3 border-t border-zinc-800 flex-shrink-0 space-y-2">
          <button
            disabled={applyState === 'loading'}
            onClick={async () => {
              if (!serial) return;
              setApplyState('loading');
              try {
                await invoke('stop_device_stream', { device: serial });
                await invoke('start_mirror_stream', {
                  device: serial,
                  config: {
                    customPath: effectiveConfig.scrcpyPath ?? null,
                    maxSize: effectiveConfig.res && effectiveConfig.res !== '0' ? parseInt(effectiveConfig.res) || null : null,
                    maxFps: effectiveConfig.fps ?? null,
                    bitrate: effectiveConfig.bitrate ?? null,
                    rotation: effectiveConfig.rotation && effectiveConfig.rotation !== '0' ? parseInt(effectiveConfig.rotation) || null : null,
                    stayAwake: effectiveConfig.stayAwake ?? null,
                    keepActive: effectiveConfig.keepActive ?? null,
                    turnOffScreen: effectiveConfig.turnOff ?? null,
                    hidKeyboard: effectiveConfig.hidKeyboard ?? null,
                    hidMouse: effectiveConfig.hidMouse ?? null,
                  },
                });
                setApplyState('ok');
              } catch {
                setApplyState('error');
              }
              setTimeout(() => setApplyState('idle'), 2000);
            }}
            className="w-full py-2 bg-zinc-800/60 hover:bg-zinc-700/60 border border-zinc-700 disabled:opacity-50 disabled:cursor-not-allowed text-zinc-300 rounded-xl text-[11px] font-black uppercase tracking-widest transition-all flex items-center justify-center gap-2"
          >
            {applyState === 'loading' && <RefreshCw size={11} className="animate-spin" />}
            {applyState === 'ok' && <span className="text-green-400">✓ 已应用</span>}
            {applyState === 'error' && <span className="text-red-400">✗ 应用失败</span>}
            {applyState === 'idle' && <><RefreshCw size={11} /> 应用配置</>}
          </button>
          <p className="text-[9px] text-zinc-600 text-center leading-relaxed">
            重新连接设备后自动生效，无需手动应用
          </p>
          <button
            onClick={() => {
              if (serial) invoke('open_device_window', { master: serial, targets: [serial] }).catch(console.error);
              onClose();
            }}
            className="w-full py-2.5 bg-primary/20 hover:bg-primary/30 border border-primary/50 text-primary rounded-xl text-[11px] font-black uppercase tracking-widest transition-all flex items-center justify-center gap-2"
          >
            <Maximize2 size={12} /> 打开控制窗口
          </button>
        </div>
      </div>
    </>
  );
}
