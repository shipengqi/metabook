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
