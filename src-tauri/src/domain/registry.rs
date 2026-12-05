//! `DeviceRegistry` — the merged, typed device-state registry.
//!
//! # Why this module exists
//!
//! Before PR-14 the backend carried four independent Tauri-managed
//! `parking_lot::Mutex<HashMap<Serial, T>>` states:
//!
//! - `ScrcpyState.processes` — `Child` processes keyed with a
//!   prefix-string category (`__mirror__<serial>` / `__headless__<serial>`).
//! - `ControlState.sockets` — `ControlSocket` values.
//! - `MirrorState.streams` — `MirrorStreamEntry` (cancel token +
//!   type-erased `notify_preempted` callback).
//! - `ScriptState.runs` — `CancellationToken` per Rhai run.
//!
//! Cleanup paths locked four mutexes serially and the `__mirror__` /
//! `__headless__` prefix strings were a load-bearing implementation
//! detail. `DeviceRegistry` folds the three device-scoped states
//! (`ScrcpyState`, `ControlState`, `MirrorState`) into one keyed by
//! bare serial, with two explicit `Option<Child>` slots replacing the
//! prefix scheme. The former `ScriptState` lives on as `ScriptRuns` in
//! `crate::domain::scripts::state` — deliberately outside the registry
//! because a script run isn't a per-device concept (one `run_id` spans
//! N devices; see plan §B4).
//!
//! # This PR (PR-14a) is dormant
//!
//! The type is defined and unit-tested here, but NO command uses it
//! and it is NOT `app.manage()`-registered. That happens in PR-14b
//! (register + shadow drain), then PR-14c..e migrate `commands/*`.
//!
//! # Lock discipline
//!
//! Every public method drops its `parking_lot::Mutex` guard **before**
//! any `.await`. `evict_and_shutdown` is `async` but internally takes
//! all needed items under one short critical section, drops the guard,
//! then awaits on the owned values. Enforced by clippy
//! `await_holding_lock` + `clippy.toml`'s `await-holding-invalid-types`
//! that covers `parking_lot::Mutex` explicitly.
//!
//! # Type-erasure invariant
//!
//! `MirrorSlotEntry.notify_preempted` is
//! `Option<Box<dyn FnOnce() + Send + 'static>>` on purpose:
//! `FramePayload` (defined in `commands/mirror.rs`) must not leak
//! into this domain module.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use tokio::process::Child;
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};
use tokio_util::sync::CancellationToken;

use crate::domain::adb::AdbBridge;
use crate::domain::control_cleanup::{kill_scrcpy_child, remove_forward};
use crate::scrcpy::control_socket::ControlSocket;

/// Upper bound for cached per-device start mutexes. Entries with no
/// outstanding guard are pruned when this is exceeded.
const MAX_START_LOCKS: usize = 256;

/// Per-device stream registration — was `crate::MirrorStreamEntry`
/// in `lib.rs` pre-PR-14. Renamed to `MirrorSlotEntry` here because
/// it now lives inside a `DeviceSlot`.
///
/// - `token` cancels the read/decode loop.
/// - `notify_preempted` is a one-shot callback that a new stream fires
///   just before it takes over, so the old consumer (e.g. a card
///   preview) knows it lost the stream. Type-erased so this module
///   doesn't depend on `FramePayload`.
pub struct MirrorSlotEntry {
    pub token: CancellationToken,
    pub notify_preempted: Option<Box<dyn FnOnce() + Send + 'static>>,
}

/// Everything the app knows about a single device.
///
/// The two `Option<Child>` fields carry the two-slot invariant that was
/// previously encoded in `__mirror__<serial>` / `__headless__<serial>`
/// prefix keys. `runner.rs`'s "MUST NOT be simplified" comment still
/// applies — do not fold the two children into one slot.
#[derive(Default)]
pub struct DeviceSlot {
    pub mirror_server: Option<Child>,
    pub headless_server: Option<Child>,
    pub control: Option<ControlSocket>,
    pub stream: Option<MirrorSlotEntry>,
}

