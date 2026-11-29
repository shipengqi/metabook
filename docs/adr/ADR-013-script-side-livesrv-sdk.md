# ADR-013 — Keep livesrv Script capabilities in Script modules

Status: Accepted
Date: 2026-11-29

## Context

An architecture review found the same implicit interface repeated twelve
times across three shipped Rhai Scripts: every livesrv **Task** request
hand-assembles `Authorization: api_key()` and `X-Client-Id: client_id()`
before calling the generic `http()` binding. A Rust-side copy exists for
`oss_upload_via_livesrv`. Adding a Task endpoint means every Script author
must remember both headers; a missing header surfaces only as a runtime 401.

The obvious fix is a new engine binding that builds authenticated livesrv
requests. That was rejected: the Rhai engine provides *capabilities*
(`http()`, `api_key()`, `client_id()`, OSS upload), while `automation/`
holds the Scripts being executed. Task endpoints, payloads, retries and
heartbeat policy are Script concerns, and the engine must not accumulate
one binding per backend endpoint.

## Decision

Put the authenticated livesrv **Task** requests in a script-side deep
module — the **Livesrv SDK** (`automation/lib/livesrv.rhai`) — and add only
a *generic* Rhai module-resolution mechanism to the engine so Scripts can
import it from their selected scripts directory.

- The SDK wraps the four Task endpoints (`claim`, `heartbeat`, `complete`,
  `fail`) as pure functions. Callers pass the parsed `backend.json` map
  explicitly; the SDK owns header assembly and calls the existing `http()`
  binding. No module-level mutable state.
- The SDK returns `http()`'s `#{ status, body }` unchanged, plus an
  explicit `expect` helper that throws on a non-success response. Claim
  uses `expect`; heartbeat, complete and fail never throw because they are
  Task reporting and must not interrupt the Script.
- OSS upload stays an engine capability (`oss_upload_via_livesrv`);
  this decision does not move it into Script code.
- Migration of the three shipped Scripts must preserve existing behaviour:
  endpoints, payloads, retry counts, heartbeat timing and error handling
  stay as they are.

## Consequences

- Engine changes are limited to generic module resolution. No livesrv,
  Task or credential-policy binding is added; `http()`, `api_key()` and
  `client_id()` keep their signatures and semantics (ADR-011 unchanged).
- Users who point the app at a copy of `automation/` must include
  `lib/livesrv.rhai`; there is no binary-embedded fallback, because the
  engine does not ship business Scripts.
- `import` is resolved at evaluation time, so the existing compile-only
  shipped-script test cannot catch a missing module. A Rhai-level test
  with fake `http` / credential bindings covers the header invariant
  instead.
- Future reviewers should not re-propose moving authenticated Task
  requests into the engine: that would reverse a deliberate separation
  between engine capabilities and Script strategy.
