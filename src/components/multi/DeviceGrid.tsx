import { memo } from 'react';
import DeviceCard from './DeviceCard';
import type { DeviceStatus } from '../../types/multiDevice';
import { useI18n } from '../../i18n';

interface DeviceGridProps {
  devices: string[];
  onlineDevices: string[];
  runningDevices: string[];
  selectedDevices: Set<string>;
  masterDevice: string | null;
  onToggleSelect: (serial: string) => void;
  onOpenSolo: (serial: string) => void;
  onSetMaster: (serial: string) => void;
  onOpenDetail: (serial: string) => void;
  onReconnect: (serial: string) => void;
  onDisconnect?: (serial: string) => void;
  emptyMessage?: string;
}

const DeviceGrid = memo(function DeviceGrid({
  devices,
  onlineDevices,
  runningDevices,
  selectedDevices,
  masterDevice,
  onToggleSelect,
  onOpenSolo,
  onSetMaster,
  onOpenDetail,
  onReconnect,
  onDisconnect,
  emptyMessage,
}: DeviceGridProps) {
  const { t } = useI18n();
  if (devices.length === 0) {
    return (
      // data-testid literal ("device-grid-empty") mirrors
      // e2e/helpers/testids.ts::testIds.deviceGridEmpty. Distinguishes
      // "zero devices loaded" from "grid not yet mounted" — the main
      // `device-grid` div is absent on this branch, so e2e specs
      // asserting on the empty state need this marker.
      <div data-testid="device-grid-empty" className="flex-1 flex items-center justify-center text-zinc-500 text-sm">
        {emptyMessage ?? t('multi.deviceGrid.noDevices')}
      </div>
    );
  }

  return (
    <div className="flex-1 overflow-y-auto p-3" data-testid="device-grid">
      <div className="grid gap-3" style={{ gridTemplateColumns: 'repeat(auto-fill, minmax(130px, 1fr))' }}>
        {devices.map((serial) => {
          const status: DeviceStatus =
            !onlineDevices.includes(serial) ? 'offline' :
            runningDevices.includes(serial) ? 'mirroring' : 'idle';
          return (
            <DeviceCard
              key={serial}
              serial={serial}
              status={status}
              isSelected={selectedDevices.has(serial)}
              isMaster={masterDevice === serial}
              onToggleSelect={onToggleSelect}
              onOpenSolo={onOpenSolo}
              onSetMaster={onSetMaster}
              onOpenDetail={onOpenDetail}
              onReconnect={onReconnect}
              onDisconnect={onDisconnect}
            />
          );
        })}
      </div>
    </div>
  );
});

export default DeviceGrid;
