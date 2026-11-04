# ADR-011: User API key in the system credential store

Date: 2026-11-03. Status: accepted; real endpoint integration/release configuration BLOCKED.

## Decision

Rust ApiKeyService owns storage and validation. keyring 3.6.3 is locked with default-features=false:
Windows windows-native (Credential Manager), macOS apple-native (Keychain), Linux
sync-secret-service + crypto-rust (Secret Service, Rust encryption for the D-Bus exchange).
These features were verified against the downloaded 3.6.3 Cargo.toml. This dependency
provides native per-user secure persistence; no database, plaintext file fallback or npm plugin.
Linux requires session D-Bus, libdbus development libraries when compiling, and an unlocked
Secret Service provider (GNOME Keyring or KWallet with Secret Service support). No backend,
locked storage or denial returns a fixed unavailable code. NoEntry alone means unconfigured.

Production item: service=com.kb.metabook, account=user-api-key. Reinstalls/updates can reuse
the item; deleting the application key deletes the item. The OS controls uninstall cleanup.
This key has no relationship to user Rhai/OSS configuration credentials and is not injected
into scripts. Runtime plaintext is unavoidable; this does not defend against memory inspection
or a malicious process running as the same user. No credential owner implements Debug.

The coordinated IPC change adds get_api_key_status, set_api_key, delete_api_key and changes
validate_api_key to no frontend arguments. ApiKeyOk remains exactly valid/status/message;
existing AppError kinds and other commands remain unchanged. Only the main WebviewWindow
may call credential commands. See docs/ipc-surface.md and api-spec.md for the complete contract.
The TS client/UI must migrate in the same coordinated delivery before this is usable.

An async operation mutex serializes validation/save/delete; state uses short synchronous
locks. Candidate validation must succeed before replacement; candidate/network/write/delete
failures preserve the original credential/state. Current-key failures revoke trust. Validity,
timestamp and revision are memory-only; startup is unchecked, valid expires after 24 hours.
A second credential read after HTTP detects external edits during validation; such a result
cannot mark the replacement credential valid. Snapshots do not perform network requests.

## Trusted endpoint and build contract

Export non-sensitive METABOOK_VALIDATE_URL before invoking Cargo/Tauri. build.rs declares
rerun-if-env-changed and passes the value to Rust; Vite .env loading does not configure Cargo.
CI uses vars.METABOOK_VALIDATE_URL and never consumes a fixed API key secret. Missing URL
permits builds but validation returns api_key_endpoint_not_configured. Production requires
HTTPS with no userinfo, query or fragment; GET/X-API-Key, redirects disabled, connect 5s,
total 10s, system TLS verification. Headers are sensitive; response bodies are never read.
Only fixed safe error codes and HTTP status numbers cross IPC. No key environment variable.

Deployment must provide the real full HTTPS address and confirm GET, X-API-Key, 2xx success,
401/403 invalid semantics. No real service implementation/address was supplied; localhost
mock tests cannot stand in for release acceptance. The /api/apikeys/validate path is only an example.

## Frontend/E2E handoff

Use invoke('get_api_key_status', {}), invoke('set_api_key', {apiKey}),
invoke('validate_api_key', {}), invoke('delete_api_key', {}). Snapshot/storage/validation enums
and camelCase DTOs are documented in the IPC catalogue. Translate fixed codes, never raw
unknown errors or user input. Derive gates from the current status; clear password input
on every settled submit/cancel/unmount. Fetch status after validating, honor operation ordering.

Only cfg(debug_assertions) and the presence of METABOOK_E2E enable the API key overrides:

- METABOOK_E2E_VALIDATE_URL: runtime http://127.0.0.1:<port>/<path> or
  http://[::1]:<port>/<path>, no userinfo/query/fragment. No hostname or other loopback aliases.
  If supplied but invalid, validation fails closed. If absent, the compiled HTTPS URL is used.
- METABOOK_E2E_CREDENTIAL_NAMESPACE: required for debug E2E storage, 1–64 ASCII
  letters/digits/hyphen/underscore. Item service=com.kb.metabook.e2e.<namespace>,
  account=user-api-key. Missing/invalid namespace refuses storage access and never falls
  back to the real user item. Use a unique namespace per parallel run, reuse it across a
  restart test, and delete through UI in finally. No key env, test IPC command or valid bypass.

Release does not compile environment reads for either override. The public bundle scanner
checks dist (including maps) and executables for a valueless VITE_API_KEY canary; --release
also rejects override variable names and the public override canary. Failure prints paths
only, including missing/unreadable paths. PR build-check builds with these public canaries
then scans. Release scans before the existing draft can be manually published. Frontend
must remove its old VITE_API_KEY reference before the canary regression check passes.

## Verification limitations

Native smoke uses an explicit isolated keyring namespace and RAII cleanup; it is opt-in
because the OS can prompt for access. Rust flow tests use only an in-memory store and local
HTTP mocks. Windows Credential Manager/UI E2E and Linux unlocked/locked/missing provider
checks require those platforms; macOS has no WKWebViewDriver. Keep platform/manual and real
service acceptance separate from mocked validation. Existing repository-wide formatting and
Clippy issues are recorded in implementation-notes.md, without unrelated refactors.
