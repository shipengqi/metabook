/**
 * `GroupList` — the middle "group tree" section of DeviceGroupPanel.
 *
 * Renders the "All" pseudo-group, every user-defined group with its
 * hover-reveal rename/delete/expand controls, and the "new group"
 * button. Expanded groups show their device members with a
 * "remove-from-group" affordance.
 *
 * Internal to `DeviceGroupPanel`; see the `_group-panel/` folder
 * naming convention in this directory.
 */
import { useState } from 'react';
import { ChevronRight, Pencil, Plus, Trash2, UserMinus } from 'lucide-react';
import type { DeviceGroup } from '../../../types/multiDevice';
import { useI18n } from '../../../i18n';

interface GroupListProps {
    deviceGroups: DeviceGroup[];
    activeGroupId: string;
    selectedDevices: Set<string>;
    allDevices: string[];
    onToggleSelect: (serial: string) => void;
    onSelectAll: (serials: string[]) => void;
    onSetActiveGroup: (id: string) => void;
    onRequestRename: (id: string, currentName: string) => void;
    onRequestDelete: (id: string, currentName: string) => void;
    onRequestCreate: () => void;
    onRequestRemove: (id: string, groupName: string, serial: string) => void;
}

export function GroupList({
    deviceGroups,
    activeGroupId,
    selectedDevices,
    allDevices,
    onToggleSelect,
    onSelectAll,
    onSetActiveGroup,
    onRequestRename,
    onRequestDelete,
    onRequestCreate,
    onRequestRemove,
}: GroupListProps) {
    const { t } = useI18n();
    const [expandedGroups, setExpandedGroups] = useState<Set<string>>(new Set());

    const toggleExpand = (id: string) => {
        setExpandedGroups((prev) => {
            const next = new Set(prev);
            if (next.has(id)) next.delete(id);
            else next.add(id);
            return next;
        });
    };

    return (
        <div className="max-h-[40%] overflow-y-auto flex-shrink-0">
            <div className="px-2 py-2 border-b border-zinc-700">
                {/* "All" row */}
                <button
                    className={`w-full text-left px-2 py-1 rounded text-[11px] transition-colors mb-0.5 ${activeGroupId === 'all' ? 'bg-primary text-on-primary' : 'text-zinc-400 hover:bg-zinc-700/50 hover:text-zinc-200'}`}
                    onClick={() => onSetActiveGroup('all')}
                >
                    {t('multi.deviceGroupPanel.all')}
                </button>

                {deviceGroups.map((group) => {
                    const isExpanded = expandedGroups.has(group.id);
                    const isActive = activeGroupId === group.id;
                    const groupSelected =
                        group.deviceSerials.length > 0 &&
                        group.deviceSerials.every((s) => selectedDevices.has(s));
                    const groupPartial =
                        !groupSelected && group.deviceSerials.some((s) => selectedDevices.has(s));
                    return (
                        <div key={group.id}>
                            <div
                                className={`flex items-center gap-0.5 rounded transition-colors group/row mb-0.5 ${isActive ? 'bg-primary/20' : 'hover:bg-zinc-700/50'}`}
                            >
                                <button
                                    className="p-1 text-zinc-500 hover:text-zinc-300 flex-shrink-0 transition-colors"
                                    onClick={() => toggleExpand(group.id)}
                                >
                                    <ChevronRight
                                        size={10}
                                        className={`transition-transform duration-150 ${isExpanded ? 'rotate-90' : ''}`}
                                    />
                                </button>
                                <div
                                    className={`w-3 h-3 rounded border flex items-center justify-center flex-shrink-0 transition-colors cursor-pointer ${groupSelected ? 'bg-primary border-primary' : groupPartial ? 'bg-primary/40 border-primary/60' : 'border-zinc-600 hover:border-zinc-400'}`}
                                    onClick={() => {
                                        if (groupSelected) {
                                            group.deviceSerials.forEach(
                                                (s) => selectedDevices.has(s) && onToggleSelect(s),
                                            );
                                        } else {
                                            onSelectAll([
                                                ...new Set([...selectedDevices, ...group.deviceSerials]),
                                            ]);
                                        }
                                    }}
                                >
                                    {(groupSelected || groupPartial) && (
                                        <div className="w-1 h-1 bg-white rounded-[1px]" />
                                    )}
                                </div>
                                <button
                                    className={`flex-1 text-left py-1 text-[11px] truncate transition-colors ${isActive ? 'text-primary' : 'text-zinc-400 hover:text-zinc-200'}`}
                                    onClick={() => onSetActiveGroup(group.id)}
                                >
                                    {group.name}
                                    <span className="ml-1 text-[9px] text-zinc-600">
                                        {group.deviceSerials.filter((s) => allDevices.includes(s)).length}
                                    </span>
                                </button>
                                <div className="flex items-center gap-0.5 pr-1 opacity-0 group-hover/row:opacity-100 transition-opacity flex-shrink-0">
                                    <button
                                        className="p-0.5 text-zinc-500 hover:text-zinc-200 transition-colors"
                                        title={t('multi.deviceGroupPanel.renameGroup')}
                                        onClick={() => onRequestRename(group.id, group.name)}
                                    >
                                        <Pencil size={9} />
                                    </button>
                                    <button
                                        className="p-0.5 text-zinc-500 hover:text-red-400 transition-colors"
                                        title={t('multi.deviceGroupPanel.deleteGroup')}
                                        onClick={() => onRequestDelete(group.id, group.name)}
                                    >
                                        <Trash2 size={9} />
                                    </button>
                                </div>
                            </div>

                            {isExpanded && (
                                <div className="ml-4 border-l border-zinc-700/50 pl-2 mb-1">
                                    {group.deviceSerials.filter((s) => allDevices.includes(s)).length === 0 ? (
                                        <div className="text-[10px] text-zinc-600 px-1 py-1">
                                            {t('multi.deviceGroupPanel.noDevices')}
                                        </div>
                                    ) : (
                                        group.deviceSerials
                                            .filter((s) => allDevices.includes(s))
                                            .map((serial) => {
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
                                                        <span className="text-[10px] font-mono text-zinc-400 flex-1 truncate">
                                                            {short}
                                                        </span>
                                                        <button
                                                            className="text-zinc-600 hover:text-red-400 transition-colors flex-shrink-0 opacity-0 group-hover/dev:opacity-100"
                                                            title={t('multi.deviceGroupPanel.removeFromGroup')}
                                                            onClick={() => onRequestRemove(group.id, group.name, serial)}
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

                <button
                    className="flex items-center gap-1 text-[11px] text-zinc-500 hover:text-zinc-300 mt-1 transition-colors w-full px-1 py-0.5"
                    onClick={onRequestCreate}
                >
                    <Plus size={10} /> {t('multi.deviceGroupPanel.newGroup')}
                </button>
            </div>
        </div>
    );
}
