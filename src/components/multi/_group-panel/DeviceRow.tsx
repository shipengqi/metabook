/**
 * `DeviceRow` — a single memoized device entry in `AllDevicesList`.
 *
 * All selection / group-membership state is passed as primitive booleans so
 * that `React.memo`'s shallow comparator works correctly without inspecting
 * `Set` / `Array` contents (design §5 Risk #1).
 */
import { memo } from 'react';
import { UserMinus, UserPlus } from 'lucide-react';
import { useI18n } from '../../../i18n';

export interface DeviceRowProps {
    /** Device serial string. */
    serial: string;
    /** 1-based display index (shown as the row number). */
    index: number;
    /** Whether a scrcpy stream is currently running for this device. */
    isRunning: boolean;
    /** Whether the device is currently checked/selected. */
    isSelected: boolean;
    /**
     * `true`  → device is a member of the currently active group.
     * `false` → device is NOT a member of the active group (but a group is active).
     * `null`  → no specific group is active ("All" view).
     */
    inActiveGroup: boolean | null;
    /**
     * Number of groups that contain this device (only relevant when
     * `inActiveGroup === null`).
     */
    memberCount: number;
    /** ID of the currently active group (passed through to callbacks). */
    activeGroupId: string;
    /** Name of the currently active group (passed through to callbacks). */
    activeGroupName: string;
    onToggleSelect: (serial: string) => void;
    onRequestRemove: (groupId: string, groupName: string, serial: string) => void;
    onRequestAdd: (groupId: string, groupName: string, serial: string) => void;
}

export const DeviceRow = memo(function DeviceRow({
    serial,
    index,
    isRunning,
    isSelected,
    inActiveGroup,
    memberCount,
    activeGroupId,
    activeGroupName,
    onToggleSelect,
    onRequestRemove,
    onRequestAdd,
}: DeviceRowProps) {
    const { t } = useI18n();
    const short = serial.length > 14 ? serial.slice(0, 12) + '…' : serial;

    return (
        <div className="flex items-center gap-1.5 py-0.5 group/dev">
            <div
                className={`w-3 h-3 rounded border flex items-center justify-center flex-shrink-0 transition-colors cursor-pointer ${isSelected ? 'bg-primary border-primary' : 'border-zinc-600 group-hover/dev:border-zinc-400'}`}
                onClick={() => onToggleSelect(serial)}
            >
                {isSelected && <div className="w-1 h-1 bg-white rounded-[1px]" />}
            </div>
            <span className="text-[10px] text-zinc-500 w-5 flex-shrink-0">{index + 1}</span>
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
                    onClick={() => onRequestRemove(activeGroupId, activeGroupName, serial)}
                >
                    <UserMinus size={10} />
                </button>
            ) : (
                <button
                    className="text-zinc-600 hover:text-primary transition-colors flex-shrink-0 opacity-0 group-hover/dev:opacity-100"
                    title={t('multi.deviceGroupPanel.addToGroup')}
                    onClick={() => onRequestAdd(activeGroupId, activeGroupName, serial)}
                >
                    <UserPlus size={10} />
                </button>
            )}
        </div>
    );
});
