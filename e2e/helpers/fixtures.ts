/**
 * Per-spec fixture selection.
 *
 * # Contract
 *
 * fake-adb reads `METABOOK_E2E_FIXTURE` at every invocation (each `adb
 * …` shell-out is a new process — see
 * `e2e/fake-bins/fake-adb/src/main.rs::main`), so setting this env on
 * the tauri-driver child in `beforeSession` propagates all the way to
 * fake-adb through the inheritance chain
 * `tauri-driver → msedgedriver → metabook.exe → tokio Command`. No
 * per-spec driver restart is needed — WDIO already spawns a fresh
 * tauri-driver in `beforeSession` per spec file at `maxInstances: 1`.
 *
 * # Adding a new fixture
 *
 * A new fixture needs BOTH (a) a match arm in
 * `e2e/fake-bins/fake-adb/src/main.rs::devices_stdout` (or the
 * argv-specific branch it should affect) AND (b) an entry in
 * `SPEC_FIXTURE_MAP` below. Fixtures currently implemented in
 * fake-adb: `default`, `empty`, `one_offline`, `connect_fail`,
 * `pair_fail`.
 *
 * # Why filename-based
 *
 * A per-spec module export (`export const fixture = 'empty'` inside
 * each `.spec.ts`) was considered and rejected — WDIO's
 * `beforeSession` fires BEFORE Mocha loads the spec module, so it
 * cannot read a value the spec would set. The filename-based map is
 * evaluated at wdio config load time and needs no runtime import from
 * the spec.
 */

/** Map spec basename → METABOOK_E2E_FIXTURE value. */
export const SPEC_FIXTURE_MAP: Record<string, string> = {
    'boot.spec.ts':          'default',
    'mirror.spec.ts':        'default',
    'multi-script.spec.ts':  'default',
    'empty-grid.spec.ts':    'empty',
    'mixed-devices.spec.ts': 'one_offline',
    'connect-fail.spec.ts':  'connect_fail',
    'pair-fail.spec.ts':     'pair_fail',
    // PR-G3: `default` fixture is fake-adb's happy path — two online
    // devices, pair returns `Successfully paired`, connect returns
    // `connected to <ip>`, kill-server is silent-success, and
    // `adb devices` returns two rows for the terminal-cmd spec to
    // grep on. Listed explicitly (rather than relying on the
    // fallback) so future audits of the fixture map are exhaustive.
    'kill-adb.spec.ts':      'default',
    'terminal-cmd.spec.ts':  'default',
    'pair-success.spec.ts':  'default',
    // PR-F2 (stop-script): a positive-path script run needs the
    // mirror pipeline to progress past `locate_server_jar` so the
    // Rhai `sleep()` can execute. That requires a `scrcpy-server`
    // sibling file next to `scrcpy[.exe]` — see
    // `needsScrcpyServerStub()` for the file management, and the
    // fake-scrcpy `--listen` mode for the TCP peer.
    'stop-script.spec.ts':   'default',
};

/**
 * Resolve the fixture for a given spec file path (Windows or POSIX
 * separator). Unlisted specs fall back to `default` — same behaviour
 * as fake-adb's `unwrap_or_else(|_| "default")`.
 */
export function fixtureFor(specPath: string): string {
    const base = specPath.split(/[\\/]/).pop() ?? '';
    return SPEC_FIXTURE_MAP[base] ?? 'default';
}

/**
 * Specs where the fake scrcpy mirror pipeline must succeed past
 * `ScrcpyServer::locate` (needs a `scrcpy-server` sibling file next
 * to `scrcpy[.exe]`) and past the peek-probe (needs fake-adb's
 * `forward` verb to spawn a `fake-scrcpy --listen` peer).
 *
 * `mirror.spec.ts` deliberately asserts the OPPOSITE — that the
 * mirror-error overlay carries `data-error-kind="binaryNotFound"`,
 * which only fires when `locate_server_jar` fails. That spec
 * therefore requires the sibling file to be ABSENT.
 *
 * Kept as a set of spec basenames (not a boolean on the fixture
 * name) because the stub requirement is a **spec** property, not
 * a fixture property — two specs could share the `default` fake-adb
 * fixture but disagree on whether they need the mirror pipeline to
 * succeed. Today that's exactly the case: `pair-success.spec.ts`
 * uses `default` and expects mirror to fail silently (its LogPanel
 * assertion cares nothing about mirror), while `stop-script.spec.ts`
 * uses `default` and needs mirror to succeed.
 */
const SPECS_NEEDING_SCRCPY_SERVER_STUB = new Set<string>([
    'stop-script.spec.ts',
]);

export function needsScrcpyServerStub(specPath: string): boolean {
    const base = specPath.split(/[\\/]/).pop() ?? '';
    return SPECS_NEEDING_SCRCPY_SERVER_STUB.has(base);
}