impl DeviceSlot {
    /// True if every field is empty. Used to prune empty entries from
    /// the registry after eviction.
    fn is_empty(&self) -> bool {
        self.mirror_server.is_none()
            && self.headless_server.is_none()
            && self.control.is_none()
            && self.stream.is_none()
    }
}

bitflags::bitflags! {
    /// Selector for `DeviceRegistry::evict_and_shutdown`. Combine with
    /// `|` (e.g. `CONTROL | HEADLESS_SERVER` for a `disconnect_control`
    /// call site).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct CleanupScope: u8 {
        const CONTROL         = 0b0001;
        const MIRROR_SERVER   = 0b0010;
        const HEADLESS_SERVER = 0b0100;
        const STREAM          = 0b1000;
        const ALL             = 0b1111;
    }
}

/// Structured report of what `evict_and_shutdown` actually found and
/// tore down. Useful for logging and assertions in migrated cleanup
/// paths ("we expected there to be a headless child, was there?").
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CleanupReport {
    pub had_control: bool,
    pub had_mirror_server: bool,
    pub had_headless_server: bool,
    pub had_stream: bool,
}

/// Central, typed, per-device state store.
///
/// Cheap to clone — every field is `Arc`-owned. Command handlers hold
/// `tauri::State<'_, DeviceRegistry>` and treat the type as a handle.
#[derive(Clone, Default)]
pub struct DeviceRegistry {
    inner: Arc<Mutex<HashMap<String, DeviceSlot>>>,
    /// Per-device async lock for multi-step operations that must be
    /// atomic (e.g. `start_mirror_stream`: preempt old stream → evict
    /// old server → spawn new server → insert). Without it, two
    /// concurrent starts for the same serial interleave: the second
    /// evicts the first's server before it can read the codec id, so
    /// the first fails with `read codec id: early eof` and surfaces a
    /// spurious 「镜像不可用」 even though the second succeeded.
    /// One mutex per serial so different devices start in parallel.
    start_locks: Arc<Mutex<HashMap<String, Arc<AsyncMutex<()>>>>>,
}

