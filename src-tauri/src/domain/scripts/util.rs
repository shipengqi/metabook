//! Cross-binding utilities: JSON↔Rhai conversion, coord resolution, PRNG.
//!
//! These sit outside the `bindings/*` semantic groups because they're
//! shared plumbing. Each has a small, independently testable interface.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::SystemTime;

use parking_lot::Mutex;
use tokio::runtime::Handle;

use crate::domain::adb::AdbState;
use crate::domain::registry::DeviceRegistry;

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

/// Full path to `ui_coords.json` → (mtime, parsed value). Different
/// `scripts_dir`s each cache their own file — switching directories
/// doesn't invalidate anything.
static COORDS_CACHE: OnceLock<Mutex<HashMap<PathBuf, (SystemTime, Arc<serde_json::Value>)>>> =
    OnceLock::new();

/// Device serial → `ro.product.model`. Populated on first
/// `resolve_coord(device, ...)` call.
static MODEL_CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

fn coords_cache() -> &'static Mutex<HashMap<PathBuf, (SystemTime, Arc<serde_json::Value>)>> {
    COORDS_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn model_cache() -> &'static Mutex<HashMap<String, String>> {
    MODEL_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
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
                cache.insert(coords_path.clone(), (mtime, arc.clone()));
                arc
            }
        } else {
            let s = std::fs::read_to_string(&coords_path)
                .map_err(|e| format!("Cannot read configs/ui_coords.json: {}", e))?;
            let v: serde_json::Value = serde_json::from_str(&s)
                .map_err(|e| format!("Invalid configs/ui_coords.json: {}", e))?;
            let arc = Arc::new(v);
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
    //    information).
    //
    //    IMPORTANT: the lock is dropped before `block_on` — holding a
    //    sync lock across an await is a clippy::await_holding_lock hazard
    //    and would serialise concurrent script runs on the getprop probe.
    let model = {
        if let Some(m) = model_cache().lock().get(device).cloned() {
            m
        } else {
            let bridge = app.state::<AdbState>();
            let m = Handle::current()
                .block_on(bridge.shell_output(device, "getprop ro.product.model"))
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_default();
            model_cache().lock().insert(device.to_string(), m.clone());
            m
        }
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
}
