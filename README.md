# metabook

A GUI for [scrcpy](https://github.com/Genymobile/scrcpy) built with Tauri v2, React 19, and Rust.

![Metabook screenshot](docs/presentation/metabook.png)

📖 **[使用指南 / User Guide](GUIDE.md)**

---

## Installation

### Prerequisites

- [Node.js](https://nodejs.org/) (v18+)
- [Rust](https://rust-lang.org/) & Cargo
- [Tauri v2 Prerequisites](https://v2.tauri.app/start/prerequisites/)

> Python is **not** required. Automation runs on an embedded Rhai
> interpreter in the Rust backend — no external language runtime.

### Build

```bash
npm install
npm run tauri dev    # Development
npm run tauri build  # Production
```

### Validation endpoint (`METABOOK_VALIDATE_URL`)

The single source of truth is `METABOOK_VALIDATE_URL`, read by
`src-tauri/build.rs` at **compile time** and baked into the Rust binary as
`env!("METABOOK_VALIDATE_URL")`. Both `http://` and `https://` are accepted
(http sends the API key in plaintext — only use it on a trusted network).

- **Local development**: put it in the gitignored `.env` at the repo root (see
  `.env.example`). `build.rs` reads it automatically, so no manual export is
  needed. Restart `tauri dev` after editing the file.
- **Production / CI**: GitHub Actions exports `vars.METABOOK_VALIDATE_URL` in
  the build step (`release.yml`, `pull_request.yml`, `flake-check.yml`). An
  exported non-empty value always takes precedence over `.env`.

The URL must be absolute, have a host, and contain no userinfo, query or
fragment. An API key is **never** read from any environment variable: users
enter it in the UI and it is stored in the OS credential store.

### Local development: scrcpy version

Release builds bundle scrcpy at CI time; **the app never downloads scrcpy at
runtime**. The pinned version is `config.scrcpy_version` in `package.json`
and must stay identical to `SCRCPY_CLIENT_VERSION` in
`src-tauri/src/domain/scrcpy_server.rs` (the
`client_version_matches_pinned_version` test enforces this). scrcpy's wire
protocol is internal and version-locked: a mismatched client/server version
makes the device-side server exit before any socket opens, so never install
"latest" — always use the pinned release.

`npm run tauri dev` has no bundled resource directory. Prepare a local copy:

```bash
# 1. Download + unpack the pinned Windows release into src-tauri/binaries/scrcpy-bin/
npm run prepare-binaries

# 2. Put it next to the dev executable (BinaryResolver step 3).
mkdir -p src-tauri/target/debug
cp -r src-tauri/binaries/scrcpy-bin src-tauri/target/debug/

npm run tauri dev
```

Alternatively, use **Select Folder** in the header to point at any local
scrcpy folder (persisted in localStorage), or put scrcpy on `PATH`.
On PowerShell, replace step 2 with
`Copy-Item -Recurse -Force src-tauri/binaries/scrcpy-bin src-tauri/target/debug/`.

To bump the pinned version:

1. Edit `config.scrcpy_version` in `package.json`.
2. Edit `SCRCPY_CLIENT_VERSION` in `src-tauri/src/domain/scrcpy_server.rs`.
3. Run `npm run prepare-binaries` and re-copy to `src-tauri/target/debug/`.
4. Run `cargo test --manifest-path src-tauri/Cargo.toml` (the consistency
   test catches a mismatch).
5. Commit — CI bundles the new version into the Windows installer.

## Your API key

Use **Manage API key** in the header, paste your own key, and click **Validate**. The green/red result appears next to the Validate button; **Save** becomes available only after validation passes. A successful save closes the dialog immediately; failures keep it open. First-use onboarding also offers this step and **Configure later**; the main window keeps a reminder until configured. No fixed API key is included at build time. A saved, currently valid key enables the existing add-device, group-control and script-run actions. Other existing actions keep their permissions; validation failures do not stop running tasks.

Keys are stored per system user in Windows Credential Manager, macOS Keychain, or Linux Secret Service, never localStorage or an ordinary application config file. Updates and reinstalls can reuse the system item; uninstalling may leave it behind. The settings dialog has no delete button; remove the OS credential entry (`com.kb.metabook` / `user-api-key`) if you need it gone. Saved keys are not displayed or copied back. The password field clears after failed validation, successful save, and when closed.

To replace a key, paste a new one in settings and validate it first; editing the field invalidates the previous result. Replacement happens only after validation and system storage succeed; failed candidates preserve the previous key. **Validate again** retries the saved key. Network/service failures keep the credential, but current validation failures disable new key-dependent actions. A missing/invalid validation address requires the distributor to supply a correctly configured build. The real service URL and its GET/X-API-Key/2xx/401/403 contract still need deployment confirmation.

Linux/NixOS requires a session D-Bus and an unlocked Secret Service provider such as GNOME Keyring or KWallet with Secret Service support. On NixOS, enable an appropriate provider (for example services.gnome.gnome-keyring.enable) and configure session/PAM unlocking for your desktop. A locked, missing, or denied credential store shows access guidance and has no plaintext fallback. Allow any system authorization prompt before retrying.

Application validation credentials are independent of automation/configs/backend.json and OSS credentials; saving an application key does not populate script configs or inject it into script HTTP requests. See [GUIDE.md](GUIDE.md) and [docs/e2e.md](docs/e2e.md).

## Releasing a New Version

1. Update the version number in all three files:
   - `package.json`
   - `src-tauri/tauri.conf.json`
   - `src-tauri/Cargo.toml`

2. Commit the change:

   ```bash
   git add package.json src-tauri/tauri.conf.json src-tauri/Cargo.toml
   git commit -m "chore: x.y.z"
   ```

3. Push a tag — this triggers the release CI automatically:

   ```bash
   git tag vx.y.z
   git push origin vx.y.z
   ```

The [Release CI](.github/workflows/release.yml) currently builds **only for Windows** (`windows-latest`, x86_64) and creates a draft release on GitHub. Review the draft and publish it when ready.

> **Why Windows-only?** The scrcpy binaries (adb, scrcpy, and their FFmpeg/SDL runtime dlls) are downloaded and bundled into the Windows installer via [`scripts/prepare-binaries.mjs`](scripts/prepare-binaries.mjs) — a 30 MB payload. On macOS and Linux, users install scrcpy through their system package manager (`brew install scrcpy` / `apt install scrcpy`), and the app's [`BinaryResolver`](src-tauri/src/domain/binary.rs) falls back to `PATH`. The macOS and Linux matrix entries in `release.yml` are present but commented out — uncomment them if you want draft `.dmg` / `.deb` artifacts (users will still need scrcpy on `PATH`).

## Upgrading Tauri

Tauri requires the Rust crate (`tauri`) and the NPM package (`@tauri-apps/api`, `@tauri-apps/cli`) to share the same **major.minor** version. Bump them together in one commit to avoid CI failures.

1. Update the NPM packages in `package.json`:

   ```json
   "@tauri-apps/api": "2.X.Y",
   "@tauri-apps/cli": "2.X.Y"
   ```

2. Update the Rust crate version in `src-tauri/Cargo.toml` to the matching minor:

   ```toml
   tauri = { version = "2.X", features = [] }
   ```

3. Regenerate the lock files:

   ```bash
   npm install                        # updates package-lock.json
   cd src-tauri && cargo update -p tauri   # updates Cargo.lock
   ```

4. Commit everything together:

   ```bash
   git add package.json package-lock.json src-tauri/Cargo.toml src-tauri/Cargo.lock
   git commit -m "chore: upgrade tauri to 2.X"
   ```

> **Why not let Dependabot handle it?** Dependabot opens separate PRs for npm and cargo, which land independently and break the version alignment check. The [dependabot config](.github/dependabot.yml) therefore restricts `@tauri-apps/*` to patch-only auto-updates. Minor/major bumps must be done manually across both ecosystems in a single commit.

## Directory layout

Two top-level directories have similar names but very different roles:

- **`scripts/`** — build tooling. Currently contains one Node script,
  `prepare-binaries.mjs`, which downloads the pinned scrcpy release and
  unpacks it into `src-tauri/binaries/scrcpy-bin/`. On Windows, the
  Tauri bundler picks up that directory and copies it next to
  `metabook.exe` in the installer; the app's `BinaryResolver` then finds
  it via its "executable-directory sibling" fallback tier. macOS and
  Linux users install scrcpy through their package manager instead.
- **`automation/`** — runtime data for the app's Rhai script engine. Ships
  with sample scripts (`automation/dy/`, `automation/examples/`) and
  gitignored config files (`automation/configs/`). Users typically point the
  app at this directory — or a copy of it — via the "scripts directory" setting.

## Automation scripts (Rhai)

Metabook embeds a [Rhai](https://rhai.rs/) interpreter in the Rust backend —
no Python or other language runtime needed. Scripts have extension `.rhai`
and can call built-in functions like `tap(x, y)`, `swipe(...)`,
`type_text(...)`, `shell(...)`, `screenshot_save(...)`, `capture_burst(label)`,
`now_ms()`, `http(method, url, body, headers)`, `api_key()`, `client_id()`,
`oss_upload_via_livesrv(...)` and `coord("some_key")` (which reads
resolution-adaptive coordinates from `automation/configs/ui_coords.json`).
See [`src-tauri/src/domain/scripts/bindings/`](src-tauri/src/domain/scripts/bindings/)
for the full binding surface, grouped by semantic module (client, credential,
device, coord, input, screenshot, http, oss).

See [GUIDE.md](GUIDE.md) for the full built-in API and worked examples.

### Configuration

The script engine provides functions, not configuration. Any credentials
your scripts need are supplied **by the scripts themselves** — the app does
not read `oss.json` or any other config file on the script's behalf.

For your own backend settings, create a JSON file anywhere in your scripts
folder and load it with `load_json()`:

```json
{
  "url": "http://your-server/api",
  "timeout": 10,
  "max_retries": 3,
  "retry_delay": 2.0
}
```

`automation/douyin/comment.rhai` reads `max_retries` and `retry_delay` from
that file (exponential backoff, capped at 60s; after the threshold it cools
down before retrying). HTTP connect/total timeouts are fixed by the engine at
5s/10s — the `timeout` field is not consumed yet.

Do not put the API key here. Scripts read it with `api_key()` from the
system keyring and the stable client ID with `client_id()` from the same
credential store; both are sent on every livesrv task request.

For task screenshots, prefer `oss_upload_via_livesrv(backend_url, prefix,
filename, path, content_type)`: it exchanges the saved API key for a signed
PUT URL, so livesrv places the object under that user's OSS prefix. The
lower-level `oss_upload_file(cfg, key, path, content_type)` still accepts a
script-owned Rhai map with `access_key_id`, `access_key_secret`, `bucket_name`
and `endpoint`, but it does not enforce user isolation. See
[GUIDE.md](GUIDE.md) for worked examples. `capture_burst(label)` only saves
JPEGs locally — it never uploads.

Config files containing credentials are gitignored — never commit real secrets.

### Running a script

Launch the Metabook app, connect one or more devices, choose the
`automation/` directory as your scripts folder, pick a `.rhai` file, and run.
Scripts execute concurrently across all selected devices.

## NixOS (flakes)

Add to your `flake.nix`:

```nix
inputs.metabook.url = "github:shipengqi/metabook";
```

Then add to your system packages:

```nix
environment.systemPackages = [
  inputs.metabook.packages.${pkgs.system}.default
];
```

## Documentation

- [使用指南 / User Guide](GUIDE.md) — features, device setup and the Rhai script reference.
- [Documentation map](docs/README.md) — which document is normative and where new docs belong.
- [IPC surface](docs/ipc-surface.md) — authoritative Tauri command catalogue (frozen).
- [User API key spec](docs/api-key-spec.md) — DTOs, error mapping and validation contract.
- [E2E guide](docs/e2e.md) — running and extending the browser test suite.
- [Architecture decisions](docs/adr/README.md) — numbered ADRs.

---

## License

MIT — see [LICENSE](LICENSE) for details.
