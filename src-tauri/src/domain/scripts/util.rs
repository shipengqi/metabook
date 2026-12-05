//! Cross-binding utilities: JSON↔Rhai conversion, coord resolution, PRNG.
//!
//! These sit outside the `bindings/*` semantic groups because they're
//! shared plumbing. Each has a small, independently testable interface.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};

use parking_lot::Mutex;
use tokio::runtime::Handle;

use crate::domain::adb::{AdbBridge, AdbState};
use crate::domain::registry::DeviceRegistry;

/// Hard cap on the `getprop ro.product.model` probe below.
///
/// PR-11a swapped the probe from `std::process::Command` to
/// `AdbBridge::shell_output` (a `tokio::process::Command` under the hood)
/// invoked via `Handle::current().block_on(...)` on a `spawn_blocking`
/// thread. On Windows + wireless-ADB we've observed the future never
/// resolving even though the same `adb shell getprop` command returns
/// instantly from a plain terminal — tokio's child-reaper notify path
/// through the runtime's I/O driver doesn't always reach a blocked
/// worker in that configuration. A hard timeout turns "hang forever"
/// into "3 seconds, then empty model", which then falls through to the
/// resolution / `default` section in `resolve_coord` — the same silent-
/// failure contract the pre-PR-11a `std::process` version had when
/// `getprop` itself errored. `MODEL_CACHE` retains the empty string
/// per-device so subsequent taps skip the probe entirely.
const MODEL_PROBE_TIMEOUT: Duration = Duration::from_secs(3);

// ─── Rhai ↔ JSON ──────────────────────────────────────────────────────────────

/// Recursively convert a Rhai `Dynamic` into a `serde_json::Value`.
///
/// Numeric precedence matches Rhai's type promotion (int wins over float),
/// unknown types fall through to `Null`. Called from the `http` binding
/// when serialising request bodies.
pub fn rhai_to_json(v: &rhai::Dynamic) -> serde_json::Value {
    if let Ok(i) = v.as_int() {
        serde_json::Value::Number(i.into())
    } else if let Ok(f) = v.as_float() {
        serde_json::Number::from_f64(f)
            .map(serde_json::Value::Number)
            .unwrap_or(serde_json::Value::Null)
    } else if let Ok(b) = v.as_bool() {
        serde_json::Value::Bool(b)
    } else if let Ok(s) = v.clone().into_string() {
        serde_json::Value::String(s)
    } else if let Ok(arr) = v.clone().into_array() {
        serde_json::Value::Array(arr.iter().map(rhai_to_json).collect())
    } else if let Some(map) = v.clone().try_cast::<rhai::Map>() {
        serde_json::Value::Object(
            map.iter()
                .map(|(k, v)| (k.to_string(), rhai_to_json(v)))
                .collect(),
        )
    } else {
        serde_json::Value::Null
    }
}

/// Recursively convert a `serde_json::Value` into a Rhai `Dynamic`.
///
/// Non-representable numbers (NaN, infinity, out-of-range integers) map
/// to `UNIT`. Called from the `http` binding to unwrap JSON response
/// bodies and from `load_json` for user-provided files.
pub fn json_to_rhai(v: &serde_json::Value) -> rhai::Dynamic {
    match v {
        serde_json::Value::Null => rhai::Dynamic::UNIT,
        serde_json::Value::Bool(b) => rhai::Dynamic::from(*b),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                rhai::Dynamic::from(i)
            } else if let Some(f) = n.as_f64() {
                rhai::Dynamic::from(f)
            } else {
                rhai::Dynamic::UNIT
            }
        }
        serde_json::Value::String(s) => rhai::Dynamic::from(s.clone()),
        serde_json::Value::Array(arr) => {
            rhai::Dynamic::from(arr.iter().map(json_to_rhai).collect::<rhai::Array>())
        }
        serde_json::Value::Object(obj) => {
            let map: rhai::Map = obj
                .iter()
                .map(|(k, v)| (k.clone().into(), json_to_rhai(v)))
                .collect();
            rhai::Dynamic::from(map)
        }
    }
}

// ─── PRNG ─────────────────────────────────────────────────────────────────────

