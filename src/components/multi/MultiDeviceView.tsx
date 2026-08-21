/**
 * `MultiDeviceView` — the primary in-app screen. Renders the top
 * toolbar, group / grid panels, bottom log console, status bar, and
 * two drawers.
 *
 * # Props
 *
 * None. All state comes from {@link useMultiDeviceContext} — see
 * `contexts/MultiDeviceContext.tsx` for what's inside. Prior to PR-5
 * this component took `multi`, `scrcpy`, `deviceConfigs`, `scriptsDir`,
 * `onScriptsDirChange`, and `apiKeyValid` as props and spread them into
 * a dozen children; consolidating them into the context is what allowed
 * that props-drilling to disappear.
 */
import React from 'react';
import MultiToolbar from './MultiToolbar';
import DeviceGroupPanel from './DeviceGroupPanel';
import DeviceGrid from './DeviceGrid';
import StatusBar from './StatusBar';
import BottomPanel from './BottomPanel';
import AddDeviceDrawer from './AddDeviceDrawer';
import DeviceDetailDrawer from './DeviceDetailDrawer';
import { useI18n } from '../../i18n';
import { useTauriClient } from '../../services/TauriClientContext';
import { useMultiDeviceContext } from '../../contexts/MultiDeviceContext';

const LS_MASTER = 'scrcpy_multi_master';

export default function MultiDeviceView() {
  const { scrcpy, multi, deviceConfigs, scriptsDir, setScriptsDir, apiKeyValid } =
    useMultiDeviceContext();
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

  return (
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
        onScriptsDirChange={setScriptsDir}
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
  );
}
