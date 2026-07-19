import React from 'react';
import DeviceCard from './DeviceCard';
import type { DeviceStatus, DeviceScreenshot } from '../../types/multiDevice';
import { useI18n } from '../../i18n';

interface DeviceGridProps {
  devices: string[];
  onlineDevices: string[];
  runningDevices: string[];
  selectedDevices: Set<string>;
  deviceScreenshots: Record<string, DeviceScreenshot>;
  onToggleSelect: (serial: string) => void;
  onScreenshotUpdate: (serial: string, url: string) => void;
  onOpenWindow: (serial: string) => void;
  onStop: (serial: string) => void;
  onOpenDetail: (serial: string) => void;
  onReconnect: (serial: string) => void;
  onDisconnect?: (serial: string) => void;
}

export default function DeviceGrid({
  devices,
  onlineDevices,
  runningDevices,
  selectedDevices,
  deviceScreenshots,
  onToggleSelect,
  onScreenshotUpdate,
  onOpenWindow,
  onStop,
  onOpenDetail,
  onReconnect,
  onDisconnect,
}: DeviceGridProps) {
  const { t } = useI18n();
  if (devices.length === 0) {
    return (
      <div className="flex-1 flex items-center justify-center text-zinc-500 text-sm">
        {t('multi.deviceGrid.noDevices')}
      </div>
    );
  }

  return (
    <div className="flex-1 overflow-y-auto p-3">
      <div className="grid gap-3" style={{ gridTemplateColumns: 'repeat(auto-fill, minmax(130px, 1fr))' }}>
        {devices.map((serial, index) => {
          const status: DeviceStatus =
            !onlineDevices.includes(serial) ? 'offline' :
            runningDevices.includes(serial) ? 'mirroring' : 'idle';
          return (
            <DeviceCard
              key={serial}
              serial={serial}
              index={index}
              status={status}
              screenshot={deviceScreenshots[serial]}
              isSelected={selectedDevices.has(serial)}
              onToggleSelect={onToggleSelect}
              onScreenshotUpdate={onScreenshotUpdate}
              onOpenWindow={onOpenWindow}
              onStop={onStop}
              onOpenDetail={onOpenDetail}
              onReconnect={onReconnect}
              onDisconnect={onDisconnect}
            />
          );
        })}
      </div>
    </div>
  );
}
