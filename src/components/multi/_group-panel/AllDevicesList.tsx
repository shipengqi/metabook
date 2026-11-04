/**
 * `AllDevicesList` — the bottom scrolling list of every device, with
 * the "add selected to group" batch button when a group is active.
 *
 * Internal to `DeviceGroupPanel`.
 */
import { memo, useCallback } from 'react';
import { UserPlus } from 'lucide-react';
import type { DeviceGroup } from '../../../types/multiDevice';
import { useI18n } from '../../../i18n';
import { DeviceRow } from './DeviceRow';

interface AllDevicesListProps {
    /** Devices to render — either all devices, or the active-group subset. */
    displayDevices: string[];
    runningDevices: string[];
    selectedDevices: Set<string>;
    deviceGroups: DeviceGroup[];
    activeGroup: DeviceGroup | null;
    activeGroupId: string;
    stagedForAdd: string[];
    onToggleSelect: (serial: string) => void;
    onRequestRemove: (groupId: string, groupName: string, serial: string) => void;
    onRequestAdd: (groupId: string, groupName: string, serial: string) => void;
    onRequestBatchAdd: (groupId: string, groupName: string, serials: string[]) => void;
}

export const AllDevicesList = memo(function AllDevicesList({
    displayDevices,
    runningDevices,
    selectedDevices,
    deviceGroups,
    activeGroup,
    activeGroupId,
    stagedForAdd,
    onToggleSelect,
    onRequestRemove,
    onRequestAdd,
    onRequestBatchAdd,
}: AllDevicesListProps) {
    const { t } = useI18n();

    // Stable callback wrappers so DeviceRow memo is effective.
    const handleToggleSelect = useCallback(
        (serial: string) => onToggleSelect(serial),
        [onToggleSelect],
    );
    const handleRequestRemove = useCallback(
        (groupId: string, groupName: string, serial: string) =>
            onRequestRemove(groupId, groupName, serial),
        [onRequestRemove],
    );
    const handleRequestAdd = useCallback(
        (groupId: string, groupName: string, serial: string) =>
            onRequestAdd(groupId, groupName, serial),
        [onRequestAdd],
    );

    return (
        <div className="flex-1 overflow-y-auto min-h-0">
            <div className="px-2 py-2">
                <div className="flex items-center justify-between mb-1 px-1">
                    <div className="text-[10px] text-zinc-500 uppercase tracking-wider">
                        {t('multi.deviceGroupPanel.all')}
                    </div>
                    {activeGroup && stagedForAdd.length > 0 && (
                        <button
                            className="flex items-center gap-1 text-[10px] text-primary hover:text-primary/80 transition-colors"
                            onClick={() =>
                                onRequestBatchAdd(activeGroup.id, activeGroup.name, stagedForAdd)
                            }
                        >
                            <UserPlus size={9} />
                            {t('multi.deviceGroupPanel.addSelectedToGroup', {
                                count: String(stagedForAdd.length),
                            })}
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
                    const inActiveGroup = activeGroup
                        ? activeGroup.deviceSerials.includes(serial)
                        : null;
                    const memberCount = deviceGroups.filter((g) =>
                        g.deviceSerials.includes(serial),
                    ).length;

                    return (
                        <DeviceRow
                            key={serial}
                            serial={serial}
                            index={i}
                            isRunning={isRunning}
                            isSelected={isSelected}
                            inActiveGroup={inActiveGroup}
                            memberCount={memberCount}
                            activeGroupId={activeGroupId}
                            activeGroupName={activeGroup?.name ?? ''}
                            onToggleSelect={handleToggleSelect}
                            onRequestRemove={handleRequestRemove}
                            onRequestAdd={handleRequestAdd}
                        />
                    );
                })}
            </div>
        </div>
    );
});
