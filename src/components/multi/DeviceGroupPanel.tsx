/**
 * `DeviceGroupPanel` — the left sidebar of `MultiDeviceView`. Presents
 * three stacked sections plus a set of confirmation modals:
 *
 *   1. {@link GroupPanelHeader}   — show-connected filter, select-all toggle.
 *   2. {@link GroupList}          — user-defined device groups + "New group".
 *   3. {@link AllDevicesList}     — every device, with per-row group ops.
 *   4. {@link GroupPanelModals}   — confirmation dialogs for destructive ops.
 *
 * # Refactor note (PR-6)
 *
 * Prior to PR-6 this file was 433 lines of interleaved presentation and
 * modal state management. The split above is a **deep-module internal
 * seam**: every sub-component lives under `./_group-panel/` (the
 * leading underscore signals "not part of the public multi/ API") and
 * is only imported here. The public prop shape is unchanged, so
 * `MultiDeviceView` didn't need to be touched.
 *
 * # What still lives here
 *
 * The four "which confirmation modal is open" state machines. Keeping
 * them at this level is deliberate: the transitions are tightly
 * intertwined (a rename opens `GroupNameModal`, a delete opens the
 * delete-confirm, both share the group id/name shape). Splitting them
 * further would create a stateful sub-component with its own duplicated
 * command routing, which isn't worth it.
 */
import { memo, useCallback, useState } from 'react';
import type { DeviceGroup } from '../../types/multiDevice';
import { AllDevicesList } from './_group-panel/AllDevicesList';
import { GroupList } from './_group-panel/GroupList';
import { GroupPanelHeader } from './_group-panel/GroupPanelHeader';
import {
    GroupPanelModals,
    type ConfirmAddState,
    type ConfirmBatchAddState,
    type ConfirmDeleteState,
    type ConfirmRemoveState,
    type GroupNameModalState,
} from './_group-panel/GroupPanelModals';

interface DeviceGroupPanelProps {
    /** Devices visible in the current group filter — the "selectable" set. */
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
    /** All devices, unfiltered — so the panel can show unassigned ones for adding. */
    allDevices: string[];
}

