import React from 'react';
import { Monitor, Square, Settings, RefreshCw, Wifi, Trash2 } from 'lucide-react';
import type { DeviceStatus } from '../../types/multiDevice';
import { acquireScreencapSlot } from '../../utils/screencapQueue';
import { useMultiDeviceContext } from '../../contexts/MultiDeviceContext';
import { invoke } from '@tauri-apps/api/core';
import { useI18n } from '../../i18n';

interface DeviceCardProps {
  serial: string;
  index: number;
  status: DeviceStatus;
  screenshot: { url: string; timestamp: number } | undefined;
  isSelected: boolean;
  onToggleSelect: (serial: string) => void;
  onScreenshotUpdate: (serial: string, url: string) => void;
  onOpenWindow: (serial: string) => void;
  onStop: (serial: string) => void;
  onOpenDetail: (serial: string) => void;
  onReconnect?: (serial: string) => void;
  onDisconnect?: (serial: string) => void;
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
  index,
  status,
  screenshot,
  isSelected,
  onToggleSelect,
  onScreenshotUpdate,
  onOpenWindow,
  onStop,
  onOpenDetail,
  onReconnect,
  onDisconnect,
}: DeviceCardProps) {
  const { screencapInterval, scrcpyPath } = useMultiDeviceContext();
  const { t } = useI18n();
  const cardRef = React.useRef<HTMLDivElement>(null);
  const [isVisible, setIsVisible] = React.useState(false);
  const prevUrlRef = React.useRef<string | null>(null);
  const [reconnectOpen, setReconnectOpen] = React.useState(false);

  // Intersection Observer — only poll visible cards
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

  // Screencap polling loop
  React.useEffect(() => {
    if (!isVisible || status === 'offline') return;

    let cancelled = false;
    let timeoutId: ReturnType<typeof setTimeout>;

    const poll = async () => {
      if (cancelled) return;
      const release = await acquireScreencapSlot();
      try {
        const bytes = await invoke<number[]>('screencap_device', {
          device: serial,
          customPath: scrcpyPath,
        });
        if (!cancelled && bytes.length > 100) {
          const blob = new Blob([new Uint8Array(bytes)], { type: 'image/png' });
          const url = URL.createObjectURL(blob);
          if (prevUrlRef.current) URL.revokeObjectURL(prevUrlRef.current);
          prevUrlRef.current = url;
          onScreenshotUpdate(serial, url);
        }
      } catch {
        // Device offline or locked — silently skip
      } finally {
        release();
      }
      if (!cancelled) {
        timeoutId = setTimeout(poll, screencapInterval);
      }
    };

    poll();
    return () => {
      cancelled = true;
      clearTimeout(timeoutId);
    };
  }, [isVisible, serial, screencapInterval, scrcpyPath, status]);

  // Revoke blob URL on unmount
  React.useEffect(() => {
    return () => {
      if (prevUrlRef.current) URL.revokeObjectURL(prevUrlRef.current);
    };
  }, []);

  const statusColor =
    status === 'mirroring' ? 'bg-green-500' :
    status === 'idle' ? 'bg-zinc-500' :
    'bg-red-500';

  const statusLabel =
    status === 'mirroring' ? t('multi.deviceCard.mirroring') :
    status === 'idle' ? t('multi.deviceCard.idle') :
    t('multi.deviceCard.offline');

  const shortSerial = serial.length > 14 ? serial.slice(0, 12) + '…' : serial;
  const isWifi = serial.includes(':') || serial.includes('.');

  return (
    <>
    <div
      ref={cardRef}
      className={`relative flex flex-col rounded-lg border transition-all cursor-pointer select-none
        ${isSelected
          ? 'border-primary bg-primary/5'
          : 'border-zinc-700 bg-zinc-900 hover:border-zinc-500'
        }`}
      onClick={() => onToggleSelect(serial)}
    >
      {/* Screenshot area */}
      <div className="relative w-full aspect-[9/16] rounded-t-lg overflow-hidden bg-zinc-800">
        {screenshot ? (
          <img
            src={screenshot.url}
            alt={serial}
            className="w-full h-full object-cover"
            draggable={false}
          />
        ) : (
          <div className="w-full h-full flex items-center justify-center text-zinc-600">
            <Monitor size={28} />
          </div>
        )}

        {/* Index badge */}
        <div className="absolute top-1 left-1 bg-black/70 text-white text-[10px] font-bold px-1.5 py-0.5 rounded">
          {index + 1}
        </div>

        {/* Status badge */}
        <div className="absolute top-1 right-1 flex items-center gap-1 bg-black/70 px-1.5 py-0.5 rounded">
          <div className={`w-1.5 h-1.5 rounded-full ${statusColor}`} />
          <span className="text-[9px] text-white">{statusLabel}</span>
        </div>

        {/* Selection overlay */}
        {isSelected && (
          <div className="absolute inset-0 bg-primary/20 border-2 border-primary rounded-t-lg pointer-events-none" />
        )}
      </div>

      {/* Card footer */}
      <div className="flex items-center justify-between px-2 py-1.5 gap-1">
        <div className="flex items-center gap-1 min-w-0">
          <span className="text-[9px] text-zinc-400">{isWifi ? '📶' : '🔌'}</span>
          <span className="text-[10px] text-zinc-300 truncate font-mono">{shortSerial}</span>
        </div>
        <div className="flex items-center gap-1 flex-shrink-0">
          <button
            className="text-zinc-500 hover:text-primary transition-colors p-0.5"
            title={t('multi.deviceCard.deviceConfig')}
            onClick={(e) => { e.stopPropagation(); onOpenDetail(serial); }}
          >
            <Settings size={11} />
          </button>
          {status === 'offline' ? (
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
          ) : status === 'mirroring' ? (
            <button
              className="text-red-400 hover:text-red-300 transition-colors p-0.5"
              title={t('multi.deviceCard.stopMirroring')}
              onClick={(e) => { e.stopPropagation(); onStop(serial); }}
            >
              <Square size={12} fill="currentColor" />
            </button>
          ) : (
            <button
              className="text-zinc-400 hover:text-white transition-colors p-0.5"
              title={t('multi.deviceCard.openWindow')}
              onClick={(e) => { e.stopPropagation(); onOpenWindow(serial); }}
            >
              <Monitor size={12} />
            </button>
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
