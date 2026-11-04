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
import { memo, useCallback, useState } from 'react';
import { Plus } from 'lucide-react';
import type { DeviceGroup } from '../../../types/multiDevice';
import { useI18n } from '../../../i18n';
import { GroupRow } from './GroupRow';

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

export const GroupList = memo(function GroupList({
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

    const toggleExpand = useCallback((id: string) => {
        setExpandedGroups((prev) => {
            const next = new Set(prev);
            if (next.has(id)) next.delete(id);
            else next.add(id);
            return next;
        });
    }, []);

    // Stable callback: toggle all serials in a group on/off.
    const handleToggleGroupSelect = useCallback(
        (group: DeviceGroup, currentlySelected: boolean) => {
            if (currentlySelected) {
                group.deviceSerials.forEach(
                    (s) => selectedDevices.has(s) && onToggleSelect(s),
                );
            } else {
                onSelectAll([...new Set([...selectedDevices, ...group.deviceSerials])]);
            }
        },
        // selectedDevices ref changes when selection state changes, keeping
        // the closure fresh; onToggleSelect / onSelectAll are already stable.
        [selectedDevices, onToggleSelect, onSelectAll],
    );

    const handleToggleSelect = useCallback(
        (serial: string) => onToggleSelect(serial),
        [onToggleSelect],
    );
    const handleRequestRename = useCallback(
        (id: string, name: string) => onRequestRename(id, name),
        [onRequestRename],
    );
    const handleRequestDelete = useCallback(
        (id: string, name: string) => onRequestDelete(id, name),
        [onRequestDelete],
    );
    const handleRequestRemove = useCallback(
        (id: string, name: string, serial: string) => onRequestRemove(id, name, serial),
        [onRequestRemove],
    );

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

                    // Build a primitive-keyed map for member selection so GroupRow's
                    // memo never receives a live Set (avoids §5 Risk #1).
                    const memberSelected: Record<string, boolean> = {};
                    for (const s of group.deviceSerials) {
                        memberSelected[s] = selectedDevices.has(s);
                    }

                    return (
                        <GroupRow
                            key={group.id}
                            group={group}
                            allDevices={allDevices}
                            isActive={isActive}
                            isExpanded={isExpanded}
                            isSelected={groupSelected}
                            isPartial={groupPartial}
                            onToggleExpand={toggleExpand}
                            onSetActive={onSetActiveGroup}
                            onToggleGroupSelect={handleToggleGroupSelect}
                            onRequestRename={handleRequestRename}
                            onRequestDelete={handleRequestDelete}
                            onRequestRemove={handleRequestRemove}
                            memberSelected={memberSelected}
                            onToggleSelect={handleToggleSelect}
                        />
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
});