impl DeviceRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Acquire the per-device start lock. The returned guard must be
    /// held across the whole multi-step start sequence and dropped
    /// (including on error paths) before returning. Async (not
    /// parking_lot) because the critical section contains `.await`s.
    pub async fn lock_start(&self, serial: &str) -> OwnedMutexGuard<()> {
        let mutex = {
            let mut locks = self.start_locks.lock();
            // Wireless devices can come and go with fresh serials/IP:port
            // values. Drop idle locks so the map cannot grow forever.
            // `lock_owned` clones the Arc into the guard, so an entry with
            // strong_count > 1 is still in use — removing it would let a
            // second caller start a parallel server for the same device.
            if locks.len() > MAX_START_LOCKS {
                locks.retain(|_, arc| Arc::strong_count(arc) > 1);
            }
            locks
                .entry(serial.to_string())
                .or_insert_with(|| Arc::new(AsyncMutex::new(())))
                .clone()
        };
        mutex.lock_owned().await
    }

    // ── Control socket ─────────────────────────────────────────────────

    /// Insert or replace the control socket for `serial`. Returns any
    /// previously-registered socket so the caller can decide whether to
    /// close it explicitly (matches the current `HashMap::insert` shape
    /// in `mirror.rs:218` / `mirror.rs:611`).
    pub fn insert_control(&self, serial: &str, socket: ControlSocket) -> Option<ControlSocket> {
        let mut map = self.inner.lock();
        map.entry(serial.to_string())
            .or_default()
            .control
            .replace(socket)
    }

    /// Remove the control socket for `serial` (matches the current
    /// `HashMap::remove` shape). Prunes the slot if it's now empty.
    pub fn take_control(&self, serial: &str) -> Option<ControlSocket> {
        let mut map = self.inner.lock();
        let socket = map.get_mut(serial).and_then(|s| s.control.take());
        prune_if_empty(&mut map, serial);
        socket
    }

    pub fn has_control(&self, serial: &str) -> bool {
        let map = self.inner.lock();
        map.get(serial)
            .map(|s| s.control.is_some())
            .unwrap_or(false)
    }

    /// Semantic alias for `take_control` used by the background
    /// reader/writer tasks in `mirror.rs`. Named to make the intent
    /// ("this task saw a TCP close, tear my own entry down") explicit
    /// at the call site.
    pub fn evict_control(&self, serial: &str) -> Option<ControlSocket> {
        self.take_control(serial)
    }

    /// Read-only borrow of a `ControlSocket`'s fields via a closure.
    /// Typical use: pluck `(width, height, tx.clone())`-shaped tuples.
    /// The
    /// closure runs while the lock is held — do NOT call `.await`
    /// inside it. Returns `None` if no socket is registered.
    ///
    /// Used by `send_touch` / `send_swipe` / `send_text` / `send_key`
    /// (PR-14d) and `broadcast_input` / `get_stream_size` /
    /// `reset_device_video` (PR-14c) to read a few fields without
    /// having to take-and-reinsert (which would race).
    pub fn with_control<F, R>(&self, serial: &str, f: F) -> Option<R>
    where
        F: FnOnce(&ControlSocket) -> R,
    {
        let map = self.inner.lock();
        map.get(serial).and_then(|s| s.control.as_ref()).map(f)
    }

    // ── scrcpy Child processes ─────────────────────────────────────────

    pub fn insert_mirror_child(&self, serial: &str, child: Child) -> Option<Child> {
        let mut map = self.inner.lock();
        map.entry(serial.to_string())
            .or_default()
            .mirror_server
            .replace(child)
    }

    pub fn take_mirror_child(&self, serial: &str) -> Option<Child> {
        let mut map = self.inner.lock();
        let child = map.get_mut(serial).and_then(|s| s.mirror_server.take());
        prune_if_empty(&mut map, serial);
        child
    }

    pub fn has_mirror_child(&self, serial: &str) -> bool {
        let map = self.inner.lock();
        map.get(serial)
            .map(|s| s.mirror_server.is_some())
            .unwrap_or(false)
    }

    pub fn insert_headless_child(&self, serial: &str, child: Child) -> Option<Child> {
        let mut map = self.inner.lock();
        map.entry(serial.to_string())
            .or_default()
            .headless_server
            .replace(child)
    }

    pub fn take_headless_child(&self, serial: &str) -> Option<Child> {
        let mut map = self.inner.lock();
        let child = map.get_mut(serial).and_then(|s| s.headless_server.take());
        prune_if_empty(&mut map, serial);
        child
    }

    // ── Stream slot ────────────────────────────────────────────────────

    /// Insert or replace the mirror-stream entry. Returns the previous
    /// entry (if any). Caller is responsible for firing the returned
    /// entry's `notify_preempted` callback outside the lock — this
    /// method does NOT fire it.
    pub fn insert_stream(&self, serial: &str, entry: MirrorSlotEntry) -> Option<MirrorSlotEntry> {
        let mut map = self.inner.lock();
        map.entry(serial.to_string())
            .or_default()
            .stream
            .replace(entry)
    }

    /// Remove the stream slot. Caller runs `notify_preempted()` and
    /// emits `stream-released` outside the lock — the split preserves
    /// the `stop_mirror_stream` (no emit) vs `cleanup_device_stream`
    /// (emit + notify) behaviour difference.
    pub fn take_stream(&self, serial: &str) -> Option<MirrorSlotEntry> {
        let mut map = self.inner.lock();
        let entry = map.get_mut(serial).and_then(|s| s.stream.take());
        prune_if_empty(&mut map, serial);
        entry
    }

    // ── Composite cleanup ──────────────────────────────────────────────

    /// Take everything selected by `scope` under one short critical
    /// section, drop the lock, then run the async teardown (adb forward
    /// removal, child kill+wait) on the owned values.
    ///
    /// Returns a `CleanupReport` describing what was actually present
    /// and torn down — useful for `debug_assert!(report.had_control)`-
    /// style regression checks in migrated call sites.
    ///
    /// `remove_forward` is called only if `CleanupScope::CONTROL` was
    /// selected AND a socket was actually present (using its cached
    /// `forward_port`). Errors from `remove_forward` and
    /// `kill_scrcpy_child` are swallowed per the existing PR-13 helper
    /// contract.
    ///
    /// # PR-11a: `bridge` parameter
    ///
    /// The `bridge` argument is the process-wide `Arc<dyn AdbBridge>`
    /// held in Tauri State. Threading it through here severs the last
    /// `domain → commands` reach-in for adb operations (the previous
    /// version called `remove_forward(&socket.adb_path, ...)`, which
    /// spawned `adb` via `commands::create_command` — banned by
    /// `tests/command_surface.rs::no_domain_reverse_deps_on_adb_command_helpers`).
    pub async fn evict_and_shutdown(
        &self,
        bridge: &Arc<dyn AdbBridge>,
        serial: &str,
        scope: CleanupScope,
    ) -> CleanupReport {
        // Take all selected items under one lock.
        let (control, mirror_child, headless_child, stream) = {
            let mut map = self.inner.lock();
            let slot = match map.get_mut(serial) {
                Some(s) => s,
                None => return CleanupReport::default(),
            };
            let control = if scope.contains(CleanupScope::CONTROL) {
                slot.control.take()
            } else {
                None
            };
            let mirror_child = if scope.contains(CleanupScope::MIRROR_SERVER) {
                slot.mirror_server.take()
            } else {
                None
            };
            let headless_child = if scope.contains(CleanupScope::HEADLESS_SERVER) {
                slot.headless_server.take()
            } else {
                None
            };
            let stream = if scope.contains(CleanupScope::STREAM) {
                slot.stream.take()
            } else {
                None
            };
            prune_if_empty(&mut map, serial);
            (control, mirror_child, headless_child, stream)
        };
        // Lock is dropped. Everything below is safe to `.await`.

        let report = CleanupReport {
            had_control: control.is_some(),
            had_mirror_server: mirror_child.is_some(),
            had_headless_server: headless_child.is_some(),
            had_stream: stream.is_some(),
        };

        // `stream` is dropped; caller was expected to fire
        // `notify_preempted` first if they wanted that side effect
        // (that's what `take_stream` + explicit call is for). Dropping
        // here just runs the boxed closure's Drop, which is a no-op
        // for `Box<dyn FnOnce()>`.
        drop(stream);

        if let Some(socket) = control {
            // PR-11b: `ControlSocket.adb_path` is gone; the bridge in
            // Tauri State owns the path. Only `forward_port` is read
            // off the socket now.
            remove_forward(bridge, serial, socket.forward_port).await;
        }
        // Kill children concurrently — they're independent scrcpy-server
        // processes. `kill_scrcpy_child(None)` is a no-op.
        let (m, h) = tokio::join!(
            kill_scrcpy_child(mirror_child),
            kill_scrcpy_child(headless_child),
        );
        let _ = (m, h);

        report
    }

    // ── Sync drain (on_window_event path) ──────────────────────────────

    /// Return every `Child` process across all slots, emptying them.
    /// **Sync** — callable from `tauri::WindowEvent::Destroyed` closures
    /// (which are NOT async). Caller invokes `.start_kill()` on each
    /// returned child; the destructor takes it from there.
    ///
    /// After this call, every slot has `mirror_server = None` and
    /// `headless_server = None`; other fields are untouched.
    pub fn drain_all_children_sync(&self) -> Vec<Child> {
        let mut map = self.inner.lock();
        let mut children = Vec::new();
        for slot in map.values_mut() {
            if let Some(c) = slot.mirror_server.take() {
                children.push(c);
            }
            if let Some(c) = slot.headless_server.take() {
                children.push(c);
            }
        }
        // Prune all now-empty slots.
        map.retain(|_, s| !s.is_empty());
        children
    }

    /// Snapshot of every currently-registered serial. Sync.
    pub fn snapshot_serials(&self) -> Vec<String> {
        let map = self.inner.lock();
        map.keys().cloned().collect()
    }

    // ── Test hooks ─────────────────────────────────────────────────────

    /// Read-only snapshot of what a slot currently contains. Cheap
    /// booleans only — no `ControlSocket` clone.
    #[cfg(test)]
    pub fn slot_snapshot(&self, serial: &str) -> Option<SlotView> {
        let map = self.inner.lock();
        map.get(serial).map(|s| SlotView {
            has_mirror_server: s.mirror_server.is_some(),
            has_headless_server: s.headless_server.is_some(),
            has_control: s.control.is_some(),
            has_stream: s.stream.is_some(),
        })
    }

    /// Number of currently-registered serials (i.e. non-empty slots).
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.inner.lock().len()
    }

    /// True when no serial has any live state. Sibling of `len` so
    /// clippy's `len_without_is_empty` stays happy.
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.inner.lock().is_empty()
    }
}

