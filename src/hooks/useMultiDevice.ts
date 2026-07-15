import { useState, useEffect, useCallback } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { DeviceGroup, DeviceScreenshot, BatchOperationResult } from '../types/multiDevice';
import type { ScrcpyConfig } from './useScrcpy';

const LS_GROUPS = 'scrcpy_multi_groups';
const LS_INTERVAL = 'scrcpy_multi_poll_interval';
const LS_CONNECTED_ONLY = 'scrcpy_multi_show_connected_only';

interface UseMultiDeviceParams {
  devices: string[];
  offlineDevices: string[];
  runningDevices: string[];
  scrcpyPath: string | undefined;
}

export function useMultiDevice({ devices, offlineDevices, runningDevices, scrcpyPath }: UseMultiDeviceParams) {
  const [multiMode, setMultiMode] = useState(false);
  const [selectedDevices, setSelectedDevices] = useState<Set<string>>(new Set());
  const [deviceGroups, setDeviceGroups] = useState<DeviceGroup[]>([]);
  const [activeGroupId, setActiveGroupId] = useState<string>('all');
  const [deviceScreenshots, setDeviceScreenshots] = useState<Record<string, DeviceScreenshot>>({});
  const [screencapInterval, setScreencapInterval] = useState(3000);
  const [showConnectedOnly, setShowConnectedOnly] = useState(false);

  // ── Persistence: load ────────────────────────────────────────────────────
  useEffect(() => {
    try {
      const groups = localStorage.getItem(LS_GROUPS);
      if (groups) setDeviceGroups(JSON.parse(groups));
      const interval = localStorage.getItem(LS_INTERVAL);
      if (interval) setScreencapInterval(Number(interval));
      const connectedOnly = localStorage.getItem(LS_CONNECTED_ONLY);
      if (connectedOnly) setShowConnectedOnly(connectedOnly === 'true');
    } catch { /* ignore malformed storage */ }
  }, []);

  useEffect(() => {
    localStorage.setItem(LS_GROUPS, JSON.stringify(deviceGroups));
  }, [deviceGroups]);

  useEffect(() => {
    localStorage.setItem(LS_INTERVAL, String(screencapInterval));
  }, [screencapInterval]);

  useEffect(() => {
    localStorage.setItem(LS_CONNECTED_ONLY, String(showConnectedOnly));
  }, [showConnectedOnly]);

  // ── Device selection ─────────────────────────────────────────────────────
  const toggleDeviceSelection = useCallback((serial: string) => {
    setSelectedDevices(prev => {
      const next = new Set(prev);
      if (next.has(serial)) next.delete(serial);
      else next.add(serial);
      return next;
    });
  }, []);

  const selectAll = useCallback((serials: string[]) => {
    setSelectedDevices(new Set(serials));
  }, []);

  const clearSelection = useCallback(() => {
    setSelectedDevices(new Set());
  }, []);

  // ── Group management ─────────────────────────────────────────────────────
  const createGroup = useCallback((name: string) => {
    const group: DeviceGroup = {
      id: `group_${Date.now()}`,
      name,
      deviceSerials: [...selectedDevices],
    };
    setDeviceGroups(prev => [...prev, group]);
    setActiveGroupId(group.id);
  }, [selectedDevices]);

  const deleteGroup = useCallback((id: string) => {
    setDeviceGroups(prev => prev.filter(g => g.id !== id));
    setActiveGroupId('all');
  }, []);

  const renameGroup = useCallback((id: string, name: string) => {
    setDeviceGroups(prev => prev.map(g => g.id === id ? { ...g, name } : g));
  }, []);

  const addDevicesToGroup = useCallback((id: string, serials: string[]) => {
    setDeviceGroups(prev => prev.map(g =>
      g.id === id
        ? { ...g, deviceSerials: [...new Set([...g.deviceSerials, ...serials])] }
        : g
    ));
  }, []);

  const removeDeviceFromGroup = useCallback((id: string, serial: string) => {
    setDeviceGroups(prev => prev.map(g =>
      g.id === id
        ? { ...g, deviceSerials: g.deviceSerials.filter(s => s !== serial) }
        : g
    ));
  }, []);

  // ── Screenshot state ─────────────────────────────────────────────────────
  const updateScreenshot = useCallback((serial: string, url: string) => {
    setDeviceScreenshots(prev => {
      const old = prev[serial];
      if (old) URL.revokeObjectURL(old.url);
      return { ...prev, [serial]: { url, timestamp: Date.now() } };
    });
  }, []);

  // ── Batch operations ─────────────────────────────────────────────────────
  const batchRunScrcpy = useCallback(async (deviceList: string[], baseConfig: Partial<ScrcpyConfig>) => {
    const configs: ScrcpyConfig[] = deviceList.map(device => ({
      sessionMode: 'mirror',
      ...baseConfig,
      device,
      scrcpyPath,
    }));
    return invoke<BatchOperationResult[]>('batch_run_scrcpy', { configs });
  }, [scrcpyPath]);

  const batchStopScrcpy = useCallback(async (deviceList: string[]) => {
    return invoke<BatchOperationResult[]>('batch_stop_scrcpy', { devices: deviceList });
  }, []);

  const batchPushFile = useCallback(async (deviceList: string[], filePath: string) => {
    return invoke<BatchOperationResult[]>('batch_push_file', {
      devices: deviceList,
      filePath,
      customPath: scrcpyPath,
    });
  }, [scrcpyPath]);

  const batchInstallApk = useCallback(async (deviceList: string[], filePath: string) => {
    return invoke<BatchOperationResult[]>('batch_install_apk', {
      devices: deviceList,
      filePath,
      customPath: scrcpyPath,
    });
  }, [scrcpyPath]);

  const batchAdbCommand = useCallback(async (deviceList: string[], cmd: string) => {
    return invoke<BatchOperationResult[]>('batch_adb_command', {
      devices: deviceList,
      cmd,
      customPath: scrcpyPath,
    });
  }, [scrcpyPath]);

  const saveAllScreenshots = useCallback(async (deviceList: string[]) => {
    for (const serial of deviceList) {
      const shot = deviceScreenshots[serial];
      if (!shot) continue;
      // Trigger browser download of the blob URL
      const a = document.createElement('a');
      a.href = shot.url;
      a.download = `screenshot_${serial.replace(/[:.]/g, '_')}_${Date.now()}.png`;
      a.click();
    }
  }, [deviceScreenshots]);

  // ── Derived: filtered device list for current group/filter ───────────────
  // Include offline devices so they remain visible with a reconnect button
  const allDevicesWithOffline = [
    ...devices,
    ...offlineDevices.filter(d => !devices.includes(d)),
  ];

  const visibleDevices = (() => {
    let list = allDevicesWithOffline;
    if (activeGroupId !== 'all') {
      const group = deviceGroups.find(g => g.id === activeGroupId);
      if (group) list = list.filter(d => group.deviceSerials.includes(d));
    }
    return list;
  })();

  return {
    multiMode, setMultiMode,
    selectedDevices, toggleDeviceSelection, selectAll, clearSelection,
    deviceGroups, activeGroupId, setActiveGroupId,
    createGroup, deleteGroup, renameGroup, addDevicesToGroup, removeDeviceFromGroup,
    deviceScreenshots, updateScreenshot,
    screencapInterval, setScreencapInterval,
    showConnectedOnly, setShowConnectedOnly,
    visibleDevices,
    onlineDevices: devices,
    batchRunScrcpy, batchStopScrcpy, batchPushFile, batchInstallApk, batchAdbCommand,
    saveAllScreenshots,
    runningDevices,
    devices,
  };
}
