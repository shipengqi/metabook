import { useState, useEffect, useCallback } from 'react';
import { invoke } from '@tauri-apps/api/core';
import type { DeviceGroup, BatchOperationResult } from '../types/multiDevice';

const LS_GROUPS = 'scrcpy_multi_groups';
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
  const [deviceGroups, setDeviceGroups] = useState<DeviceGroup[]>(() => {
    try {
      const saved = localStorage.getItem(LS_GROUPS);
      if (saved) return JSON.parse(saved);
    } catch { /* ignore malformed storage */ }
    return [];
  });
  const [activeGroupId, setActiveGroupId] = useState<string>('all');
  const [showConnectedOnly, setShowConnectedOnly] = useState<boolean>(() => {
    return localStorage.getItem(LS_CONNECTED_ONLY) === 'true';
  });

  useEffect(() => {
    localStorage.setItem(LS_GROUPS, JSON.stringify(deviceGroups));
  }, [deviceGroups]);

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
      deviceSerials: [],
    };
    setDeviceGroups(prev => [...prev, group]);
    setActiveGroupId(group.id);
  }, []);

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

  // ── Batch operations ─────────────────────────────────────────────────────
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

  // ── Derived: filtered device list for current group/filter ───────────────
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
    showConnectedOnly, setShowConnectedOnly,
    visibleDevices,
    onlineDevices: devices,
    batchPushFile, batchInstallApk, batchAdbCommand,
    runningDevices,
    devices,
  };
}
