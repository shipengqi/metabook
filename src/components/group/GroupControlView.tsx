import React from 'react';
import { invoke } from '@tauri-apps/api/core';
import { Crown, X } from 'lucide-react';
import MasterCanvas from './MasterCanvas';
import DeviceCard from '../multi/DeviceCard';
import { MultiDeviceContext } from '../../contexts/MultiDeviceContext';
import type { DeviceStatus } from '../../types/multiDevice';

interface Props {
  selectedDevices: Set<string>;
  runningDevices: string[];
  onlineDevices: string[];
  deviceScreenshots: Record<string, { url: string; timestamp: number }>;
  onScreenshotUpdate: (serial: string, url: string) => void;
  screencapInterval: number;
  scrcpyPath?: string;
  onExit: () => void;
}

export default function GroupControlView({
  selectedDevices,
  runningDevices,
  onlineDevices,
  deviceScreenshots,
  onScreenshotUpdate,
  screencapInterval,
  scrcpyPath,
  onExit,
}: Props) {
  const devices = [...selectedDevices];

  // Auto-select first running device as master
  const initialMaster = devices.find(d => runningDevices.includes(d)) ?? devices[0];
  const [masterDevice, setMasterDevice] = React.useState<string>(initialMaster);
  const [streamSize, setStreamSize] = React.useState<{ w: number; h: number }>({ w: 0, h: 0 });

  const followerDevices = devices.filter(d => d !== masterDevice);

  // Start video stream whenever master changes
  React.useEffect(() => {
    if (!masterDevice) return;
    let cancelled = false;
    invoke<[number, number]>('start_mirror_stream', { device: masterDevice })
      .then(([w, h]) => {
        if (!cancelled) setStreamSize({ w, h });
      })
      .catch(e => console.error('[GroupControl] start_mirror_stream error', e));
    return () => {
      cancelled = true;
      invoke('stop_mirror_stream', { device: masterDevice }).catch(console.error);
    };
  }, [masterDevice]);

  // Ensure follower devices have control sockets (they may not be running scrcpy)
  React.useEffect(() => {
    for (const d of followerDevices) {
      invoke('connect_control', { device: d }).catch(() => {
        // Silently ignore — connect_control starts server if needed
      });
    }
  }, [followerDevices.join(',')]);

  const handleSetMaster = (serial: string) => {
    if (serial === masterDevice) return;
    setStreamSize({ w: 0, h: 0 });
    setMasterDevice(serial);
  };

  const getStatus = (serial: string): DeviceStatus => {
    if (!onlineDevices.includes(serial)) return 'offline';
    if (runningDevices.includes(serial)) return 'mirroring';
    return 'idle';
  };

  const contextValue = React.useMemo(() => ({ screencapInterval, scrcpyPath }), [screencapInterval, scrcpyPath]);

  return (
    <MultiDeviceContext.Provider value={contextValue}>
      <div className="flex flex-1 overflow-hidden min-h-0">
        {/* Left: Master canvas (60%) */}
        <div className="flex flex-col" style={{ width: '60%', minWidth: 0 }}>
          <div className="flex items-center gap-2 px-3 py-2 border-b border-zinc-700 bg-zinc-900">
            <Crown size={13} className="text-yellow-400" />
            <span className="text-xs text-zinc-300 font-medium">{masterDevice}</span>
            <span className="text-[10px] text-zinc-500 ml-1">Master</span>
            <div className="flex-1" />
            <button
              onClick={onExit}
              className="flex items-center gap-1.5 text-[11px] text-zinc-400 hover:text-zinc-200 border border-zinc-700 hover:border-zinc-500 px-2 py-0.5 rounded transition-colors"
            >
              <X size={11} />
              退出群控
            </button>
          </div>
          <div className="flex-1 overflow-hidden">
            <MasterCanvas
              masterDevice={masterDevice}
              followerDevices={followerDevices}
              width={streamSize.w}
              height={streamSize.h}
            />
          </div>
        </div>

        {/* Right: Follower cards (40%) */}
        <div className="flex flex-col border-l border-zinc-700 overflow-y-auto" style={{ width: '40%', minWidth: 0 }}>
          <div className="px-3 py-2 border-b border-zinc-700 bg-zinc-900">
            <span className="text-[11px] text-zinc-500">
              Followers <span className="text-zinc-300 font-semibold">{followerDevices.length}</span> 台
            </span>
          </div>
          <div className="flex-1 p-2 grid grid-cols-2 gap-2 auto-rows-max">
            {devices.map((serial, index) => (
              <div key={serial} className="relative">
                {/* Crown toggle button */}
                <button
                  onClick={() => handleSetMaster(serial)}
                  className={`absolute top-1.5 right-1.5 z-10 p-1 rounded transition-colors ${
                    serial === masterDevice
                      ? 'text-yellow-400 bg-yellow-400/10 border border-yellow-500/40'
                      : 'text-zinc-500 bg-zinc-800/80 border border-zinc-600/40 hover:text-yellow-300 hover:border-yellow-500/40'
                  }`}
                  title={serial === masterDevice ? 'Master 设备' : '设为 Master'}
                >
                  <Crown size={11} />
                </button>
                <DeviceCard
                  serial={serial}
                  index={index}
                  status={getStatus(serial)}
                  screenshot={deviceScreenshots[serial]}
                  isSelected={false}
                  onToggleSelect={() => {}}
                  onScreenshotUpdate={onScreenshotUpdate}
                  onOpenWindow={() => {}}
                  onStop={() => {}}
                  onOpenDetail={() => {}}
                />
              </div>
            ))}
          </div>
        </div>
      </div>
    </MultiDeviceContext.Provider>
  );
}
