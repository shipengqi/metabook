import React from 'react';
import { Settings, RefreshCw, Wifi, Trash2, Monitor, Star } from 'lucide-react';
import type { DeviceStatus } from '../../types/multiDevice';
import { invoke } from '@tauri-apps/api/core';
import { useI18n } from '../../i18n';
import DeviceStream from '../group/DeviceStream';
import { useMultiDeviceContext } from '../../contexts/MultiDeviceContext';

interface DeviceCardProps {
  serial: string;
  status: DeviceStatus;
  isSelected: boolean;
  isMaster?: boolean;
  broadcastTargets?: string[];
  onToggleSelect: (serial: string) => void;
  onOpenSolo: (serial: string) => void;
  onSetMaster: (serial: string) => void;
  onOpenDetail: (serial: string) => void;
  onReconnect?: (serial: string) => void;
  onDisconnect?: (serial: string) => void;
}

interface StreamSize { w: number; h: number }

function Tip({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="relative group/tip">
      {children}
      <div className="absolute bottom-full left-1/2 -translate-x-1/2 mb-1 px-1.5 py-0.5 bg-zinc-800 border border-zinc-600 text-[9px] text-zinc-200 rounded whitespace-nowrap pointer-events-none opacity-0 group-hover/tip:opacity-100 transition-opacity z-50">
        {label}
      </div>
    </div>
  );
}

function ReconnectModal({ serial, onClose, onReconnect }: {
  serial: string;
  onClose: () => void;
  onReconnect?: (serial: string) => void;
}) {
  const { t } = useI18n();
  const [address, setAddress] = React.useState(serial);

  const handleConnect = () => {
    if (!address.trim()) return;
    onReconnect?.(address.trim());
    onClose();
  };

  return (
    <div className="fixed inset-0 z-[200] flex items-center justify-center">
      <div className="absolute inset-0 bg-black/60 backdrop-blur-sm" onClick={onClose} />
      <div className="relative z-10 glass border border-zinc-700 rounded-xl p-4 w-72 shadow-2xl space-y-3">
        <div className="flex items-center gap-2">
          <Wifi size={13} className="text-amber-400" />
          <span className="text-[11px] font-black uppercase tracking-widest text-zinc-300">
            {t('multi.deviceCard.reconnect')}
          </span>
        </div>
        <p className="text-[10px] text-zinc-500 leading-relaxed">
          {t('multi.deviceCard.reconnectHint')}
        </p>
        <input
          type="text"
          value={address}
          onChange={e => setAddress(e.target.value)}
          onKeyDown={e => e.key === 'Enter' && handleConnect()}
          autoFocus
          className="w-full bg-black/40 border border-zinc-700 focus:border-amber-400/60 rounded-lg px-3 py-1.5 text-xs text-zinc-200 font-mono outline-none transition-colors"
        />
        <div className="flex gap-2">
          <button
            onClick={onClose}
            className="flex-1 py-1.5 border border-zinc-700 hover:border-zinc-500 text-zinc-500 hover:text-zinc-300 rounded-lg text-[10px] font-black uppercase transition-all"
          >
            {t('common.cancel')}
          </button>
          <button
            onClick={handleConnect}
            disabled={!address.trim()}
            className="flex-1 py-1.5 bg-amber-500/20 border border-amber-500/40 hover:bg-amber-500/30 text-amber-400 rounded-lg text-[10px] font-black uppercase transition-all disabled:opacity-40"
          >
            {t('common.connect')}
          </button>
        </div>
      </div>
    </div>
  );
}

