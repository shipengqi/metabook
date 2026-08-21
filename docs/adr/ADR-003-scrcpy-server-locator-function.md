# ADR-003 — `scrcpy_server` jar locator is a function, not a trait

Status: Accepted
Date: 2026-08

## Context

Two identical 20-line blocks lived in `commands/mirror.rs`
(`start_server_and_connect` L52-79 and `start_mirror_stream`
L426-448 pre-refactor). Both did the same three things:

1. Canonicalise the `scrcpy` binary path (or `sh -c "which <name>"`
   for bare commands).
2. Look for `scrcpy-server` alongside the resolved binary
   (bundled/portable layout).
3. Fall back to `<prefix>/share/scrcpy/scrcpy-server` (Homebrew).

The `AdbClient` design (ADR-002) established a pattern of typed
struct façades. A natural extension would be:

```rust
pub struct ScrcpyServerLocator { scrcpy_path: String }
impl ScrcpyServerLocator {
    pub fn new(scrcpy_path: impl Into<String>) -> Self;
    pub fn locate(&self) -> Result<PathBuf, String>;
}
```

## Decision

Ship a plain free function instead:

```rust
pub fn locate_server_jar(scrcpy_bin: &str) -> Result<PathBuf, String>;
```

The function is pure (except for filesystem existence checks that
Cargo tests exercise via a `tempfile`-free ad-hoc TempDir). It has
no state, no configuration, and no lifecycle. Wrapping it in a
struct would add zero information at the call site.

The rule this codifies: **struct façades are for state; pure
functions are for computation.** `AdbClient` holds a resolved
executable path (state), so it's a struct. `locate_server_jar`
holds nothing, so it's a function.

## Consequences

**Positive**:
- Zero-overhead call site: `locate_server_jar(&scrcpy_bin)?` reads
  the same as any Rust function.
- Four small unit tests cover: bundled layout, Homebrew layout,
  missing jar with existing scrcpy, missing scrcpy binary.
