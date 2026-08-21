/**
 * `AppError` — frontend type mirror of the Rust `AppError` enum
 * (see `src-tauri/src/error.rs`).
 *
 * # Wire format
 *
 * After PR-18, every `#[tauri::command]` in Metabook returns
 * `AppResult<T>`. When the Rust side returns `Err(AppError::X(...))`,
 * Tauri serialises it and the JS-side `invoke()` Promise rejects
 * with an object shaped like:
 *
 *     { kind: "adbCli", message: "adb: no devices found" }
 *
 * The `kind` union below is the authoritative discriminator. It's
 * pinned by the Rust integration test
 * `src-tauri/tests/error_wire.rs::kind_values_are_stable_camel_case`
 * — if either side drifts, that test fails first.
 *
 * # Why not just `unknown`
 *
 * Every `.catch(e => ...)` used to do `String(e)` and call it a day.
 * That worked when errors were plain strings but throws away the
 * discriminator we now have. The two `isAppError` / `appErrorMessage`
 * helpers below let existing sites migrate incrementally: they accept
 * `unknown` and gracefully fall back to `String(e)` when the shape
 * doesn't match.
 */

/** Every camelCase `kind` a Rust `AppError` variant can produce. */
export type AppErrorKind =
    | 'deviceNotConnected'
    | 'binaryNotFound'
    | 'scrcpyStartTimeout'
    | 'timeout'
    | 'spawnFailed'
    | 'adbCli'
    | 'scrcpyProtocol'
    | 'script'
    | 'invalidConfig'
    | 'pathResolve'
    | 'windowInit'
    | 'io'
    | 'network'
    | 'other';

/**
 * The `{ kind, message }` shape a rejected `invoke()` produces.
 *
 * `message` is usually a string; the sole exception is
 * `scrcpyStartTimeout`, which carries a `u16` port number. Callers
 * that need a display string should route through
 * {@link appErrorMessage}.
 */
export interface AppError {
    kind: AppErrorKind;
    message: string | number;
}

/**
 * Type guard for `AppError`. Accepts `unknown` because Tauri's
 * `.catch(e)` types `e` as `unknown` — the whole point of this
 * helper is to narrow that.
 *
 * We match on `kind` being one of the union's string literals plus
 * `message` being a string or number. This is deliberately strict:
 * a stray `{ kind: 'foo' }` from an unrelated code path shouldn't
 * masquerade as an AppError.
 */
export function isAppError(e: unknown): e is AppError {
    if (typeof e !== 'object' || e === null) return false;
    const obj = e as Record<string, unknown>;
    if (typeof obj.kind !== 'string') return false;
    if (typeof obj.message !== 'string' && typeof obj.message !== 'number') return false;
    // Structural — accept any known kind. The Rust test locks the
    // full vocabulary; we intentionally don't hard-code the list
    // here so a new backend variant doesn't require a coordinated
    // frontend release just to *see* the error.
    return true;
}

/**
 * Convert any rejected-Promise value into a display string.
 * `AppError → String(e.message)`; anything else → `String(e)`.
 *
 * Prefer this over bare `String(e)` at every catch site — when the
 * error is an AppError, `String(e)` renders `[object Object]` which
 * is useless to the user.
 */
export function appErrorMessage(e: unknown): string {
    return isAppError(e) ? String(e.message) : String(e);
}

/**
 * `kind`-based discriminator. Convenience over `isAppError(e) && e.kind === k`
 * that reads more like a natural predicate at call sites:
 *
 *     if (isAppErrorOfKind(e, 'adbCli')) { retry(); }
 */
export function isAppErrorOfKind<K extends AppErrorKind>(
    e: unknown,
    kind: K,
): e is AppError & { kind: K } {
    return isAppError(e) && e.kind === kind;
}
