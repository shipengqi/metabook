/**
 * `GroupPanelModals` — the four confirmation dialogs used by
 * `DeviceGroupPanel` (delete group, remove device, add device,
 * batch-add selected devices), plus the create/rename `GroupNameModal`.
 *
 * The parent owns the four "which modal is open" states and passes
 * them in. This component just renders them; it does not compose the
 * state machine.
 *
 * Internal to `DeviceGroupPanel`.
 */
import type { ReactNode } from 'react';
import ThemedModal from '../../ThemedModal';
import GroupNameModal from '../GroupNameModal';
import { useI18n } from '../../../i18n';

export interface GroupNameModalState {
    mode: 'create' | 'rename';
    groupId?: string;
    initialName: string;
}
export interface ConfirmDeleteState {
    groupId: string;
    groupName: string;
}
export interface ConfirmRemoveState {
    groupId: string;
    groupName: string;
    serial: string;
}
export interface ConfirmAddState {
    groupId: string;
    groupName: string;
    serial: string;
}
export interface ConfirmBatchAddState {
    groupId: string;
    groupName: string;
    serials: string[];
}

interface GroupPanelModalsProps {
    existingGroupNames: string[];

    groupNameModal: GroupNameModalState | null;
    onCloseGroupName: () => void;
    onSaveGroupName: (name: string) => void;

    confirmDelete: ConfirmDeleteState | null;
    onCancelDelete: () => void;
    onConfirmDelete: () => void;

    confirmRemove: ConfirmRemoveState | null;
    onCancelRemove: () => void;
    onConfirmRemove: () => void;

    confirmAdd: ConfirmAddState | null;
    onCancelAdd: () => void;
    onConfirmAdd: () => void;

    confirmBatchAdd: ConfirmBatchAddState | null;
    onCancelBatchAdd: () => void;
    onConfirmBatchAdd: () => void;
}

export function GroupPanelModals({
    existingGroupNames,
    groupNameModal,
    onCloseGroupName,
    onSaveGroupName,
    confirmDelete,
    onCancelDelete,
    onConfirmDelete,
    confirmRemove,
    onCancelRemove,
    onConfirmRemove,
    confirmAdd,
    onCancelAdd,
    onConfirmAdd,
    confirmBatchAdd,
    onCancelBatchAdd,
    onConfirmBatchAdd,
}: GroupPanelModalsProps): ReactNode {
    const { t } = useI18n();
    return (
        <>
            <GroupNameModal
                isOpen={groupNameModal !== null}
                mode={groupNameModal?.mode ?? 'create'}
                initialName={groupNameModal?.initialName ?? ''}
                existingNames={existingGroupNames}
                onSave={onSaveGroupName}
                onClose={onCloseGroupName}
            />
            <ThemedModal
                isOpen={confirmDelete !== null}
                onClose={onCancelDelete}
                kind="warning"
                title={t('multi.deviceGroupPanel.deleteGroupConfirmTitle')}
                message={t('multi.deviceGroupPanel.deleteGroupConfirmMessage', {
                    name: confirmDelete?.groupName ?? '',
                })}
                showCancel
                cancelLabel={t('common.cancel')}
                actionLabel={t('common.confirm')}
                onAction={onConfirmDelete}
            />
            <ThemedModal
                isOpen={confirmRemove !== null}
                onClose={onCancelRemove}
                kind="warning"
                title={t('multi.deviceGroupPanel.removeDeviceConfirmTitle')}
                message={t('multi.deviceGroupPanel.removeDeviceConfirmMessage', {
                    name: confirmRemove?.groupName ?? '',
                })}
                showCancel
                cancelLabel={t('common.cancel')}
                actionLabel={t('common.confirm')}
                onAction={onConfirmRemove}
            />
            <ThemedModal
                isOpen={confirmAdd !== null}
                onClose={onCancelAdd}
                kind="info"
                title={t('multi.deviceGroupPanel.addToGroupConfirmTitle')}
                message={t('multi.deviceGroupPanel.addToGroupConfirmMessage', {
                    name: confirmAdd?.groupName ?? '',
                })}
                showCancel
                cancelLabel={t('common.cancel')}
                actionLabel={t('common.confirm')}
                onAction={onConfirmAdd}
            />
            <ThemedModal
                isOpen={confirmBatchAdd !== null}
                onClose={onCancelBatchAdd}
                kind="info"
                title={t('multi.deviceGroupPanel.addSelectedToGroupTitle')}
                message={t('multi.deviceGroupPanel.addSelectedToGroupMessage', {
                    count: String(confirmBatchAdd?.serials.length ?? 0),
                    name: confirmBatchAdd?.groupName ?? '',
                })}
                showCancel
                cancelLabel={t('common.cancel')}
                actionLabel={t('common.confirm')}
                onAction={onConfirmBatchAdd}
            />
        </>
    );
}