const DeviceGroupPanel = memo(function DeviceGroupPanel({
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
    const [groupNameModal, setGroupNameModal] = useState<GroupNameModalState | null>(null);
    const [confirmDeleteModal, setConfirmDeleteModal] = useState<ConfirmDeleteState | null>(null);
    const [confirmRemoveModal, setConfirmRemoveModal] = useState<ConfirmRemoveState | null>(null);
    const [confirmAddModal, setConfirmAddModal] = useState<ConfirmAddState | null>(null);
    const [confirmBatchAddModal, setConfirmBatchAddModal] = useState<ConfirmBatchAddState | null>(null);

    const activeGroup = deviceGroups.find((g) => g.id === activeGroupId) ?? null;
    // In group view, show every device (so users can add unassigned ones).
    // In "all" view, show only the currently-filtered set.
    const displayDevices = activeGroup ? allDevices : devices;
    const selectableDevices = devices;
    const allSelected =
        selectableDevices.length > 0 && selectableDevices.every((d) => selectedDevices.has(d));

    const handleToggleSelectAll = useCallback(() => {
        if (allSelected) onClearSelection();
        else onSelectAll(selectableDevices);
    }, [allSelected, onClearSelection, onSelectAll, selectableDevices]);

    const handleGroupNameSave = useCallback((name: string) => {
        if (!groupNameModal) return;
        if (groupNameModal.mode === 'create') {
            onCreateGroup(name);
        } else if (groupNameModal.groupId) {
            onRenameGroup(groupNameModal.groupId, name);
        }
    }, [groupNameModal, onCreateGroup, onRenameGroup]);

    const handleDeleteConfirm = useCallback(() => {
        if (!confirmDeleteModal) return;
        onDeleteGroup(confirmDeleteModal.groupId);
        setConfirmDeleteModal(null);
    }, [confirmDeleteModal, onDeleteGroup]);

    const handleRemoveConfirm = useCallback(() => {
        if (!confirmRemoveModal) return;
        onRemoveFromGroup(confirmRemoveModal.groupId, confirmRemoveModal.serial);
        setConfirmRemoveModal(null);
    }, [confirmRemoveModal, onRemoveFromGroup]);

    const handleAddConfirm = useCallback(() => {
        if (!confirmAddModal) return;
        onAddToGroup(confirmAddModal.groupId, confirmAddModal.serial);
        setConfirmAddModal(null);
    }, [confirmAddModal, onAddToGroup]);

    const handleBatchAddConfirm = useCallback(() => {
        if (!confirmBatchAddModal) return;
        confirmBatchAddModal.serials.forEach((serial) =>
            onAddToGroup(confirmBatchAddModal.groupId, serial),
        );
        setConfirmBatchAddModal(null);
    }, [confirmBatchAddModal, onAddToGroup]);

    // Stable callbacks for GroupList — only recreated when their captured
    // state setter changes (i.e. never after mount).
    const handleRequestRename = useCallback((groupId: string, initialName: string) =>
        setGroupNameModal({ mode: 'rename', groupId, initialName }),
    []);
    const handleRequestDelete = useCallback((groupId: string, groupName: string) =>
        setConfirmDeleteModal({ groupId, groupName }),
    []);
    const handleRequestCreate = useCallback(() =>
        setGroupNameModal({ mode: 'create', initialName: '' }),
    []);
    const handleGroupListRequestRemove = useCallback((groupId: string, groupName: string, serial: string) =>
        setConfirmRemoveModal({ groupId, groupName, serial }),
    []);

    // Stable callbacks for AllDevicesList.
    const handleAllListRequestRemove = useCallback((groupId: string, groupName: string, serial: string) =>
        setConfirmRemoveModal({ groupId, groupName, serial }),
    []);
    const handleAllListRequestAdd = useCallback((groupId: string, groupName: string, serial: string) =>
        setConfirmAddModal({ groupId, groupName, serial }),
    []);
    const handleAllListRequestBatchAdd = useCallback((groupId: string, groupName: string, serials: string[]) =>
        setConfirmBatchAddModal({ groupId, groupName, serials }),
    []);

    // Modal close/cancel callbacks.
    const handleCloseGroupName = useCallback(() => setGroupNameModal(null), []);
    const handleCancelDelete = useCallback(() => setConfirmDeleteModal(null), []);
    const handleCancelRemove = useCallback(() => setConfirmRemoveModal(null), []);
    const handleCancelAdd = useCallback(() => setConfirmAddModal(null), []);
    const handleCancelBatchAdd = useCallback(() => setConfirmBatchAddModal(null), []);

    const stagedForAdd = activeGroup
        ? [...selectedDevices].filter((s) => !activeGroup.deviceSerials.includes(s))
        : [];

    return (
        <div className="w-56 flex-shrink-0 flex flex-col border-r border-zinc-700 glass overflow-hidden">
            <GroupPanelHeader
                showConnectedOnly={showConnectedOnly}
                onToggleConnectedOnly={onToggleConnectedOnly}
                selectedCount={selectedDevices.size}
                selectableCount={selectableDevices.length}
                allSelected={allSelected}
                onToggleSelectAll={handleToggleSelectAll}
            />

            <GroupList
                deviceGroups={deviceGroups}
                activeGroupId={activeGroupId}
                selectedDevices={selectedDevices}
                allDevices={allDevices}
                onToggleSelect={onToggleSelect}
                onSelectAll={onSelectAll}
                onSetActiveGroup={onSetActiveGroup}
                onRequestRename={handleRequestRename}
                onRequestDelete={handleRequestDelete}
                onRequestCreate={handleRequestCreate}
                onRequestRemove={handleGroupListRequestRemove}
            />

            <AllDevicesList
                displayDevices={displayDevices}
                runningDevices={runningDevices}
                selectedDevices={selectedDevices}
                deviceGroups={deviceGroups}
                activeGroup={activeGroup}
                activeGroupId={activeGroupId}
                stagedForAdd={stagedForAdd}
                onToggleSelect={onToggleSelect}
                onRequestRemove={handleAllListRequestRemove}
                onRequestAdd={handleAllListRequestAdd}
                onRequestBatchAdd={handleAllListRequestBatchAdd}
            />

            <GroupPanelModals
                existingGroupNames={deviceGroups.map((g) => g.name)}
                groupNameModal={groupNameModal}
                onCloseGroupName={handleCloseGroupName}
                onSaveGroupName={handleGroupNameSave}
                confirmDelete={confirmDeleteModal}
                onCancelDelete={handleCancelDelete}
                onConfirmDelete={handleDeleteConfirm}
                confirmRemove={confirmRemoveModal}
                onCancelRemove={handleCancelRemove}
                onConfirmRemove={handleRemoveConfirm}
                confirmAdd={confirmAddModal}
                onCancelAdd={handleCancelAdd}
                onConfirmAdd={handleAddConfirm}
                confirmBatchAdd={confirmBatchAddModal}
                onCancelBatchAdd={handleCancelBatchAdd}
                onConfirmBatchAdd={handleBatchAddConfirm}
            />
        </div>
    );
});

export default DeviceGroupPanel;
