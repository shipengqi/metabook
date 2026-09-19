/**
 * `data-testid` value constants — single source of truth shared by
 * the frontend components and the WDIO specs under `../specs/`.
 *
 * # Contract
 *
 * - Only components that a first-batch spec locates get a testid.
 *   Do NOT bulk-add testids "for future use" — they're noise until
 *   a spec references them.
 * - Values are kebab-case; suffix with `-{param}` for per-instance
 *   variants (`device-card-{serial}`) via a template function.
 * - Production CSS MUST NOT select on `data-testid` — this file is
 *   test-only and is not imported by the app runtime (specs import
 *   it, and components import via `../../e2e/helpers/testids` type-only).
 */

export const testIds = {
    // ── Header ─────────────────────────────────────────────────────
    appVersion: 'app-version',
    killAdb: 'kill-adb-btn',

    // ── Device list / cards ────────────────────────────────────────
    deviceGrid: 'device-grid',
    deviceCard: 'device-card',
    /** Per-device selector. `serial` is the ADB device serial. */
    deviceCardOf: (serial: string) => `device-card-${serial}`,

    // ── DeviceGroupPanel ───────────────────────────────────────────
    groupPanelSelectAll: 'group-panel-select-all',
    groupPanelClearSelection: 'group-panel-clear',
    groupPanelSelectedCount: 'group-panel-selected-count',

    // ── ControlPanel ───────────────────────────────────────────────
    mirrorStartBtn: 'mirror-start-btn',
    mirrorStopBtn: 'mirror-stop-btn',
    mirrorStatus: 'mirror-status',
    /**
     * DeviceStream mirror-failure overlay. Rendered when
     * `startMirrorStream` rejects. Carries an extra
     * `data-error-kind="<AppErrorKind>"` attribute so specs can
     * distinguish binaryNotFound / spawnFailed / etc. from a bare
     * "something failed" without parsing the human-readable message.
     */
    mirrorError: 'mirror-error',
    /**
     * Per-device mirror canvas (`<canvas>` inside `DeviceStream`).
     * Carries a `data-stream-ready="true"` attribute once
     * `startMirrorStream` has resolved AND the video meta header has
     * been received (dimensions > 0). Specs use readiness to gate
     * `send_touch` invocations — dispatching to an un-ready control
     * socket returns `AppError::DeviceNotConnected`.
     */
    mirrorCanvasOf: (serial: string) => `mirror-canvas-${serial}`,

    // ── BottomPanel ────────────────────────────────────────────────
    /**
     * Bottom panel's "Script execution" tab button. Clicking it also
     * expands the panel if collapsed (per BottomPanel.tsx). Specs use
     * this to force ScriptPanel to mount — the bottom panel is
     * collapsed by default (localStorage empty in e2e), so
     * ScriptPanel's DOM is absent until this tab is clicked.
     */
    bottomTabScript: 'bottom-tab-script',

    // ── ScriptPanel ────────────────────────────────────────────────
    scriptList: 'script-list',
    scriptRunBtn: 'script-run-btn',
    scriptStopBtn: 'script-stop-btn',
    scriptLog: 'script-log',

    // ── AlertHost ──────────────────────────────────────────────────
    alertToast: 'alert-toast',
} as const;