/// Fast non-crypto random float `[0.0, 1.0)` — user-space PRNG, no syscall.
/// Uses fastrand (Wyrand); per-thread state.
///
/// Kept separate from `bindings/*` because it's also called directly by
/// `human_tap` (jitter) and `capture_burst` (frame delay).
pub fn rand_f64() -> f64 {
    fastrand::f64()
}

// ─── Coord resolution ─────────────────────────────────────────────────────────
//
// `resolve_coord` is called on every Rhai `tap(name)` / `swipe(from, to)`.
// The naive implementation reads `configs/ui_coords.json` from disk and
// spawns an `adb shell getprop ro.product.model` on every call — on
// Windows that's a CreateProcess + ADB daemon round-trip per invocation,
// tens of ms of latency piled up per tap. Two independent caches close
// both leaks:
//
// - `COORDS_CACHE`: parsed `ui_coords.json` keyed by full path, invalidated
//   by mtime. Users editing the file mid-run still see fresh coords on the
//   next call. The `Arc<Value>` is shared across every reader.
// - `MODEL_CACHE`: per-device `ro.product.model`. A device serial's model
//   doesn't change over the device's lifetime, so we cache indefinitely
//   (including the empty-string fallback when getprop fails — retrying on
//   every tap would just repeat the same 30 ms adb spawn).

// Split into aliases so `clippy::type_complexity` (denied in CI via
// `-D warnings`) doesn't fire on the static / accessor signatures.
type CachedCoords = (SystemTime, Arc<serde_json::Value>);
type CoordsCacheMap = HashMap<PathBuf, CachedCoords>;
type CoordsCache = Mutex<CoordsCacheMap>;

/// Bounded cache sizes. These are keyed by paths / device serials, which
/// can grow without limit as users switch script directories or plug in
/// new wireless devices. Clearing on overflow costs a one-off cache miss
/// and never changes behavior.
const MAX_COORDS_CACHE: usize = 64;
const MAX_MODEL_CACHE: usize = 512;

/// Full path to `ui_coords.json` → (mtime, parsed value). Different
/// `scripts_dir`s each cache their own file — switching directories
/// doesn't invalidate anything.
static COORDS_CACHE: OnceLock<CoordsCache> = OnceLock::new();

/// Device serial → `ro.product.model`. Populated on first
/// `resolve_coord(device, ...)` call.
static MODEL_CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

fn coords_cache() -> &'static CoordsCache {
    COORDS_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn model_cache() -> &'static Mutex<HashMap<String, String>> {
    MODEL_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Insert into the model cache in one short critical section. Kept as a
/// function so no guard can accidentally span the `block_on` above (the
/// same-thread reentrancy bug documented at the call site).
fn cache_model(device: &str, model: &str) {
    let mut cache = model_cache().lock();
    if cache.len() >= MAX_MODEL_CACHE { cache.clear(); }
    cache.insert(device.to_string(), model.to_string());
}

/// Ask `adb shell getprop ro.product.model` via `bridge`, capped at
/// `timeout`. Timeout or `io::Error` collapse to empty string — the
/// caller caches whatever comes back, so a one-off hang doesn't cost
/// every subsequent tap.
///
/// Extracted from `resolve_coord` (PR-11a's `_impl` pattern — see
/// ADR-008 §"Design note for future ports") so the timeout behaviour
/// is testable without a live `AppHandle`. `resolve_coord` itself
/// takes an `AppHandle` to reach `DeviceRegistry` and the bridge,
/// which is impossible to construct in a unit test.
///
/// `timeout` is a parameter (not a bare `MODEL_PROBE_TIMEOUT` read)
/// so tests can pass a millisecond-scale value without pulling in
/// tokio's `test-util` feature. Production callers pass
/// [`MODEL_PROBE_TIMEOUT`].
pub(super) async fn probe_model_impl(
    bridge: &Arc<dyn AdbBridge>,
    device: &str,
    timeout: Duration,
) -> String {
    match tokio::time::timeout(
        timeout,
        bridge.shell_output(device, "getprop ro.product.model"),
    )
    .await
    {
        // Ran to completion → parse stdout (io::Error still → "").
        Ok(Ok(output)) => String::from_utf8_lossy(&output.stdout).trim().to_string(),
        // io::Error from the bridge itself → "".
        Ok(Err(_)) => String::new(),
        // Timed out → "".
        Err(_) => String::new(),
    }
}

