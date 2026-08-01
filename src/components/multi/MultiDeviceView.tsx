import React from 'react';
import { invoke } from '@tauri-apps/api/core';
import { MultiDeviceContext } from '../../contexts/MultiDeviceContext';
import MultiToolbar from './MultiToolbar';
import DeviceGroupPanel from './DeviceGroupPanel';
import DeviceGrid from './DeviceGrid';
import StatusBar from './StatusBar';
import BottomPanel from './BottomPanel';
import AddDeviceDrawer from './AddDeviceDrawer';
import DeviceDetailDrawer from './DeviceDetailDrawer';
import GroupControlView from '../group/GroupControlView';
import type { useMultiDevice } from '../../hooks/useMultiDevice';
import type { useScrcpy } from '../../hooks/useScrcpy';
import type { useDeviceConfigs } from '../../hooks/useDeviceConfigs';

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
    deviceScreenshots, updateScreenshot,
    screencapInterval, setScreencapInterval,
    showConnectedOnly, setShowConnectedOnly,
    visibleDevices, devices: allDevices, onlineDevices,
    batchRunScrcpy, batchStopScrcpy, batchPushFile, batchInstallApk, batchAdbCommand,
    saveAllScreenshots,
    runningDevices,
  } = multi;

  const { getEffectiveConfig, setDeviceConfig } = deviceConfigs;

  const [addDeviceOpen, setAddDeviceOpen] = React.useState(false);
  const [detailSerial, setDetailSerial] = React.useState<string | null>(null);
  const [groupControlActive, setGroupControlActive] = React.useState(false);

  const handleOpenWindow = React.useCallback((serial: string) => {
    const cfg = getEffectiveConfig(serial, scrcpy.config);
    invoke('run_scrcpy', { config: cfg }).catch(console.error);
  }, [getEffectiveConfig, scrcpy.config]);

  const handleStop = React.useCallback((serial: string) => {
    invoke('stop_scrcpy', { device: serial }).catch(console.error);
  }, []);

  const handleKillAdb = async () => {
    await invoke('kill_adb', { customPath: scrcpy.config.scrcpyPath }).catch(console.error);
    scrcpy.refreshDevices();
  };

  const handleReconnect = React.useCallback((serial: string) => {
    scrcpy.connectDevice(serial).catch(console.error);
  }, [scrcpy.connectDevice]);

  const contextValue = React.useMemo(() => ({
    screencapInterval,
    scrcpyPath: scrcpy.config?.scrcpyPath,
  }), [screencapInterval, scrcpy.config?.scrcpyPath]);

  const detailEffectiveConfig = detailSerial
    ? getEffectiveConfig(detailSerial, scrcpy.config)
    : scrcpy.config;

  return (
    <MultiDeviceContext.Provider value={contextValue}>
      <div className="flex flex-col h-full overflow-hidden">
        <MultiToolbar
          selectedCount={selectedDevices.size}
          selectedDevices={selectedDevices}
          runningDevices={runningDevices}
          screencapInterval={screencapInterval}
          onBatchStart={(devices) => batchRunScrcpy(devices, scrcpy.config)}
          onBatchStop={(devices) => batchStopScrcpy(devices)}
          onBatchPushFile={batchPushFile}
          onBatchInstallApk={batchInstallApk}
          onBatchAdbCommand={batchAdbCommand}
          onSaveScreenshots={saveAllScreenshots}
          onSetInterval={setScreencapInterval}
          onAddDevice={() => setAddDeviceOpen(true)}
          onKillAdb={handleKillAdb}
          onLog={(msg) => scrcpy.setLogs((prev: string[]) => [...prev.slice(-100), msg])}
          onEnterGroupControl={() => setGroupControlActive(true)}
          apiKeyValid={apiKeyValid}
        />

        {groupControlActive ? (
          <GroupControlView
            selectedDevices={selectedDevices}
            runningDevices={runningDevices}
            onlineDevices={onlineDevices}
            deviceScreenshots={deviceScreenshots}
            onScreenshotUpdate={updateScreenshot}
            screencapInterval={screencapInterval}
            scrcpyPath={scrcpy.config?.scrcpyPath}
            onExit={() => setGroupControlActive(false)}
          />
        ) : (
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
              deviceScreenshots={deviceScreenshots}
              onToggleSelect={toggleDeviceSelection}
              onScreenshotUpdate={updateScreenshot}
              onOpenWindow={handleOpenWindow}
              onStop={handleStop}
              onOpenDetail={setDetailSerial}
              onReconnect={handleReconnect}
              onDisconnect={(serial) => scrcpy.disconnectDevice(serial)}
            />
          </div>
        )}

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
          mirroringDevices={runningDevices.length}
          selectedDevices={selectedDevices.size}
        />
      </div>

      {/* Add Device Drawer */}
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

      {/* Device Detail Drawer */}
      <DeviceDetailDrawer
        serial={detailSerial}
        onClose={() => setDetailSerial(null)}
        effectiveConfig={detailEffectiveConfig}
        onConfigChange={(partial) => {
          if (detailSerial) setDeviceConfig(detailSerial, partial);
        }}
        isRunning={detailSerial ? runningDevices.includes(detailSerial) : false}
        detectedCameras={scrcpy.detectedCameras}
        renderDriverSupport={scrcpy.renderDriverSupport}
        onListOptions={(arg) => {
          if (detailSerial) scrcpy.listScrcpyOptions(detailSerial, arg);
        }}
      />
    </MultiDeviceContext.Provider>
  );
}