export default function DeviceCard({
  serial,
  status,
  isSelected,
  isMaster = false,
  broadcastTargets,
  onToggleSelect,
  onOpenSolo,
  onSetMaster,
  onOpenDetail,
  onReconnect,
  onDisconnect,
}: DeviceCardProps) {
  const { config } = useMultiDeviceContext();
  const { t } = useI18n();
  const cardRef = React.useRef<HTMLDivElement>(null);
  const [isVisible, setIsVisible] = React.useState(false);
  const [streamSize, setStreamSize] = React.useState<StreamSize>({ w: 0, h: 0 });
  const [reconnectOpen, setReconnectOpen] = React.useState(false);

  // Start/stop stream based on visibility and online status
  React.useEffect(() => {
    const el = cardRef.current;
    if (!el) return;
    const observer = new IntersectionObserver(
      ([entry]) => setIsVisible(entry.isIntersecting),
      { threshold: 0.1 }
    );
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  React.useEffect(() => {
    if (!isVisible || status === 'offline') return;
    let cancelled = false;
    invoke<[number, number]>('start_mirror_stream', {
        device: serial,
        config: {
          customPath: config?.scrcpyPath ?? null,
          maxSize: config?.res && config.res !== '0' ? parseInt(config.res) || null : null,
          maxFps: config?.fps ?? null,
          bitrate: config?.bitrate ?? null,
          rotation: config?.rotation && config.rotation !== '0' ? parseInt(config.rotation) || null : null,
          stayAwake: config?.stayAwake ?? null,
          keepActive: config?.keepActive ?? null,
          turnOffScreen: config?.turnOff ?? null,
          hidKeyboard: config?.hidKeyboard ?? null,
          hidMouse: config?.hidMouse ?? null,
        },
      })
      .then(([w, h]) => { if (!cancelled) setStreamSize({ w, h }); })
      .catch(() => {});
    return () => {
      cancelled = true;
      invoke('stop_device_stream', { device: serial }).catch(() => {});
      setStreamSize({ w: 0, h: 0 });
    };
  }, [isVisible, serial, status]);

  const targets = broadcastTargets ?? [serial];

  const statusColor =
    status === 'mirroring' ? 'bg-green-500' :
    status === 'idle' ? 'bg-zinc-500' :
    'bg-red-500';

  const shortSerial = serial.length > 14 ? serial.slice(0, 12) + '…' : serial;
  const isWifi = serial.includes(':') || serial.includes('.');

  return (
    <>
    <div
      ref={cardRef}
      className={`relative flex flex-col rounded-lg border transition-all cursor-pointer select-none group
        ${isSelected
          ? 'border-primary bg-primary/5'
          : 'border-zinc-700 bg-zinc-900 hover:border-zinc-500'
        }`}
      onClick={() => onToggleSelect(serial)}
    >
      {/* Video stream area */}
      <div className="relative w-full aspect-[9/16] rounded-t-lg overflow-hidden bg-zinc-900">
        {status !== 'offline' && isVisible ? (
          <DeviceStream
            device={serial}
            broadcastTargets={targets}
            width={streamSize.w}
            height={streamSize.h}
            interactive={false}
          />
        ) : (
          <div className="w-full h-full flex items-center justify-center text-zinc-700">
            <span className="text-[10px]">{status === 'offline' ? t('multi.deviceCard.offline') : '…'}</span>
          </div>
        )}

        {/* Selection overlay */}
        {isSelected && (
          <div className="absolute inset-0 bg-primary/20 border-2 border-primary rounded-t-lg pointer-events-none" />
        )}
      </div>

      {/* Card footer */}
      <div className="flex items-center justify-between px-2 py-1.5 gap-1">
        <div className="flex items-center gap-1 min-w-0">
          <div className={`w-1.5 h-1.5 rounded-full flex-shrink-0 ${statusColor}`} />
          <span className="text-[9px] text-zinc-400">{isWifi ? '📶' : '🔌'}</span>
          <span className="text-[10px] text-zinc-300 truncate font-mono">{shortSerial}</span>
        </div>
        <div className="flex items-center gap-1 flex-shrink-0">
          <Tip label={t('multi.deviceCard.deviceConfig')}>
            <button
              className="text-zinc-500 hover:text-primary transition-colors p-0.5"
              onClick={(e) => { e.stopPropagation(); onOpenDetail(serial); }}
            >
              <Settings size={11} />
            </button>
          </Tip>
          {status !== 'offline' && (
            <>
              <Tip label="独立窗口控制">
                <button
                  className="text-zinc-300 hover:text-white transition-colors p-0.5"
                  onClick={(e) => { e.stopPropagation(); onOpenSolo(serial); }}
                >
                  <Monitor size={13} />
                </button>
              </Tip>
              <Tip label={isMaster ? '取消 Master' : '设为群控 Master'}>
                <button
                  className={`transition-colors p-0.5 ${isMaster ? 'text-yellow-400' : 'text-zinc-300 hover:text-yellow-400'}`}
                  onClick={(e) => { e.stopPropagation(); onSetMaster(serial); }}
                >
                  <Star size={13} fill={isMaster ? 'currentColor' : 'none'} />
                </button>
              </Tip>
            </>
          )}
          {status === 'offline' && (
            <>
              <button
                className="text-amber-400 hover:text-amber-300 transition-colors p-0.5"
                title={t('multi.deviceCard.reconnect')}
                onClick={(e) => { e.stopPropagation(); setReconnectOpen(true); }}
              >
                <RefreshCw size={12} />
              </button>
              {isWifi && (
                <button
                  className="text-zinc-500 hover:text-red-400 transition-colors p-0.5"
                  title={t('multi.deviceCard.disconnect')}
                  onClick={(e) => { e.stopPropagation(); onDisconnect?.(serial); }}
                >
                  <Trash2 size={11} />
                </button>
              )}
            </>
          )}
        </div>
      </div>
    </div>

    {reconnectOpen && (
      <ReconnectModal
        serial={serial}
        onClose={() => setReconnectOpen(false)}
        onReconnect={onReconnect}
      />
    )}
    </>
  );
}
