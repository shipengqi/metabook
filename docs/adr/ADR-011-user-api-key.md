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

### Client id credential entry

The client id uses the same native service with `account=client-id`. It is not
a secret, but shares the credential store lifetime so uninstalling with
"delete app data" does not rotate the id while the API Key survives in the OS
credential store. The app config dir keeps only a fallback mirror; the
credential entry is authoritative. E2E namespace/fail-closed rules are shared
with the API Key entry. See ADR-012.

The coordinated IPC change adds get_api_key_status, set_api_key, delete_api_key and changes
validate_api_key to no frontend arguments. ApiKeyOk remains exactly valid/status/message;
existing AppError kinds and other commands remain unchanged. Only the main WebviewWindow
may call credential commands. See the [IPC surface](../ipc-surface.md) and the
[API key spec](../api-key-spec.md) for the complete contract.
The TS client/UI must migrate in the same coordinated delivery before this is usable.

An async operation mutex serializes validation/save/delete; state uses short synchronous
locks. Candidate validation must succeed before replacement; candidate/network/write/delete
failures preserve the original credential/state. Current-key failures revoke trust. Validity,
timestamp and revision are memory-only; startup is unchecked, valid expires after 24 hours.
A second credential read after HTTP detects external edits during validation; such a result
cannot mark the replacement credential valid. Snapshots do not perform network requests.

## Trusted endpoint and build contract

METABOOK_VALIDATE_URL is the single source of truth. build.rs declares
rerun-if-env-changed and rerun-if-changed for the repo-root .env, then bakes the
value into Rust via cargo:rustc-env / env!(). Production CI exports
vars.METABOOK_VALIDATE_URL in the build step; local development is read from the
gitignored .env automatically. An exported non-empty value wins over the file.
CI never consumes a fixed API key secret. A missing URL still builds but validation
returns api_key_endpoint_not_configured.

The name intentionally has **no `VITE_` prefix**. Before this migration the frontend
read `import.meta.env.VITE_VALIDATE_URL` / `VITE_API_KEY` and passed both as IPC
arguments to `validate_api_key(key, url)`. Vite's env mechanism only feeds the JS
bundle and is invisible to Cargo; a `VITE_`-prefixed name would still leave Cargo
with an empty URL while exposing the address in the frontend bundle. Both key and
URL now live in Rust (credential store / compile-time env), and the IPC takes no
arguments. The same repo-root `.env` file is read by two consumers: Vite picks up
only `VITE_`-prefixed entries, build.rs picks up only `METABOOK_VALIDATE_URL`, so
the address never reaches the frontend. `VITE_API_KEY` survives solely as the
public, worthless regression canary described below.

Both http and https absolute URLs are accepted (http sends the key in plaintext;
the deployment owner owns transport security). No userinfo, query or fragment, no
control characters or backslashes, and a host is required. GET/X-API-Key, redirects
disabled, connect 5s, total 10s, system TLS verification for HTTPS. Headers are
sensitive; response bodies are never read. Only fixed safe error codes and HTTP
status numbers cross IPC. No key environment variable.

Deployment must provide the real full address and confirm GET, X-API-Key, 2xx success,
401/403 invalid semantics. The /api/apikeys/validate path is only an example.

## Frontend/E2E handoff

Use invoke('get_api_key_status', {}), invoke('set_api_key', {apiKey}),
invoke('validate_api_key', {}), invoke('delete_api_key', {}). Snapshot/storage/validation enums
and camelCase DTOs are documented in the IPC catalogue. Translate fixed codes, never raw
unknown errors or user input. Derive gates from the current status; clear password input
on every settled submit/cancel/unmount. Fetch status after validating, honor operation ordering.

Only cfg(debug_assertions) and the presence of METABOOK_E2E enable the API key overrides:

- METABOOK_E2E_VALIDATE_URL: runtime http://127.0.0.1:<port>/<path> or
  http://[::1]:<port>/<path>, no userinfo/query/fragment. No hostname or other loopback aliases.
  If supplied but invalid, validation fails closed. If absent, the compiled URL is used.
- METABOOK_E2E_CREDENTIAL_NAMESPACE: required for debug E2E storage, 1–64 ASCII
  letters/digits/hyphen/underscore. Item service=com.kb.metabook.e2e.<namespace>,
  account=user-api-key. Missing/invalid namespace refuses storage access and never falls
  back to the real user item. Use a unique namespace per parallel run, reuse it across a
  restart test, and delete through UI in finally. No key env, test IPC command or valid bypass.

Release does not compile environment reads for either override. The public bundle scanner
checks dist (including maps) and executables for a valueless VITE_API_KEY canary; --release
also rejects override variable names and the public override canary. Failure prints paths
only, including missing/unreadable paths. PR build-check builds with these public canaries
then scans. Release scans before the existing draft can be manually published.

`VITE_API_KEY` is deliberately retained **only** as a regression canary: its value is
public and worthless, and the scan proves that no Vite-prefixed env var is ever baked
into the frontend bundle. It is not application configuration. The frontend has no
`VITE_*` reads; the only real configuration variable is `METABOOK_VALIDATE_URL`.

## Verification limitations

Native smoke uses an explicit isolated keyring namespace and RAII cleanup; it is opt-in
because the OS can prompt for access. Rust flow tests use only an in-memory store and local
HTTP mocks. Windows Credential Manager/UI E2E and Linux unlocked/locked/missing provider
checks require those platforms; macOS has no WKWebViewDriver. Keep platform/manual and real
service acceptance separate from mocked validation. Pre-existing repository-wide formatting
and Clippy issues are out of scope for this change; no unrelated refactors were made.