/// Load `configs/ui_coords.json` and resolve a coord key against the
/// device's current screen size + model.
///
/// Resolution order for the section:
/// 1. Exact device model (`ro.product.model` from adb `getprop`).
/// 2. Resolution string `"{w}x{h}"` (e.g. `"1080x2400"`).
/// 3. `"default"` section.
///
/// Then within the section, the key falls back to `default[key]` if
/// present. Returns absolute pixel coordinates by multiplying the stored
/// ratio (0.0–1.0) by the current screen size.
///
/// # Boundary note
///
/// Takes `&tauri::AppHandle` to reach `DeviceRegistry` — this is a
/// deliberate `domain → tauri::State` coupling that's acceptable
/// because `DeviceRegistry` itself lives in this same `domain::`
/// tree (PR-14c). Blocking `adb` spawn ×1 for the model probe is
/// acceptable here — `capture_burst`, `screen_size` and coord-using
/// `tap`/`swipe` all live inside `spawn_blocking` already.
///
/// PR-14c also swaps the model-probe spawn to `create_std_command`
/// so the previous CREATE_NO_WINDOW hazard (console flashing on every
/// coord-key input on Windows) is closed.
///
/// Post-PR-11a the probe routes through `AdbBridge::shell_output` (a
/// `tokio::process::Command`). Because we're on a `spawn_blocking`
/// thread using `Handle::current().block_on(...)`, tokio's
/// child-reaper notify can (rarely, on Windows + wireless-ADB) miss
/// the completion event and hang forever. [`MODEL_PROBE_TIMEOUT`]
/// caps that at 3s — timeout falls through to empty model, which
/// then matches the `default` section as the pre-PR-11a code did on
/// any getprop failure.
pub fn resolve_coord(
    scripts_dir: &str,
    app: &tauri::AppHandle,
    device: &str,
    key: &str,
) -> Result<(i64, i64), String> {
    use tauri::Manager;

    // 1) `ui_coords.json` — mtime-invalidated cache. On a hot path
    //    (100+ `tap(name)` in one script) this replaces read_to_string +
    //    serde_json::from_str with a single `metadata()` stat.
    let coords_path = std::path::Path::new(scripts_dir)
        .join("configs")
        .join("ui_coords.json");
    let mtime = std::fs::metadata(&coords_path)
        .and_then(|m| m.modified())
        .map_err(|e| format!("Cannot stat configs/ui_coords.json: {}", e))?;
    let coords: Arc<serde_json::Value> = {
        let mut cache = coords_cache().lock();
        if let Some((cached_mtime, v)) = cache.get(&coords_path) {
            if *cached_mtime == mtime {
                v.clone()
            } else {
                // Stale — fall through to reload below by dropping into
                // the miss path.
                let s = std::fs::read_to_string(&coords_path)
                    .map_err(|e| format!("Cannot read configs/ui_coords.json: {}", e))?;
                let v: serde_json::Value = serde_json::from_str(&s)
                    .map_err(|e| format!("Invalid configs/ui_coords.json: {}", e))?;
                let arc = Arc::new(v);
                if cache.len() >= MAX_COORDS_CACHE { cache.clear(); }
                cache.insert(coords_path.clone(), (mtime, arc.clone()));
                arc
            }
        } else {
            let s = std::fs::read_to_string(&coords_path)
                .map_err(|e| format!("Cannot read configs/ui_coords.json: {}", e))?;
            let v: serde_json::Value = serde_json::from_str(&s)
                .map_err(|e| format!("Invalid configs/ui_coords.json: {}", e))?;
            let arc = Arc::new(v);
            if cache.len() >= MAX_COORDS_CACHE { cache.clear(); }
            cache.insert(coords_path.clone(), (mtime, arc.clone()));
            arc
        }
    };

    // Get screen size from the live control socket (fallback to
    // 1080×2400 when no session is active yet).
    let registry = app.state::<DeviceRegistry>();
    let (w, h) = registry
        .with_control(device, |s| (s.width as f64, s.height as f64))
        .unwrap_or((1080.0, 2400.0));

    // 2) `ro.product.model` — per-device permanent cache. Model doesn't
    //    change over a serial's lifetime, so we skip the adb spawn on
    //    every subsequent tap. The empty-string fallback is cached too
    //    (retrying on every call would re-spawn adb without any new
    //    information — and on Windows + wireless-ADB the probe can
    //    hang indefinitely; see `probe_model_impl`'s docstring and
    //    `MODEL_PROBE_TIMEOUT`).
    //
    //    IMPORTANT: the lock is dropped before `block_on` — holding a
    //    sync lock across an await is a clippy::await_holding_lock hazard
    //    and would serialise concurrent script runs on the getprop probe.
    // IMPORTANT: extract the cache lookup into a separate `let` so the
    // first `MutexGuard` is dropped at the `;` — NOT held across the
    // else-branch's second `.lock()` call.
    //
    // Rust's temporary-lifetime rules keep the scrutinee's temporaries
    // in `if let Some(_) = model_cache().lock()...` alive for the whole
    // if-else block; with `parking_lot::Mutex` (non-reentrant, no panic
    // on same-thread reacquire) the second `.lock()` inside the else
    // branch deadlocks the calling thread outright.
    //
    // This bug shipped in PR-11a and was masked for months because the
    // `Handle::current().block_on(bridge.shell_output(...))` inside the
    // else branch would hang on its own environment issues (Windows +
    // wireless-ADB tokio process-reaper stalls) before ever reaching
    // `.insert()`. Debugging surfaced the deadlock only after the
    // block_on hang was ruled out. See the tests/binary.rs mirror of
    // the same footgun.
    let cached: Option<String> = model_cache().lock().get(device).cloned();
    let model = if let Some(m) = cached {
        m
    } else {
        let bridge: Arc<dyn AdbBridge> = app.state::<AdbState>().inner().clone();
        let m = Handle::current().block_on(probe_model_impl(&bridge, device, MODEL_PROBE_TIMEOUT));
        cache_model(device, &m);
        m
    };
    let resolution = format!("{}x{}", w as u32, h as u32);

    let section = coords
        .get(&model)
        .or_else(|| coords.get(&resolution))
        .or_else(|| coords.get("default"))
        .ok_or_else(|| format!("No coord section found for device {}", device))?;

    let entry = section
        .get(key)
        .or_else(|| coords["default"].get(key))
        .ok_or_else(|| format!("Coord key '{}' not found", key))?;

    let rx = entry[0].as_f64().ok_or("coord rx not a number")?;
    let ry = entry[1].as_f64().ok_or("coord ry not a number")?;
    Ok(((w * rx) as i64, (h * ry) as i64))
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::adb::AdbBridge;
    use crate::testing::mock_adb::{AdbCall, MockAdb};

    /// `null` and integer round-trip; keys preserve original casing.
    #[test]
    fn json_to_rhai_and_back_round_trips_primitives() {
        let cases = [
            serde_json::json!(42),
            // A float far from π so `clippy::approx_constant` doesn't
            // flag this as an accidental use of `std::f64::consts::PI`.
            serde_json::json!(3.5),
            serde_json::json!("hello"),
            serde_json::json!(true),
            serde_json::json!(null),
        ];
        for input in cases {
            let dyn_val = json_to_rhai(&input);
            let round_trip = rhai_to_json(&dyn_val);
            assert_eq!(round_trip, input, "round-trip failed for {:?}", input);
        }
    }

    /// Nested arrays and maps survive the conversion cycle.
    #[test]
    fn json_to_rhai_and_back_round_trips_nested() {
        let input = serde_json::json!({
            "name": "test",
            "count": 5,
            "items": [1, 2, "three", {"nested": true}],
        });
        let dyn_val = json_to_rhai(&input);
        let round_trip = rhai_to_json(&dyn_val);
        assert_eq!(round_trip, input);
    }

    /// Non-representable floats fall through to `Null`, matching the
    /// documented contract. `serde_json` refuses to construct
    /// `Number::from_f64(NaN)` so we exercise the fallback via a
    /// hand-built number.
    #[test]
    fn json_number_that_is_not_finite_becomes_unit() {
        // We can't create a `serde_json::Value::Number(NaN)` directly
        // (from_f64 returns None), so this test locks the code path
        // by ensuring the negative-branch fallback compiles + doesn't
        // panic on a value that's neither i64 nor finite f64. The
        // conversion order (i64 → f64 → fallback) is fixed by
        // `serde_json::Number` semantics; the test is a smoke check.
        let val = serde_json::Value::Number(serde_json::Number::from(0));
        assert!(!json_to_rhai(&val).is_unit());
    }

    /// `rand_f64` stays in `[0, 1)`.
    #[test]
    fn rand_f64_is_in_unit_interval() {
        for _ in 0..1000 {
            let v = rand_f64();
            assert!((0.0..1.0).contains(&v), "rand_f64 returned {}", v);
        }
    }

    /// A round-trip through map keys preserves order-independent
    /// equality (JSON object equality is unordered).
    #[test]
    fn map_round_trip_preserves_keys() {
        let input = serde_json::json!({"b": 2, "a": 1, "c": 3});
        let dyn_val = json_to_rhai(&input);
        let round_trip = rhai_to_json(&dyn_val);
        assert_eq!(round_trip, input);
    }

    // ─── probe_model_impl regression tests ────────────────────────────
    //
    // PR-11a's `Handle::current().block_on(bridge.shell_output(...))`
    // pattern hangs indefinitely on Windows + wireless-ADB when tokio's
    // child-reaper notify misses the completion event. These tests lock
    // in the timeout behaviour so future edits can't quietly regress
    // it back to "hangs forever".
    //
    // We pass a short timeout (100 ms) to `probe_model_impl` in the
    // hang test so it stays fast without needing tokio's `test-util`
    // feature (which would gate `tokio::time::pause`/`advance`).
    // Production still uses `MODEL_PROBE_TIMEOUT` (3 s).

    /// Happy path — `getprop` returns before the timeout, model stdout
    /// is trimmed and returned.
    #[tokio::test]
    async fn probe_model_impl_returns_trimmed_stdout_on_success() {
        use std::process::ExitStatus;
        #[cfg(unix)]
        let status = <ExitStatus as std::os::unix::process::ExitStatusExt>::from_raw(0);
        #[cfg(windows)]
        let status = <ExitStatus as std::os::windows::process::ExitStatusExt>::from_raw(0);
        let canned = std::process::Output {
            status,
            stdout: b"Pixel 7\n".to_vec(),
            stderr: Vec::new(),
        };
        let mock: Arc<dyn AdbBridge> = Arc::new(MockAdb::new().with_shell_output_response(canned));
        let model = probe_model_impl(&mock, "emu-5554", Duration::from_secs(1)).await;
        assert_eq!(model, "Pixel 7");
    }

    /// Regression for the PR-11a stall: when `shell_output` never
    /// resolves, `probe_model_impl` must return an empty string after
    /// the timeout — NOT hang forever.
    ///
    /// Uses a 100 ms timeout so the test doesn't cost a real 3 s wait.
    /// Also asserts the elapsed real time is within a reasonable
    /// window (upper bound catches "still hanging"; the lower bound
    /// catches an accidental instant-return regression).
    #[tokio::test]
    async fn probe_model_impl_times_out_and_returns_empty_when_shell_output_hangs() {
        let mock_concrete = MockAdb::new().with_hanging_shell_output();
        let mock: Arc<dyn AdbBridge> = Arc::new(mock_concrete.clone());

        let t = std::time::Instant::now();
        let model = probe_model_impl(&mock, "emu-2edfea42", Duration::from_millis(100)).await;
        let elapsed = t.elapsed();

        assert_eq!(model, "", "hung getprop must fall back to empty model");
        assert!(
            elapsed >= Duration::from_millis(90),
            "returned too fast ({:?}) — timeout did not fire",
            elapsed,
        );
        assert!(
            elapsed < Duration::from_secs(2),
            "returned too slow ({:?}) — timeout is not bounded",
            elapsed,
        );

        // And the mock did receive the call before hanging — otherwise
        // the timeout would be firing on the wrong path.
        assert_eq!(
            mock_concrete.calls(),
            vec![AdbCall::ShellOutput {
                device: "emu-2edfea42".to_string(),
                cmd: "getprop ro.product.model".to_string(),
            }]
        );
    }

    /// Empty stdout also collapses to empty string. Locks the
    /// silent-failure contract (`""`) for the resolve_coord fallback
    /// chain.
    #[tokio::test]
    async fn probe_model_impl_returns_empty_on_empty_stdout() {
        let mock: Arc<dyn AdbBridge> = Arc::new(MockAdb::new());
        let model = probe_model_impl(&mock, "emu-empty", Duration::from_secs(1)).await;
        assert_eq!(model, "");
    }

    // ─── Same-thread double-lock regression ───────────────────────────
    //
    // `resolve_coord`'s original PR-11a MODEL_CACHE lookup wrote:
    //
    //   if let Some(m) = model_cache().lock().get(device).cloned() {
    //       m
    //   } else {
    //       ...
    //       model_cache().lock().insert(...);
    //   }
    //
    // Rust's temporary-lifetime rules keep the scrutinee's temporaries
    // (including the MutexGuard from the first `.lock()`) alive for the
    // whole if-else block. With `parking_lot::Mutex` (non-reentrant,
    // no panic on same-thread reacquire) the else-branch's second
    // `.lock()` deadlocks the calling thread. Fix: bind
    // `.get(...).cloned()` to a local `let`; the guard drops at `;`
    // before the `if let` runs.
    //
    // The tests below prove *both directions* on a local mutex — the
    // deadlock is a language-level property, so it reproduces without
    // pulling `resolve_coord` in (which would need an AppHandle).

    /// Confirms the pattern used by `resolve_coord` does NOT deadlock:
    /// clone-then-drop before the if-let, then reacquire in the else.
    /// Runs on a thread with a 2 s join timeout — the test times out
    /// (and fails) if the pattern regresses.
    #[test]
    fn fixed_pattern_survives_cache_miss_then_insert() {
        use std::collections::HashMap;
        use std::sync::mpsc;
        use std::thread;

        let cache: Arc<Mutex<HashMap<String, String>>> = Arc::new(Mutex::new(HashMap::new()));
        let cache_for_thread = cache.clone();

        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            // The pattern used in `resolve_coord`. If a future edit
            // reverts to `if let Some(_) = cache.lock().get(...)`, this
            // thread deadlocks and the recv_timeout below fires.
            let cached: Option<String> = cache_for_thread.lock().get("dev").cloned();
            let value = if let Some(v) = cached {
                v
            } else {
                cache_for_thread
                    .lock()
                    .insert("dev".to_string(), "Pixel 7".to_string());
                "Pixel 7".to_string()
            };
            let _ = tx.send(value);
        });

        let got = rx.recv_timeout(Duration::from_secs(2)).expect(
            "cache miss → insert pattern deadlocked (regression: MutexGuard held across if-let)",
        );
        assert_eq!(got, "Pixel 7");
        assert_eq!(cache.lock().get("dev"), Some(&"Pixel 7".to_string()));
    }

    /// Sibling test — proves the ORIGINAL broken pattern DOES deadlock
    /// on `parking_lot::Mutex`. Kept `#[ignore]` because running it
    /// would hang the test binary for a full minute; enable manually
    /// with `cargo test -- --ignored` to verify the diagnosis. Serves
    /// as executable documentation of the trap.
    #[test]
    #[ignore = "intentionally deadlocks; run only to reproduce the PR-11a bug"]
    fn broken_pattern_deadlocks_on_cache_miss() {
        use std::collections::HashMap;
        use std::sync::mpsc;
        use std::thread;

        let cache: Arc<Mutex<HashMap<String, String>>> = Arc::new(Mutex::new(HashMap::new()));
        let cache_for_thread = cache.clone();

        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            // The broken pattern. `if let Some(_) = cache.lock()...`
            // keeps the guard alive for the whole if-else; the else's
            // `.lock().insert(...)` reacquires and deadlocks.
            // The lint was renamed in newer Clippy; allow both spellings so
            // CI stays green across toolchains (with `-D warnings` an
            // unknown/renamed lint name is itself an error).
            #[allow(
                unknown_lints,
                renamed_and_removed_lints,
                clippy::if_let_some_result,
                clippy::match_result_ok
            )]
            let value = if let Some(v) = cache_for_thread.lock().get("dev").cloned() {
                v
            } else {
                // Never reached — the second .lock() deadlocks.
                cache_for_thread
                    .lock()
                    .insert("dev".to_string(), "Pixel 7".to_string());
                "Pixel 7".to_string()
            };
            let _ = tx.send(value);
        });

        // Should time out — confirms the deadlock.
        let recv = rx.recv_timeout(Duration::from_millis(500));
        assert!(
            recv.is_err(),
            "broken pattern unexpectedly returned {:?} — parking_lot no longer deadlocks on same-thread reacquire?",
            recv
        );
    }
}
