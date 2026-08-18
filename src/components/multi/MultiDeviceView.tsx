import React from 'react';
import { MultiDeviceContext } from '../../contexts/MultiDeviceContext';
import { useTauriClient } from '../../services/TauriClientContext';
import MultiToolbar from './MultiToolbar';
import DeviceGroupPanel from './DeviceGroupPanel';
import DeviceGrid from './DeviceGrid';
import StatusBar from './StatusBar';
import BottomPanel from './BottomPanel';
import AddDeviceDrawer from './AddDeviceDrawer';
import DeviceDetailDrawer from './DeviceDetailDrawer';
import type { useMultiDevice } from '../../hooks/useMultiDevice';
import type { useScrcpy } from '../../hooks/useScrcpy';
import type { useDeviceConfigs } from '../../hooks/useDeviceConfigs';
import { useI18n } from '../../i18n';

type MultiDeviceHook = ReturnType<typeof useMultiDevice>;
type ScrcpyHook = ReturnType<typeof useScrcpy>;
type DeviceConfigsHook = ReturnType<typeof useDeviceConfigs>;

interface MultiDeviceViewProps {
  multi: MultiDeviceHook;
  scrcpy: ScrcpyHook;
  deviceConfigs: DeviceConfigsHook;
  scriptsDir: string;
  onScriptsDirChange: (dir: string) => void;
  apiKeyValid: boolean;
}

