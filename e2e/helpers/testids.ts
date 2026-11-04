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
 *
 * # Reserved section
 *
 * A trailing "Reserved" block declares constants for known upcoming
 * specs. They're kept in-source (rather than added lazily when the
 * spec lands) so that spec authors can grep this file to see what
 * anchors already exist. Anything in Reserved has NO `data-testid`
 * attribute in the frontend yet — emit it in the SAME commit as the
 * spec that first uses it.
 */

export const testIds = {
    apiKeyLater: 'api-key-later',
    apiKeyManage: 'api-key-manage', apiKeyStatus: 'api-key-status',
    apiKeyInput: 'api-key-input', apiKeySave: 'api-key-save', apiKeyRetry: 'api-key-retry',
    apiKeyDelete: 'api-key-delete', apiKeyDeleteConfirm: 'api-key-delete-confirm',
    apiKeyFeedback: 'api-key-feedback', apiKeyClose: 'api-key-close',
    // ── Header ─────────────────────────────────────────────────────
    appVersion: 'app-version',
    /** MultiToolbar "结束 ADB" button. Opens the kill-adb confirm modal. */
    killAdb: 'kill-adb-btn',
    /** ThemedModal action button when opened from the kill-adb flow. */
    killAdbConfirm: 'kill-adb-confirm',

    // ── Device list / cards ────────────────────────────────────────
    deviceGrid: 'device-grid',
    /** Empty-grid placeholder (rendered when `devices.length === 0`). */
    deviceGridEmpty: 'device-grid-empty',
    deviceCard: 'device-card',
    /** Per-device selector. `serial` is the ADB device serial. */
    deviceCardOf: (serial: string) => `device-card-${serial}`,

    // ── MultiToolbar ───────────────────────────────────────────────
    /** "Add device" button that opens the AddDeviceDrawer. */
    addDeviceBtn: 'add-device-btn',

    // ── AddDeviceDrawer ────────────────────────────────────────────
    /** IP input on the wireless-connect row. */
    connectIpInput: 'connect-ip-input',
    /** "Connect" button that fires `invoke('adb_connect', ...)`. */
    connectBtn: 'connect-btn',
    /** IP input on the pair row. */
    pairIpInput: 'pair-ip-input',
    /** 6-digit pair code input. */
    pairCodeInput: 'pair-code-input',
    /** "Start Pairing" button that fires `invoke('adb_pair', ...)`. */
    pairBtn: 'pair-btn',
    /**
     * Drawer close button (X). Necessary for specs that need to
     * interact with UI behind the drawer's z-40 backdrop after
     * triggering a connect/pair — the drawer stays open until
     * explicitly closed.
     */
    addDeviceClose: 'add-device-close',

    // ── BottomPanel ────────────────────────────────────────────────
    /**
     * Bottom panel's "Script execution" tab button. Clicking it also
     * expands the panel if collapsed (per BottomPanel.tsx). Specs use
     * this to force ScriptPanel to mount — the bottom panel is
     * collapsed by default (localStorage empty in e2e), so
     * ScriptPanel's DOM is absent until this tab is clicked.
     */
    bottomTabScript: 'bottom-tab-script',
    /**
     * Bottom panel's "System logs" tab button. Same expand-on-click
     * behaviour as `bottomTabScript`. LogPanel's DOM is absent until
     * this tab is clicked — but the event buffer (`useLogs`, 100
     * lines) fills regardless, so a spec can click the button AFTER
     * triggering the flow it wants to observe.
     */
    bottomTabLog: 'bottom-tab-log',

    // ── LogPanel ───────────────────────────────────────────────────
    /**
     * Scroll container holding the rolling log-line list. Specs use
     * `getText()` on this to substring-match `[SYSTEM] / [ADB] / [ADB
     * ERROR]` lines. Log content itself is polyglot (Rust literals +
     * i18n-translated event lines + adb stdout) — never assert on
     * translated text; pin on IP substrings + fake-adb literals like
     * `cannot connect` / `Failed: could not pair`.
     */
    logPanelLines: 'log-panel-lines',
    /**
     * Terminal command input at the bottom of LogPanel. Enter runs the
     * command through `run_terminal_command`; the frontend echoes
     * `> <cmd>` into `logPanelLines` before the invoke completes and
     * then appends stdout on resolution — both are spec anchors.
     */
    terminalInput: 'terminal-input',

    // ── ScriptPanel ────────────────────────────────────────────────
    scriptList: 'script-list',
    scriptRunBtn: 'script-run-btn',
    /**
     * Stop button that replaces `scriptRunBtn` while a run is in
     * flight (`currentRun.status === 'running'`).
     */
    scriptStopBtn: 'script-stop-btn',
    scriptLog: 'script-log',

    // ── DeviceStream ───────────────────────────────────────────────
    /**
     * DeviceStream mirror-failure overlay. Rendered when
     * `startMirrorStream` rejects. Carries an extra
     * `data-error-kind="<AppErrorKind>"` attribute so specs can
     * distinguish binaryNotFound / spawnFailed / etc. from a bare
     * "something failed" without parsing the human-readable message.
     */
    mirrorError: 'mirror-error',

    // ── Reserved (declared, not yet emitted; awaiting a first-batch spec) ──
    // The following constants have NO `data-testid` in `src/` yet.
    // When you land the spec that needs one, EMIT the attribute in
    // the same commit — do not consume the constant while it's still
    // Reserved (the selector will silently return zero elements).
    //
    // - mirrorStartBtn / mirrorStopBtn / mirrorStatus — ControlPanel
    //   mirror surface; awaits a PR that covers a mirror flow beyond
    //   the current mirror-error overlay.
    // - groupPanelSelectAll / groupPanelClearSelection /
    //   groupPanelSelectedCount — DeviceGroupPanel selection controls;
    //   awaits a spec that asserts on group-membership state.
    // - alertToast — AlertHost toast surface; awaits a spec that
    //   observes an alert side-effect (e.g. scrcpy update banner).
    mirrorStartBtn: 'mirror-start-btn',
    mirrorStopBtn: 'mirror-stop-btn',
    mirrorStatus: 'mirror-status',
    groupPanelSelectAll: 'group-panel-select-all',
    groupPanelClearSelection: 'group-panel-clear',
    groupPanelSelectedCount: 'group-panel-selected-count',
    alertToast: 'alert-toast',
} as const;
