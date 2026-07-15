import React from 'react';
import { Plus, Minus, UserPlus, UserMinus } from 'lucide-react';
import type { DeviceGroup } from '../../types/multiDevice';
import { useI18n } from '../../i18n';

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
  const [editingGroupId, setEditingGroupId] = React.useState<string | null>(null);
  const [editingName, setEditingName] = React.useState('');
  const [newGroupName, setNewGroupName] = React.useState('');
  const [showNewInput, setShowNewInput] = React.useState(false);
  const { t } = useI18n();

  const activeGroup = deviceGroups.find(g => g.id === activeGroupId) ?? null;
  // In group view, show all devices so user can add/remove any of them
  const listDevices = activeGroup ? allDevices : devices;

  const allSelected = listDevices.length > 0 && listDevices.every(d => selectedDevices.has(d));

  const handleSelectAll = () => {
    if (allSelected) onClearSelection();
    else onSelectAll(listDevices);
  };

  const handleCreateGroup = () => {
    if (!newGroupName.trim()) return;
    onCreateGroup(newGroupName.trim());
    setNewGroupName('');
    setShowNewInput(false);
  };

  const handleRenameCommit = (id: string) => {
    if (editingName.trim()) onRenameGroup(id, editingName.trim());
    setEditingGroupId(null);
  };

  return (
    <div className="w-56 flex-shrink-0 flex flex-col border-r border-zinc-700 glass overflow-hidden">
      {/* Header */}
      <div className="px-3 py-2 border-b border-zinc-700">
        <div className="text-xs font-semibold text-zinc-400 uppercase tracking-wider mb-2">{t('multi.deviceGroupPanel.groupManagement')}</div>

        {/* Filter toggle */}
        <label className="flex items-center gap-2 cursor-pointer group mb-2">
          <div
            className={`w-3.5 h-3.5 rounded border flex items-center justify-center transition-colors ${showConnectedOnly ? 'bg-primary border-primary' : 'border-zinc-600 group-hover:border-zinc-400'}`}
            onClick={onToggleConnectedOnly}
          >
            {showConnectedOnly && <div className="w-1.5 h-1.5 bg-white rounded-[1px]" />}
          </div>
          <span className="text-[11px] text-zinc-400">{t('multi.deviceGroupPanel.showConnectedOnly')}</span>
        </label>

        {/* Select all */}
        <label className="flex items-center gap-2 cursor-pointer group">
          <div
            className={`w-3.5 h-3.5 rounded border flex items-center justify-center transition-colors ${allSelected ? 'bg-primary border-primary' : 'border-zinc-600 group-hover:border-zinc-400'}`}
            onClick={handleSelectAll}
          >
            {allSelected && <div className="w-1.5 h-1.5 bg-white rounded-[1px]" />}
          </div>
          <span className="text-[11px] text-zinc-400">{t('multi.deviceGroupPanel.selectAll')} ({selectedDevices.size}/{listDevices.length})</span>
        </label>
      </div>

      {/* Group list */}
      <div className="px-2 py-2 border-b border-zinc-700">
        <GroupItem
          id="all"
          name={t('multi.deviceGroupPanel.all')}
          active={activeGroupId === 'all'}
          onClick={() => onSetActiveGroup('all')}
        />
        {deviceGroups.map(group => (
          <div key={group.id} className="flex items-center gap-1">
            {editingGroupId === group.id ? (
              <input
                className="flex-1 text-[11px] bg-zinc-700 text-white px-1.5 py-0.5 rounded border border-zinc-500 outline-none"
                value={editingName}
                autoFocus
                onChange={e => setEditingName(e.target.value)}
                onBlur={() => handleRenameCommit(group.id)}
                onKeyDown={e => { if (e.key === 'Enter') handleRenameCommit(group.id); if (e.key === 'Escape') setEditingGroupId(null); }}
              />
            ) : (
              <GroupItem
                id={group.id}
                name={group.name}
                active={activeGroupId === group.id}
                onClick={() => onSetActiveGroup(group.id)}
                onDoubleClick={() => { setEditingGroupId(group.id); setEditingName(group.name); }}
              />
            )}
            <button
              className="text-zinc-600 hover:text-red-400 transition-colors flex-shrink-0"
              onClick={() => onDeleteGroup(group.id)}
              title={t('multi.deviceGroupPanel.deleteGroup')}
            >
              <Minus size={10} />
            </button>
          </div>
        ))}

        {/* New group input */}
        {showNewInput ? (
          <div className="flex items-center gap-1 mt-1">
            <input
              className="flex-1 text-[11px] bg-zinc-700 text-white px-1.5 py-0.5 rounded border border-zinc-500 outline-none"
              placeholder={t('multi.deviceGroupPanel.groupNamePlaceholder')}
              value={newGroupName}
              autoFocus
              onChange={e => setNewGroupName(e.target.value)}
              onKeyDown={e => { if (e.key === 'Enter') handleCreateGroup(); if (e.key === 'Escape') setShowNewInput(false); }}
              onBlur={handleCreateGroup}
            />
          </div>
        ) : (
          <button
            className="flex items-center gap-1 text-[11px] text-zinc-500 hover:text-zinc-300 mt-1 transition-colors"
            onClick={() => setShowNewInput(true)}
          >
            <Plus size={10} /> {t('multi.deviceGroupPanel.newGroup')}
          </button>
        )}
      </div>

      {/* Device list */}
      <div className="flex-1 overflow-y-auto px-2 py-1">
        {listDevices.length === 0 && (
          <div className="text-[11px] text-zinc-600 text-center py-4">{t('multi.deviceGroupPanel.noDevices')}</div>
        )}
        {listDevices.map((serial, i) => {
          const isRunning = runningDevices.includes(serial);
          const isSelected = selectedDevices.has(serial);
          const inGroup = activeGroup ? activeGroup.deviceSerials.includes(serial) : null;
          const shortSerial = serial.length > 14 ? serial.slice(0, 12) + '…' : serial;
          return (
            <div key={serial} className="flex items-center gap-1.5 py-1 group">
              <div
                className={`w-3 h-3 rounded border flex items-center justify-center flex-shrink-0 transition-colors cursor-pointer ${isSelected ? 'bg-primary border-primary' : 'border-zinc-600 group-hover:border-zinc-400'}`}
                onClick={() => onToggleSelect(serial)}
              >
                {isSelected && <div className="w-1 h-1 bg-white rounded-[1px]" />}
              </div>
              <span className="text-[10px] text-zinc-500 w-5 flex-shrink-0">{i + 1}</span>
              <span className={`text-[10px] font-mono truncate flex-1 ${inGroup === false ? 'text-zinc-600' : 'text-zinc-300'}`}>{shortSerial}</span>
              {isRunning && (
                <span className="text-[9px] text-green-400 flex-shrink-0">{t('multi.deviceCard.mirroring')}</span>
              )}
              {inGroup !== null && (
                inGroup ? (
                  <button
                    className="text-primary hover:text-red-400 transition-colors flex-shrink-0 opacity-0 group-hover:opacity-100"
                    title={t('multi.deviceGroupPanel.removeFromGroup')}
                    onClick={() => onRemoveFromGroup(activeGroupId, serial)}
                  >
                    <UserMinus size={10} />
                  </button>
                ) : (
                  <button
                    className="text-zinc-600 hover:text-primary transition-colors flex-shrink-0 opacity-0 group-hover:opacity-100"
                    title={t('multi.deviceGroupPanel.addToGroup')}
                    onClick={() => onAddToGroup(activeGroupId, serial)}
                  >
                    <UserPlus size={10} />
                  </button>
                )
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}

function GroupItem({ id, name, active, onClick, onDoubleClick }: {
  id: string;
  name: string;
  active: boolean;
  onClick: () => void;
  onDoubleClick?: () => void;
}) {
  return (
    <button
      className={`w-full text-left px-2 py-1 rounded text-[11px] transition-colors mb-0.5 ${active ? 'bg-primary text-on-primary' : 'text-zinc-400 hover:bg-zinc-700 hover:text-zinc-200'}`}
      onClick={onClick}
      onDoubleClick={onDoubleClick}
    >
      {name}
    </button>
  );
}