- The pre-refactor error string ("`scrcpy-server not found
  (resolved scrcpy to <path>)`") is preserved byte-for-byte, so
  any downstream log-parsing tool sees no change.

**Negative**:
- Slightly inconsistent with `AdbClient` and `BinaryResolver` next
  door in `domain/`. A future reader might wonder why this one
  isn't a struct.

**Neutral**:
- If scrcpy 5.x ever ships with a runtime-selectable server jar
  path (e.g. a config file), this function graduates to a struct
  and the ADR gets superseded. No caller code needs to change
  today to prepare for that.

---

## Amendment (PR-12): `ScrcpyServer` struct promotion, alongside the pure locator

Status: Accepted
Date: 2026-08

### What changed

PR-12 extracted the *second* layer of duplication in `mirror.rs` — the
~190-line "start scrcpy-server" skeleton that appeared once in
`start_server_and_connect` (headless / control-only) and once in
`start_mirror_stream` (video + control + demux). That skeleton is now
`ScrcpyServer::start` in `domain/scrcpy_server.rs`.

The new API:

```rust
pub struct ScrcpyServer {
    adb: SystemAdb,
    server_jar: PathBuf,
}

impl ScrcpyServer {
    pub fn locate(adb: SystemAdb, scrcpy_bin: &str) -> AppResult<Self>;
    pub async fn start(&self, serial: &str, opts: &ServerOpts) -> AppResult<Session>;
}

pub struct ServerOpts { /* 17 fields — video/audio/control axes + dynamic bitrate/rotation/HID */ }
pub struct Session   { pub port: u16, pub scid_hex: String, pub tcp: TcpStream, pub server_child: Child }
```

### Why this is *not* a supersession

The original decision — **struct façades are for state; pure functions
are for computation** — is preserved. Both shapes now live in the same
module and demonstrate the rule at two altitudes:

- `locate_server_jar(scrcpy_bin: &str) -> Result<PathBuf, String>`
  stays a free function. It holds no state, has no lifecycle, and
  every caller passes the same argument transiently. The four
  fixture tests still cover its filesystem behaviour byte-for-byte.
- `ScrcpyServer` graduates to a struct because it *does* hold state:
  the resolved `SystemAdb` façade (an `Arc<str>` under the hood) and
  the located `server_jar: PathBuf`. Both are computed once in
  `locate` and reused across every `start` call for that binary
  choice.

Put differently: `locate_server_jar` answers "where is the jar";
`ScrcpyServer::start` answers "push it, forward a port, spawn
`app_process`, wait 15s for the JVM accept socket, hand you the
first TCP connection." The first is a query; the second is a
lifecycle with side effects and state that outlives one call.

### Why no `ScrcpyServer` trait

Single production implementation, no consumer needs an alternate.
The rule from ADR-002 / ADR-008 (§Amendment PR-11b) applies:
`SystemAdb::spawn_shell` returns `tokio::process::Child`, which
`Box<dyn ChildLike>` would only awkwardly abstract. `mirror.rs` is
production-only — no unit tests spawn a real scrcpy-server on a
real device — so mockability isn't lost by declining the seam.

If a future PR wants to script-test scrcpy-server startup (e.g. a
Rhai binding that fakes the JVM), the seam gets introduced *then*,
with a real second implementation to justify it. Not before.

### Why `scrcpy_bin` is a parameter, not resolved inside `locate`

The four-lint suite in `tests/command_surface.rs` (specifically
`no_domain_reverse_deps_on_adb_command_helpers`) bans
`crate::commands::get_binary_path` from anywhere under `src/domain/`.
`get_binary_path` lives in `commands/mod.rs`, so the two call sites
in `commands/mirror.rs` resolve the scrcpy path themselves and pass
the resolved `&str` into `ScrcpyServer::locate`. The domain layer
stays free of reverse dependencies on the command layer.

Preserved asymmetry: mirror-stream's `custom_path` config only
overrides the *adb* binary, not the *scrcpy* binary. Pre-PR-12 code
always called `get_binary_path("scrcpy", None)`; PR-12 preserves
that literally. Fixing the asymmetry is out of scope; noted here so
a future reader doesn't call it a regression.

### Consequences

**Positive**:
- `mirror.rs` **1013 → 945 lines** (-68). The delta is concentrated
  in the two callers, each of which collapses from ~110 lines of
  skeleton to a 20-line `ServerOpts` builder + two method calls.
- Argv construction is unit-tested (four fixtures: headless,
  mirror-full, mirror-screen-off, plus `find_free_port` bind-then-
  rebind). Pre-PR-12 the argv slice was only exercised by manual
  end-to-end smoke.
- Error-variant assignment is centralised: one place decides "adb
  push non-success is `AdbCli`, 15s peek-probe deadline is
  `ScrcpyStartTimeout(port)`, `spawn_shell` failure is
  `SpawnFailed`". Both callers now share that mapping.
- Post-`Session` divergence is explicit: headless uses `session.tcp`
  as its sole control stream; mirror opens a second TCP for control
  and reads the video codec preamble on the first. The
  divergence-point is clear in code, no longer hidden inside two
  parallel bodies.

**Negative**:
- The `ServerOpts` struct has 17 fields, six of which are
  effectively constants at both current call sites (`audio=false`,
  `control=true`, `tunnel_forward=true`, `cleanup=false`,
  `send_dummy_byte=false`, `send_device_meta=false`). Keeping them
  as fields — rather than hard-coding them in the argv builder —
  costs a little verbosity at each call site but keeps the builder
  monotonic (append-only, no hidden constants) for a hypothetical
  future third caller.

**Neutral**:
- `ScrcpyServer` is not registered as Tauri State. Both call sites
  construct it per-call because (a) `start_mirror_stream` needs a
  `SystemAdb` derived from a per-invocation `custom_path`, and
  (b) `locate` is cheap (one `Arc<str>` clone + one filesystem
  probe). Global registration would force a shared `SystemAdb`
  choice, which the current IPC surface deliberately does not.
