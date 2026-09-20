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
