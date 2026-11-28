# ADR-012 — Persist the client id in the native credential store

Status: Accepted
Date: 2026-11-27

## Context

`client_id()` is sent as `X-Client-Id` so livesrv can bind one API Key to one
Metabook client. It was originally stored only as a plaintext file under
`app_config_dir()`. The API Key, however, is stored in the OS credential
store (ADR-011) and survives app reinstall/update. If a user uninstalls with
"delete app data", the config-dir file disappears and a new random id is
generated while the old Key remains in the credential store. The Key then
fails validation as bound to another client until the user re-saves it.

The id is not secret and is not a hardware identifier. The goal is not
absolute device uniqueness; it is a stable identity with the same lifecycle
as the API Key it is bound to.

## Decision

Persist the client id in the native credential store using the same service
as the API Key (`com.kb.metabook`, or the shared E2E namespace) with a
distinct `client-id` account.

- The credential-store value is authoritative. A valid stored id is used at
  startup and mirrored back to the config-dir file.
- If the credential entry is missing, corrupt or unavailable, startup uses
  or creates the config-dir file and backfills the store on a best-effort
  basis. A cache write failure is non-fatal when the store already has a
  valid id; total persistence failure still fails startup.
- E2E runs reuse the existing credential namespace/fail-closed rules, so
  tests never touch the real user id.
- The Rhai binding and IPC shape are unchanged: scripts still call
  `client_id()`, and the frontend still calls `get_client_id()`.

## Consequences

- Uninstalling with app-data deletion no longer rotates the client id; the
  API Key binding stays valid as long as the OS credential entry remains.
- Clearing the OS credential entry still resets the id, which is the
  explicit reset path.
- The config-dir file becomes a fallback cache. Existing installs are
  migrated automatically: their current file id is written to the credential
  store on first startup after this change, so no rebinding is needed.
- Credential store access remains per OS user. A different OS user, a cloned
  profile without the credential entry, or an OS reinstall can still get a
  different id; this is accepted. Hardware-derived device identity is
  deliberately out of scope.