export default function MultiDeviceView({ multi, scrcpy, deviceConfigs, scriptsDir, onScriptsDirChange, apiKeyValid }: MultiDeviceViewProps) {
  const {
    selectedDevices, toggleDeviceSelection, selectAll, clearSelection,
    deviceGroups, activeGroupId, setActiveGroupId,
    createGroup, deleteGroup, renameGroup, addDevicesToGroup, removeDeviceFromGroup,
    showConnectedOnly, setShowConnectedOnly,
    visibleDevices, devices: allDevices, onlineDevices,
    batchPushFile, batchInstallApk, batchAdbCommand,
    runningDevices,
  } = multi;

  const { getEffectiveConfig, setDeviceConfig } = deviceConfigs;
  const { t } = useI18n();
  const tauri = useTauriClient();

  const [addDeviceOpen, setAddDeviceOpen] = React.useState(false);
  const [detailSerial, setDetailSerial] = React.useState<string | null>(null);
  const LS_MASTER = 'scrcpy_multi_master';
  const [masterDevice, setMasterDevice] = React.useState<string | null>(
    () => localStorage.getItem(LS_MASTER) || null
  );

  const handleOpenSolo = React.useCallback((serial: string) => {
    tauri.openDeviceWindow(serial, [serial]).catch(console.error);
  }, [tauri]);

  const handleSetMaster = React.useCallback((serial: string) => {
    setMasterDevice(prev => {
      const next = prev === serial ? null : serial;
      if (next) localStorage.setItem(LS_MASTER, next);
      else localStorage.removeItem(LS_MASTER);
      return next;
    });
  }, []);

  const handleEnterGroupControl = React.useCallback(() => {
    if (!masterDevice) return;
    const targets = [...selectedDevices];
    if (targets.length === 0) return;
    if (!targets.includes(masterDevice)) return;
    tauri.openDeviceWindow(masterDevice, targets).catch(console.error);
  }, [selectedDevices, masterDevice, tauri]);

  const handleKillAdb = async () => {
    await tauri.killAdb(scrcpy.config.scrcpyPath).catch(console.error);
    scrcpy.refreshDevices();
  };

  const handleReconnect = React.useCallback((serial: string) => {
    scrcpy.connectDevice(serial).catch(console.error);
  }, [scrcpy.connectDevice]);

  const detailEffectiveConfig = detailSerial
    ? getEffectiveConfig(detailSerial, scrcpy.config)
    : scrcpy.config;

  const contextValue = React.useMemo(() => ({
    scrcpyPath: scrcpy.config?.scrcpyPath,
    config: scrcpy.config,
  }), [scrcpy.config]);

  return (
    <MultiDeviceContext.Provider value={contextValue}>
    <div className="flex flex-col h-full overflow-hidden">
      <MultiToolbar
        selectedCount={selectedDevices.size}
        selectedDevices={selectedDevices}
        masterDevice={masterDevice}
        runningDevices={runningDevices}
        onBatchPushFile={batchPushFile}
        onBatchInstallApk={batchInstallApk}
        onBatchAdbCommand={batchAdbCommand}
        onAddDevice={() => setAddDeviceOpen(true)}
        onKillAdb={handleKillAdb}
        onLog={(msg) => scrcpy.setLogs((prev: string[]) => [...prev.slice(-100), msg])}
        onEnterGroupControl={handleEnterGroupControl}
        apiKeyValid={apiKeyValid}
      />

      <div className="flex flex-1 overflow-hidden min-h-0">
        <DeviceGroupPanel
          devices={visibleDevices}
          allDevices={allDevices}
          runningDevices={runningDevices}
          selectedDevices={selectedDevices}
          deviceGroups={deviceGroups}
          activeGroupId={activeGroupId}
          showConnectedOnly={showConnectedOnly}
          onToggleSelect={toggleDeviceSelection}
          onSelectAll={selectAll}
          onClearSelection={clearSelection}
          onSetActiveGroup={setActiveGroupId}
          onCreateGroup={createGroup}
          onDeleteGroup={deleteGroup}
          onRenameGroup={renameGroup}
          onToggleConnectedOnly={() => setShowConnectedOnly(v => !v)}
          onAddToGroup={(groupId, serial) => addDevicesToGroup(groupId, [serial])}
          onRemoveFromGroup={removeDeviceFromGroup}
        />

        <DeviceGrid
          devices={visibleDevices}
          onlineDevices={onlineDevices}
          runningDevices={runningDevices}
          selectedDevices={selectedDevices}
          masterDevice={masterDevice}
          onToggleSelect={toggleDeviceSelection}
          onOpenSolo={handleOpenSolo}
          onSetMaster={handleSetMaster}
          onOpenDetail={setDetailSerial}
          onReconnect={handleReconnect}
          onDisconnect={(serial) => scrcpy.disconnectDevice(serial)}
          emptyMessage={activeGroupId !== 'all' ? t('multi.deviceGrid.noDevicesInGroup') : undefined}
        />
      </div>

      <BottomPanel
        selectedDevices={selectedDevices}
        onlineDevices={onlineDevices}
        scriptsDir={scriptsDir}
        onScriptsDirChange={onScriptsDirChange}
        logs={scrcpy.logs}
        onClearLogs={scrcpy.clearLogs}
        onAddLog={(msg) => scrcpy.setLogs((prev: string[]) => [...prev.slice(-100), msg])}
        onRunCommand={scrcpy.runTerminalCommand}
        apiKeyValid={apiKeyValid}
      />

      <StatusBar
        totalDevices={scrcpy.devices.length}
        connectedDevices={scrcpy.devices.length}
        selectedDevices={selectedDevices.size}
      />

      <AddDeviceDrawer
        isOpen={addDeviceOpen}
        onClose={() => setAddDeviceOpen(false)}
        devices={scrcpy.devices}
        runningDevices={runningDevices}
        isRefreshing={scrcpy.isRefreshing}
        onRefresh={() => scrcpy.refreshDevices()}
        onConnect={scrcpy.connectDevice}
        onPair={scrcpy.pairDevice}
        isAutoConnect={scrcpy.isAutoConnect}
        onToggleAuto={scrcpy.toggleAutoConnect}
        historyDevices={scrcpy.historyDevices}
        onClearHistory={scrcpy.clearHistory}
      />

      <DeviceDetailDrawer
        serial={detailSerial}
        onClose={() => setDetailSerial(null)}
        effectiveConfig={detailEffectiveConfig}
        onConfigChange={(partial) => {
          if (detailSerial) setDeviceConfig(detailSerial, partial);
        }}
      />
    </div>
    </MultiDeviceContext.Provider>
  );
}
