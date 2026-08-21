/**
 * `AllDevicesList` — the bottom scrolling list of every device, with
 * the "add selected to group" batch button when a group is active.
 *
 * Internal to `DeviceGroupPanel`.
 */
import { UserMinus, UserPlus } from 'lucide-react';
import type { DeviceGroup } from '../../../types/multiDevice';
import { useI18n } from '../../../i18n';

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

export function AllDevicesList({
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
                    const inActiveGroup = activeGroup ? activeGroup.deviceSerials.includes(serial) : null;
                    const memberCount = deviceGroups.filter((g) => g.deviceSerials.includes(serial)).length;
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
                            <span
                                className={`text-[10px] font-mono truncate flex-1 ${inActiveGroup === false ? 'text-zinc-600' : 'text-zinc-300'}`}
                            >
                                {short}
                            </span>
                            {isRunning && <span className="text-[9px] text-green-400 flex-shrink-0">●</span>}
                            {inActiveGroup === null ? (
                                memberCount > 0 && (
                                    <span className="text-[9px] text-primary flex-shrink-0">{memberCount}G</span>
                                )
                            ) : inActiveGroup ? (
                                <button
                                    className="text-primary hover:text-red-400 transition-colors flex-shrink-0 opacity-0 group-hover/dev:opacity-100"
                                    title={t('multi.deviceGroupPanel.removeFromGroup')}
                                    onClick={() => onRequestRemove(activeGroupId, activeGroup!.name, serial)}
                                >
                                    <UserMinus size={10} />
                                </button>
                            ) : (
                                <button
                                    className="text-zinc-600 hover:text-primary transition-colors flex-shrink-0 opacity-0 group-hover/dev:opacity-100"
                                    title={t('multi.deviceGroupPanel.addToGroup')}
                                    onClick={() => onRequestAdd(activeGroupId, activeGroup!.name, serial)}
                                >
                                    <UserPlus size={10} />
                                </button>
                            )}
                        </div>
                    );
                })}
            </div>
        </div>
    );
}
