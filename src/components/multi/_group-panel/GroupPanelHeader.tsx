/**
 * `GroupPanelHeader` — top strip of the DeviceGroupPanel: the
 * "show connected only" toggle and the "select-all" checkbox.
 *
 * # Scope
 *
 * Internal to `DeviceGroupPanel`. The `_group-panel/` prefix on the
 * folder is the convention that says "these components are the deep
 * module's implementation; don't import them from outside." Every
 * public prop lives on `DeviceGroupPanel` itself.
 */
import { useI18n } from '../../../i18n';

interface GroupPanelHeaderProps {
    showConnectedOnly: boolean;
    onToggleConnectedOnly: () => void;
    selectedCount: number;
    selectableCount: number;
    allSelected: boolean;
    onToggleSelectAll: () => void;
}

export function GroupPanelHeader({
    showConnectedOnly,
    onToggleConnectedOnly,
    selectedCount,
    selectableCount,
    allSelected,
    onToggleSelectAll,
}: GroupPanelHeaderProps) {
    const { t } = useI18n();
    return (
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
                    onClick={onToggleSelectAll}
                >
                    {allSelected && <div className="w-1.5 h-1.5 bg-white rounded-[1px]" />}
                </div>
                <span className="text-[11px] text-zinc-400">
                    {t('multi.deviceGroupPanel.selectAll')} ({selectedCount}/{selectableCount})
                </span>
            </label>
        </div>
    );
}