/// Read-only view returned by `slot_snapshot` for test assertions.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotView {
    pub has_mirror_server: bool,
    pub has_headless_server: bool,
    pub has_control: bool,
    pub has_stream: bool,
}

/// Drop the map entry for `serial` if the slot has no live state left.
/// Keeps the map from accumulating empty entries after per-field
/// `take_*` calls. Must be called while the caller holds `&mut map`.
fn prune_if_empty(map: &mut HashMap<String, DeviceSlot>, serial: &str) {
    let remove = map.get(serial).map(DeviceSlot::is_empty).unwrap_or(false);
    if remove {
        map.remove(serial);
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Tests
// ─────────────────────────────────────────────────────────────────────────
//
// Every test avoids constructing a real `Child` — spawning one in a unit
// test would require an OS-visible subprocess. The Child slots are
// exercised via `drain_all_children_sync` returning an empty Vec (no
// children present) and via `has_mirror_child` false-path assertions.
// A tiny helper spawns a real short-lived Child on-demand where the
// test actually needs a live Child (e.g. eviction paths).

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::process::Command;
    use tokio::sync::broadcast;

    /// PR-11a: a shared `Arc<dyn AdbBridge>` for evict tests. Cheap;
    /// each test builds its own so recorded calls don't cross-pollute.
    fn dummy_bridge() -> Arc<dyn AdbBridge> {
        Arc::new(crate::testing::mock_adb::MockAdb::new())
    }

    fn dummy_control_socket() -> ControlSocket {
        let (tx, _rx) = broadcast::channel(4);
        ControlSocket {
            tx,
            width: 1080,
            height: 1920,
            actual_width: 1080,
            actual_height: 1920,
            headless: true,
            session_id: 42,
            forward_port: 27183,
            read_token: CancellationToken::new(),
        }
    }

    fn dummy_stream_entry() -> MirrorSlotEntry {
        MirrorSlotEntry {
            token: CancellationToken::new(),
            notify_preempted: None,
        }
    }

    /// Spawn a real, short-lived `Child` we can hand to the registry.
    /// Uses `sleep`-ish semantics that resolve within the test timeout
    /// on both Windows and Unix.
    fn spawn_dummy_child() -> Child {
        #[cfg(target_os = "windows")]
        let mut cmd = Command::new("cmd");
        #[cfg(target_os = "windows")]
        {
            cmd.args(["/C", "ping", "127.0.0.1", "-n", "10"]);
        }
        #[cfg(not(target_os = "windows"))]
        let mut cmd = Command::new("sleep");
        #[cfg(not(target_os = "windows"))]
        {
            cmd.arg("10");
        }
        cmd.stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("spawn dummy child")
    }

    #[test]
    fn control_insert_take_roundtrip() {
        let r = DeviceRegistry::new();
        assert!(!r.has_control("dev-1"));
        assert!(r.insert_control("dev-1", dummy_control_socket()).is_none());
        assert!(r.has_control("dev-1"));

        let view = r.slot_snapshot("dev-1").unwrap();
        assert!(view.has_control);
        assert!(!view.has_mirror_server);

        let taken = r.take_control("dev-1");
        assert!(taken.is_some());
        assert!(!r.has_control("dev-1"));
        // Slot pruned (nothing else was set).
        assert!(r.slot_snapshot("dev-1").is_none());
    }

    #[test]
    fn control_insert_returns_previous() {
        let r = DeviceRegistry::new();
        let first = dummy_control_socket();
        let second = dummy_control_socket();
        assert!(r.insert_control("dev-1", first).is_none());
        let prev = r.insert_control("dev-1", second);
        assert!(prev.is_some(), "second insert must return the first socket");
    }

    #[test]
    fn stream_take_prunes_slot_when_only_field() {
        let r = DeviceRegistry::new();
        r.insert_stream("dev-1", dummy_stream_entry());
        assert_eq!(r.len(), 1);
        let taken = r.take_stream("dev-1");
        assert!(taken.is_some());
        assert_eq!(r.len(), 0, "empty slot must be pruned");
    }

    // `#[tokio::test]` (not `#[test]`) because `tokio::process::Child`'s
    // Drop path uses `pidfd_reaper` on Linux and MUST run inside a Tokio
    // runtime — otherwise the drop of any `Child` we spawn here panics
    // with "there is no reactor running, must be called from the context
    // of a Tokio 1.x runtime" (seen in CI lint-and-test on Linux runners).
    #[tokio::test]
    async fn two_child_slots_stay_independent() {
        let r = DeviceRegistry::new();
        let mirror = spawn_dummy_child();
        let headless = spawn_dummy_child();
        assert!(r.insert_mirror_child("dev-1", mirror).is_none());
        assert!(r.insert_headless_child("dev-1", headless).is_none());
        // Both children live under one serial in two slots.
        let view = r.slot_snapshot("dev-1").unwrap();
        assert!(view.has_mirror_server);
        assert!(view.has_headless_server);

        // Taking one doesn't disturb the other.
        let m = r.take_mirror_child("dev-1");
        assert!(m.is_some());
        assert!(!r.has_mirror_child("dev-1"));
        let view = r.slot_snapshot("dev-1").unwrap();
        assert!(view.has_headless_server, "headless slot untouched");

        // Kill the surviving child.
        let mut h = r.take_headless_child("dev-1").expect("headless present");
        let _ = h.start_kill();
    }

    #[test]
    fn with_control_reads_fields_without_take() {
        let r = DeviceRegistry::new();
        r.insert_control("dev-1", dummy_control_socket());
        let dims = r.with_control("dev-1", |s| (s.width, s.height));
        assert_eq!(dims, Some((1080, 1920)));
        // Socket is still there.
        assert!(r.has_control("dev-1"));
    }

    #[test]
    fn with_control_none_when_missing() {
        let r = DeviceRegistry::new();
        assert_eq!(r.with_control::<_, u32>("dev-nope", |s| s.width), None);
    }

    #[tokio::test]
    async fn evict_and_shutdown_empty_returns_default_report() {
        let r = DeviceRegistry::new();
        let bridge = dummy_bridge();
        let report = r
            .evict_and_shutdown(&bridge, "dev-nothing", CleanupScope::ALL)
            .await;
        assert_eq!(report, CleanupReport::default());
    }

    #[tokio::test]
    async fn evict_and_shutdown_control_only() {
        let r = DeviceRegistry::new();
        let bridge = dummy_bridge();
        r.insert_control("dev-1", dummy_control_socket());
        r.insert_stream("dev-1", dummy_stream_entry());
        let report = r
            .evict_and_shutdown(&bridge, "dev-1", CleanupScope::CONTROL)
            .await;
        assert!(report.had_control);
        assert!(!report.had_stream, "scope did NOT include STREAM");
        // Stream slot survives.
        assert!(r.slot_snapshot("dev-1").unwrap().has_stream);
    }

    #[tokio::test]
    async fn evict_and_shutdown_children() {
        let r = DeviceRegistry::new();
        let bridge = dummy_bridge();
        r.insert_mirror_child("dev-1", spawn_dummy_child());
        r.insert_headless_child("dev-1", spawn_dummy_child());
        let report = r
            .evict_and_shutdown(
                &bridge,
                "dev-1",
                CleanupScope::MIRROR_SERVER | CleanupScope::HEADLESS_SERVER,
            )
            .await;
        assert!(report.had_mirror_server);
        assert!(report.had_headless_server);
        assert!(!report.had_control);
        // Slot pruned (no other fields).
        assert!(r.slot_snapshot("dev-1").is_none());
    }

    #[tokio::test]
    async fn evict_and_shutdown_all_prunes_slot() {
        let r = DeviceRegistry::new();
        let bridge = dummy_bridge();
        r.insert_control("dev-1", dummy_control_socket());
        r.insert_mirror_child("dev-1", spawn_dummy_child());
        r.insert_headless_child("dev-1", spawn_dummy_child());
        r.insert_stream("dev-1", dummy_stream_entry());
        let report = r
            .evict_and_shutdown(&bridge, "dev-1", CleanupScope::ALL)
            .await;
        assert!(report.had_control);
        assert!(report.had_mirror_server);
        assert!(report.had_headless_server);
        assert!(report.had_stream);
        assert!(r.slot_snapshot("dev-1").is_none());
    }

    /// PR-11a: prove `evict_and_shutdown` calls the bridge's
    /// `forward_remove` exactly once per cleanup with the correct
    /// serial + host_port. This is the acceptance test for
    /// severing the `commands::create_command("adb"...)` back-edge
    /// in `control_cleanup.rs::remove_forward`.
    #[tokio::test]
    async fn evict_and_shutdown_calls_bridge_forward_remove() {
        use crate::testing::mock_adb::{AdbCall, MockAdb};

        let mock = Arc::new(MockAdb::new());
        let bridge: Arc<dyn AdbBridge> = mock.clone();
        let r = DeviceRegistry::new();
        let socket = dummy_control_socket();
        let forward_port = socket.forward_port;
        r.insert_control("dev-1", socket);

        let _ = r
            .evict_and_shutdown(&bridge, "dev-1", CleanupScope::CONTROL)
            .await;

        assert_eq!(
            mock.calls(),
            vec![AdbCall::ForwardRemove {
                device: "dev-1".to_string(),
                host_port: forward_port,
            }]
        );
    }

    // `#[tokio::test]` for the same reason as `two_child_slots_stay_independent`
    // above: dropping any `tokio::process::Child` on Linux runs the
    // `pidfd_reaper` path that requires a Tokio runtime.
    #[tokio::test]
    async fn drain_all_children_sync_returns_every_child_and_prunes() {
        let r = DeviceRegistry::new();
        r.insert_mirror_child("dev-A", spawn_dummy_child());
        r.insert_headless_child("dev-A", spawn_dummy_child());
        r.insert_mirror_child("dev-B", spawn_dummy_child());
        // dev-C has only a control socket — its children slots are
        // empty but the slot survives the drain.
        r.insert_control("dev-C", dummy_control_socket());

        let mut children = r.drain_all_children_sync();
        assert_eq!(children.len(), 3, "3 children total across dev-A and dev-B");

        // dev-A and dev-B are pruned (no other state). dev-C survives.
        assert!(r.slot_snapshot("dev-A").is_none());
        assert!(r.slot_snapshot("dev-B").is_none());
        let c_view = r.slot_snapshot("dev-C").expect("dev-C survives");
        assert!(c_view.has_control);
        assert!(!c_view.has_mirror_server);

        for child in &mut children {
            let _ = child.start_kill();
        }
    }

    #[test]
    fn snapshot_serials_returns_all_active_keys() {
        let r = DeviceRegistry::new();
        r.insert_control("dev-1", dummy_control_socket());
        r.insert_control("dev-2", dummy_control_socket());
        let mut serials = r.snapshot_serials();
        serials.sort();
        assert_eq!(serials, vec!["dev-1", "dev-2"]);
    }

    #[test]
    fn take_of_missing_key_is_noop() {
        let r = DeviceRegistry::new();
        assert!(r.take_control("nope").is_none());
        assert!(r.take_mirror_child("nope").is_none());
        assert!(r.take_headless_child("nope").is_none());
        assert!(r.take_stream("nope").is_none());
    }

    #[test]
    fn cleanup_scope_bitflags_compose() {
        let scope = CleanupScope::CONTROL | CleanupScope::HEADLESS_SERVER;
        assert!(scope.contains(CleanupScope::CONTROL));
        assert!(scope.contains(CleanupScope::HEADLESS_SERVER));
        assert!(!scope.contains(CleanupScope::MIRROR_SERVER));
        assert!(!scope.contains(CleanupScope::STREAM));
        assert!(CleanupScope::ALL.contains(scope));
    }

    #[test]
    fn notify_preempted_is_type_erased() {
        // Compile-time check: `MirrorSlotEntry` accepts any
        // `FnOnce() + Send + 'static`. If someone ever adds a generic
        // parameter or a concrete `FramePayload` reference, this fails
        // to compile.
        use std::sync::atomic::{AtomicBool, Ordering};
        let fired = Arc::new(AtomicBool::new(false));
        let fired_c = Arc::clone(&fired);
        let entry = MirrorSlotEntry {
            token: CancellationToken::new(),
            notify_preempted: Some(Box::new(move || {
                fired_c.store(true, Ordering::SeqCst);
            })),
        };
        // Fire it and assert.
        if let Some(cb) = entry.notify_preempted {
            cb();
        }
        assert!(fired.load(Ordering::SeqCst));
    }

    /// Per-device start lock: two locks for the SAME serial must
    /// serialise (the second waits for the first to drop its guard),
    /// while DIFFERENT serials must not block each other. This is the
    /// invariant that stops the double-mount race from evicting a
    /// server between spawn and codec-id read.
    #[tokio::test]
    async fn lock_start_serialises_same_device_but_not_others() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::Duration as StdDuration;

        let registry = DeviceRegistry::new();

        // Same device: hold guard A, spawn B, assert B cannot enter
        // before A drops.
        let guard_a = registry.lock_start("emulator-5554").await;
        let entered_b = Arc::new(AtomicUsize::new(0));
        let entered_b_c = entered_b.clone();
        let registry_b = registry.clone();
        let task_b = tokio::spawn(async move {
            let _g = registry_b.lock_start("emulator-5554").await;
            entered_b_c.fetch_add(1, Ordering::SeqCst);
        });

        tokio::time::sleep(StdDuration::from_millis(50)).await;
        assert_eq!(
            entered_b.load(Ordering::SeqCst),
            0,
            "second start on same device must wait for the first"
        );
        drop(guard_a);
        tokio::time::timeout(StdDuration::from_millis(500), task_b)
            .await
            .expect("B must finish after A drops its guard")
            .unwrap();
        assert_eq!(entered_b.load(Ordering::SeqCst), 1);

        // Different device: acquire immediately while 5554 is held.
        let _guard_5554 = registry.lock_start("emulator-5554").await;
        let other = tokio::time::timeout(
            StdDuration::from_millis(500),
            registry.lock_start("emulator-5556"),
        )
        .await
        .expect("different device must not block on 5554's lock");
        drop(other);
    }
}
