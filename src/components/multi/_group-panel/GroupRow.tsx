/**
 * `GroupRow` — a single memoized group entry (with its optional expanded
 * device-member list) in `GroupList`.
 *
 * All selection / active state is passed as primitive booleans so that
 * `React.memo`'s shallow comparator works correctly without inspecting
 * `Set` contents (design §5 Risk #1).
 */
import { memo } from 'react';
import { ChevronRight, Pencil, Trash2, UserMinus } from 'lucide-react';
import type { DeviceGroup } from '../../../types/multiDevice';
import { useI18n } from '../../../i18n';

export interface GroupRowProps {
    group: DeviceGroup;
    /** Online/all-device serials so we can filter down to present members. */
    allDevices: string[];
    isActive: boolean;
    isExpanded: boolean;
    /** All devices in this group are selected. */
    isSelected: boolean;
    /** Some (but not all) devices in this group are selected. */
    isPartial: boolean;
    onToggleExpand: (id: string) => void;
    onSetActive: (id: string) => void;
    /** Called when the group's "select all / deselect all" checkbox is toggled. */
    onToggleGroupSelect: (group: DeviceGroup, currentlySelected: boolean) => void;
    onRequestRename: (id: string, currentName: string) => void;
    onRequestDelete: (id: string, currentName: string) => void;
    onRequestRemove: (groupId: string, groupName: string, serial: string) => void;
    /** Per-member selection state, keyed by serial. */
    memberSelected: Record<string, boolean>;
    onToggleSelect: (serial: string) => void;
}

export const GroupRow = memo(function GroupRow({
    group,
    allDevices,
    isActive,
    isExpanded,
    isSelected,
    isPartial,
    onToggleExpand,
    onSetActive,
    onToggleGroupSelect,
    onRequestRename,
    onRequestDelete,
    onRequestRemove,
    memberSelected,
    onToggleSelect,
}: GroupRowProps) {
    const { t } = useI18n();
    const presentMembers = group.deviceSerials.filter((s) => allDevices.includes(s));

    return (
        <div key={group.id}>
            <div
                className={`flex items-center gap-0.5 rounded transition-colors group/row mb-0.5 ${isActive ? 'bg-primary/20' : 'hover:bg-zinc-700/50'}`}
            >
                <button
                    className="p-1 text-zinc-500 hover:text-zinc-300 flex-shrink-0 transition-colors"
                    onClick={() => onToggleExpand(group.id)}
                >
                    <ChevronRight
                        size={10}
                        className={`transition-transform duration-150 ${isExpanded ? 'rotate-90' : ''}`}
                    />
                </button>
                <div
                    className={`w-3 h-3 rounded border flex items-center justify-center flex-shrink-0 transition-colors cursor-pointer ${isSelected ? 'bg-primary border-primary' : isPartial ? 'bg-primary/40 border-primary/60' : 'border-zinc-600 hover:border-zinc-400'}`}
                    onClick={() => onToggleGroupSelect(group, isSelected)}
                >
                    {(isSelected || isPartial) && (
                        <div className="w-1 h-1 bg-white rounded-[1px]" />
                    )}
                </div>
                <button
                    className={`flex-1 text-left py-1 text-[11px] truncate transition-colors ${isActive ? 'text-primary' : 'text-zinc-400 hover:text-zinc-200'}`}
                    onClick={() => onSetActive(group.id)}
                >
                    {group.name}
                    <span className="ml-1 text-[9px] text-zinc-600">
                        {presentMembers.length}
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
                    {presentMembers.length === 0 ? (
                        <div className="text-[10px] text-zinc-600 px-1 py-1">
                            {t('multi.deviceGroupPanel.noDevices')}
                        </div>
                    ) : (
                        presentMembers.map((serial) => {
                            const short = serial.length > 14 ? serial.slice(0, 12) + '…' : serial;
                            const isSerialSelected = memberSelected[serial] ?? false;
                            return (
                                <div key={serial} className="flex items-center gap-1 py-0.5 group/dev">
                                    <div
                                        className={`w-3 h-3 rounded border flex items-center justify-center flex-shrink-0 transition-colors cursor-pointer ${isSerialSelected ? 'bg-primary border-primary' : 'border-zinc-600 group-hover/dev:border-zinc-400'}`}
                                        onClick={() => onToggleSelect(serial)}
                                    >
                                        {isSerialSelected && <div className="w-1 h-1 bg-white rounded-[1px]" />}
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
});
