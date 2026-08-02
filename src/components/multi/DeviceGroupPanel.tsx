import React from 'react';
import { Plus, UserPlus, UserMinus, ChevronRight, Pencil, Trash2 } from 'lucide-react';
import type { DeviceGroup } from '../../types/multiDevice';
import { useI18n } from '../../i18n';
import ThemedModal from '../ThemedModal';
import GroupNameModal from './GroupNameModal';

interface DeviceGroupPanelProps {
  devices: string[];
  runningDevices: string[];
  selectedDevices: Set<string>;
  deviceGroups: DeviceGroup[];
  activeGroupId: string;
  showConnectedOnly: boolean;
  onToggleSelect: (serial: string) => void;
  onSelectAll: (serials: string[]) => void;
  onClearSelection: () => void;
  onSetActiveGroup: (id: string) => void;
  onCreateGroup: (name: string) => void;
  onDeleteGroup: (id: string) => void;
  onRenameGroup: (id: string, name: string) => void;
  onToggleConnectedOnly: () => void;
  onAddToGroup: (groupId: string, serial: string) => void;
  onRemoveFromGroup: (groupId: string, serial: string) => void;
  allDevices: string[];
}

export default function DeviceGroupPanel({
  devices,
  runningDevices,
  selectedDevices,
  deviceGroups,
  activeGroupId,
  showConnectedOnly,
  onToggleSelect,
  onSelectAll,
  onClearSelection,
  onSetActiveGroup,
  onCreateGroup,
  onDeleteGroup,
  onRenameGroup,
  onToggleConnectedOnly,
  onAddToGroup,
  onRemoveFromGroup,
  allDevices,
}: DeviceGroupPanelProps) {
  const { t } = useI18n();

  const [groupNameModal, setGroupNameModal] = React.useState<{
    mode: 'create' | 'rename';
    groupId?: string;
    initialName: string;
  } | null>(null);

  const [confirmDeleteModal, setConfirmDeleteModal] = React.useState<{
    groupId: string;
    groupName: string;
  } | null>(null);

  const [confirmRemoveModal, setConfirmRemoveModal] = React.useState<{
    groupId: string;
    groupName: string;
    serial: string;
  } | null>(null);

  const [confirmAddModal, setConfirmAddModal] = React.useState<{
    groupId: string;
    groupName: string;
    serial: string;
  } | null>(null);

  const [confirmBatchAddModal, setConfirmBatchAddModal] = React.useState<{
    groupId: string;
    groupName: string;
    serials: string[];
  } | null>(null);

  const [expandedGroups, setExpandedGroups] = React.useState<Set<string>>(new Set());

  const activeGroup = deviceGroups.find(g => g.id === activeGroupId) ?? null;
  // displayDevices: all devices in group view (so user can see/add unassigned ones)
  const displayDevices = activeGroup ? allDevices : devices;
  // selectableDevices: only group members (what "select all" and batch ops target)
  const selectableDevices = devices;

  const allSelected = selectableDevices.length > 0 && selectableDevices.every(d => selectedDevices.has(d));

  const handleSelectAll = () => {
    if (allSelected) onClearSelection();
    else onSelectAll(selectableDevices);
  };

  const toggleExpand = (id: string) => {
    setExpandedGroups(prev => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const handleGroupNameSave = (name: string) => {
    if (!groupNameModal) return;
    if (groupNameModal.mode === 'create') {
      onCreateGroup(name);
    } else if (groupNameModal.groupId) {
      onRenameGroup(groupNameModal.groupId, name);
    }
  };

  const handleDeleteConfirm = () => {
    if (!confirmDeleteModal) return;
    onDeleteGroup(confirmDeleteModal.groupId);
    setExpandedGroups(prev => {
      const next = new Set(prev);
      next.delete(confirmDeleteModal.groupId);
      return next;
    });
    setConfirmDeleteModal(null);
  };

  const handleRemoveConfirm = () => {
    if (!confirmRemoveModal) return;
    onRemoveFromGroup(confirmRemoveModal.groupId, confirmRemoveModal.serial);
    setConfirmRemoveModal(null);
  };

  const handleAddConfirm = () => {
    if (!confirmAddModal) return;
    onAddToGroup(confirmAddModal.groupId, confirmAddModal.serial);
    setConfirmAddModal(null);
  };

  const handleBatchAddConfirm = () => {
    if (!confirmBatchAddModal) return;
    confirmBatchAddModal.serials.forEach(serial => onAddToGroup(confirmBatchAddModal.groupId, serial));
    setConfirmBatchAddModal(null);
  };

  const stagedForAdd = activeGroup
    ? [...selectedDevices].filter(s => !activeGroup.deviceSerials.includes(s))
    : [];

  return (
    <div className="w-56 flex-shrink-0 flex flex-col border-r border-zinc-700 glass overflow-hidden">
      {/* Header */}
      <div className="px-3 py-2 border-b border-zinc-700">
        <div className="text-xs font-semibold text-zinc-400 uppercase tracking-wider mb-2">
          {t('multi.deviceGroupPanel.groupManagement')}
        </div>

        <label className="flex items-center gap-2 cursor-pointer group mb-2">
          <div
            className={`w-3.5 h-3.5 rounded border flex items-center justify-center transition-colors ${showConnectedOnly ? 'bg-primary border-primary' : 'border-zinc-600 group-hover:border-zinc-400'}`}
            onClick={onToggleConnectedOnly}
          >
            {showConnectedOnly && <div className="w-1.5 h-1.5 bg-white rounded-[1px]" />}
          </div>
          <span className="text-[11px] text-zinc-400">{t('multi.deviceGroupPanel.showConnectedOnly')}</span>
        </label>

        <label className="flex items-center gap-2 cursor-pointer group">
          <div
            className={`w-3.5 h-3.5 rounded border flex items-center justify-center transition-colors ${allSelected ? 'bg-primary border-primary' : 'border-zinc-600 group-hover:border-zinc-400'}`}
            onClick={handleSelectAll}
          >
            {allSelected && <div className="w-1.5 h-1.5 bg-white rounded-[1px]" />}
          </div>
          <span className="text-[11px] text-zinc-400">
            {t('multi.deviceGroupPanel.selectAll')} ({selectedDevices.size}/{selectableDevices.length})
          </span>
        </label>
      </div>

      {/* Group tree — capped height, own scroll */}
      <div className="max-h-[40%] overflow-y-auto flex-shrink-0">
        <div className="px-2 py-2 border-b border-zinc-700">
          {/* "All" row */}
          <button
            className={`w-full text-left px-2 py-1 rounded text-[11px] transition-colors mb-0.5 ${activeGroupId === 'all' ? 'bg-primary text-on-primary' : 'text-zinc-400 hover:bg-zinc-700/50 hover:text-zinc-200'}`}
            onClick={() => onSetActiveGroup('all')}
          >
            {t('multi.deviceGroupPanel.all')}
          </button>

          {/* Custom groups */}
          {deviceGroups.map(group => {
            const isExpanded = expandedGroups.has(group.id);
            const isActive = activeGroupId === group.id;
            const groupSelected = group.deviceSerials.length > 0 && group.deviceSerials.every(s => selectedDevices.has(s));
            const groupPartial = !groupSelected && group.deviceSerials.some(s => selectedDevices.has(s));
            return (
              <div key={group.id}>
                {/* Group header row */}
                <div className={`flex items-center gap-0.5 rounded transition-colors group/row mb-0.5 ${isActive ? 'bg-primary/20' : 'hover:bg-zinc-700/50'}`}>
                  <button
                    className="p-1 text-zinc-500 hover:text-zinc-300 flex-shrink-0 transition-colors"
                    onClick={() => toggleExpand(group.id)}
                  >
                    <ChevronRight
                      size={10}
                      className={`transition-transform duration-150 ${isExpanded ? 'rotate-90' : ''}`}
                    />
                  </button>
                  {/* Per-group select-all checkbox */}
                  <div
                    className={`w-3 h-3 rounded border flex items-center justify-center flex-shrink-0 transition-colors cursor-pointer ${groupSelected ? 'bg-primary border-primary' : groupPartial ? 'bg-primary/40 border-primary/60' : 'border-zinc-600 hover:border-zinc-400'}`}
                    onClick={() => {
                      if (groupSelected) {
                        group.deviceSerials.forEach(s => selectedDevices.has(s) && onToggleSelect(s));
                      } else {
                        onSelectAll([...new Set([...selectedDevices, ...group.deviceSerials])]);
                      }
                    }}
                  >
                    {(groupSelected || groupPartial) && <div className="w-1 h-1 bg-white rounded-[1px]" />}
                  </div>
                  <button
                    className={`flex-1 text-left py-1 text-[11px] truncate transition-colors ${isActive ? 'text-primary' : 'text-zinc-400 hover:text-zinc-200'}`}
                    onClick={() => onSetActiveGroup(group.id)}
                  >
                    {group.name}
                    <span className="ml-1 text-[9px] text-zinc-600">{group.deviceSerials.filter(s => allDevices.includes(s)).length}</span>
                  </button>
                  {/* Hover-reveal action icons */}
                  <div className="flex items-center gap-0.5 pr-1 opacity-0 group-hover/row:opacity-100 transition-opacity flex-shrink-0">
                    <button
                      className="p-0.5 text-zinc-500 hover:text-zinc-200 transition-colors"
                      title={t('multi.deviceGroupPanel.renameGroup')}
                      onClick={() => setGroupNameModal({ mode: 'rename', groupId: group.id, initialName: group.name })}
                    >
                      <Pencil size={9} />
                    </button>
                    <button
                      className="p-0.5 text-zinc-500 hover:text-red-400 transition-colors"
                      title={t('multi.deviceGroupPanel.deleteGroup')}
                      onClick={() => setConfirmDeleteModal({ groupId: group.id, groupName: group.name })}
                    >
                      <Trash2 size={9} />
                    </button>
                  </div>
                </div>

                {/* Expanded device sub-list */}
                {isExpanded && (
                  <div className="ml-4 border-l border-zinc-700/50 pl-2 mb-1">
                    {group.deviceSerials.filter(s => allDevices.includes(s)).length === 0 ? (
                      <div className="text-[10px] text-zinc-600 px-1 py-1">
                        {t('multi.deviceGroupPanel.noDevices')}
                      </div>
                    ) : (
                      group.deviceSerials.filter(s => allDevices.includes(s)).map(serial => {
                        const short = serial.length > 14 ? serial.slice(0, 12) + '…' : serial;
                        const isSelected = selectedDevices.has(serial);
                        return (
                          <div key={serial} className="flex items-center gap-1 py-0.5 group/dev">
                            <div
                              className={`w-3 h-3 rounded border flex items-center justify-center flex-shrink-0 transition-colors cursor-pointer ${isSelected ? 'bg-primary border-primary' : 'border-zinc-600 group-hover/dev:border-zinc-400'}`}
                              onClick={() => onToggleSelect(serial)}
                            >
                              {isSelected && <div className="w-1 h-1 bg-white rounded-[1px]" />}
                            </div>
                            <span className="text-[10px] font-mono text-zinc-400 flex-1 truncate">{short}</span>
                            <button
                              className="text-zinc-600 hover:text-red-400 transition-colors flex-shrink-0 opacity-0 group-hover/dev:opacity-100"
                              title={t('multi.deviceGroupPanel.removeFromGroup')}
                              onClick={() => setConfirmRemoveModal({ groupId: group.id, groupName: group.name, serial })}
                            >
                              <UserMinus size={9} />
                            </button>
                          </div>
                        );
                      })
                    )}
                  </div>
                )}
              </div>
            );
          })}

          {deviceGroups.length === 0 && (
            <div className="text-[11px] text-zinc-600 text-center py-2">
              {t('multi.deviceGroupPanel.noGroupsYet')}
            </div>
          )}

          {/* New group button */}
          <button
            className="flex items-center gap-1 text-[11px] text-zinc-500 hover:text-zinc-300 mt-1 transition-colors w-full px-1 py-0.5"
            onClick={() => setGroupNameModal({ mode: 'create', initialName: '' })}
          >
            <Plus size={10} /> {t('multi.deviceGroupPanel.newGroup')}
          </button>
        </div>
      </div>

      {/* All devices section — takes remaining space, own scroll */}
      <div className="flex-1 overflow-y-auto min-h-0">
        <div className="px-2 py-2">
          <div className="flex items-center justify-between mb-1 px-1">
            <div className="text-[10px] text-zinc-500 uppercase tracking-wider">
              {t('multi.deviceGroupPanel.all')}
            </div>
            {activeGroup && stagedForAdd.length > 0 && (
              <button
                className="flex items-center gap-1 text-[10px] text-primary hover:text-primary/80 transition-colors"
                onClick={() => setConfirmBatchAddModal({ groupId: activeGroup.id, groupName: activeGroup.name, serials: stagedForAdd })}
              >
                <UserPlus size={9} />
                {t('multi.deviceGroupPanel.addSelectedToGroup', { count: String(stagedForAdd.length) })}
              </button>
            )}
          </div>

          {displayDevices.length === 0 && (
            <div className="text-[11px] text-zinc-600 text-center py-3">
              {t('multi.deviceGroupPanel.noDevices')}
            </div>
          )}

          {displayDevices.map((serial, i) => {
            const isRunning = runningDevices.includes(serial);
            const isSelected = selectedDevices.has(serial);
            const inActiveGroup = activeGroup ? activeGroup.deviceSerials.includes(serial) : null;
            const memberCount = deviceGroups.filter(g => g.deviceSerials.includes(serial)).length;
            const short = serial.length > 14 ? serial.slice(0, 12) + '…' : serial;

            return (
              <div key={serial} className="flex items-center gap-1.5 py-0.5 group/dev">
                <div
                  className={`w-3 h-3 rounded border flex items-center justify-center flex-shrink-0 transition-colors cursor-pointer ${isSelected ? 'bg-primary border-primary' : 'border-zinc-600 group-hover/dev:border-zinc-400'}`}
                  onClick={() => onToggleSelect(serial)}
                >
                  {isSelected && <div className="w-1 h-1 bg-white rounded-[1px]" />}
                </div>
                <span className="text-[10px] text-zinc-500 w-5 flex-shrink-0">{i + 1}</span>
                <span className={`text-[10px] font-mono truncate flex-1 ${inActiveGroup === false ? 'text-zinc-600' : 'text-zinc-300'}`}>
                  {short}
                </span>
                {isRunning && (
                  <span className="text-[9px] text-green-400 flex-shrink-0">●</span>
                )}
                {inActiveGroup === null ? (
                  memberCount > 0 && (
                    <span className="text-[9px] text-primary flex-shrink-0">{memberCount}G</span>
                  )
                ) : inActiveGroup ? (
                  <button
                    className="text-primary hover:text-red-400 transition-colors flex-shrink-0 opacity-0 group-hover/dev:opacity-100"
                    title={t('multi.deviceGroupPanel.removeFromGroup')}
                    onClick={() => setConfirmRemoveModal({ groupId: activeGroupId, groupName: activeGroup!.name, serial })}
                  >
                    <UserMinus size={10} />
                  </button>
                ) : (
                  <button
                    className="text-zinc-600 hover:text-primary transition-colors flex-shrink-0 opacity-0 group-hover/dev:opacity-100"
                    title={t('multi.deviceGroupPanel.addToGroup')}
                    onClick={() => setConfirmAddModal({ groupId: activeGroupId, groupName: activeGroup!.name, serial })}
                  >
                    <UserPlus size={10} />
                  </button>
                )}
              </div>
            );
          })}
        </div>
      </div>

      {/* Group name modal (create / rename) */}
      <GroupNameModal
        isOpen={groupNameModal !== null}
        mode={groupNameModal?.mode ?? 'create'}
        initialName={groupNameModal?.initialName ?? ''}
        existingNames={deviceGroups.map(g => g.name)}
        onSave={handleGroupNameSave}
        onClose={() => setGroupNameModal(null)}
      />

      {/* Delete group confirmation */}
      <ThemedModal
        isOpen={confirmDeleteModal !== null}
        onClose={() => setConfirmDeleteModal(null)}
        kind="warning"
        title={t('multi.deviceGroupPanel.deleteGroupConfirmTitle')}
        message={t('multi.deviceGroupPanel.deleteGroupConfirmMessage', { name: confirmDeleteModal?.groupName ?? '' })}
        showCancel
        cancelLabel={t('common.cancel')}
        actionLabel={t('common.confirm')}
        onAction={handleDeleteConfirm}
      />

      {/* Remove device from group confirmation */}
      <ThemedModal
        isOpen={confirmRemoveModal !== null}
        onClose={() => setConfirmRemoveModal(null)}
        kind="warning"
        title={t('multi.deviceGroupPanel.removeDeviceConfirmTitle')}
        message={t('multi.deviceGroupPanel.removeDeviceConfirmMessage', { name: confirmRemoveModal?.groupName ?? '' })}
        showCancel
        cancelLabel={t('common.cancel')}
        actionLabel={t('common.confirm')}
        onAction={handleRemoveConfirm}
      />

      {/* Add device to group confirmation */}
      <ThemedModal
        isOpen={confirmAddModal !== null}
        onClose={() => setConfirmAddModal(null)}
        kind="info"
        title={t('multi.deviceGroupPanel.addToGroupConfirmTitle')}
        message={t('multi.deviceGroupPanel.addToGroupConfirmMessage', { name: confirmAddModal?.groupName ?? '' })}
        showCancel
        cancelLabel={t('common.cancel')}
        actionLabel={t('common.confirm')}
        onAction={handleAddConfirm}
      />

      {/* Batch add selected devices to group confirmation */}
      <ThemedModal
        isOpen={confirmBatchAddModal !== null}
        onClose={() => setConfirmBatchAddModal(null)}
        kind="info"
        title={t('multi.deviceGroupPanel.addSelectedToGroupTitle')}
        message={t('multi.deviceGroupPanel.addSelectedToGroupMessage', { count: String(confirmBatchAddModal?.serials.length ?? 0), name: confirmBatchAddModal?.groupName ?? '' })}
        showCancel
        cancelLabel={t('common.cancel')}
        actionLabel={t('common.confirm')}
        onAction={handleBatchAddConfirm}
      />
    </div>
  );
}
