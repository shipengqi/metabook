# metabook

A GUI for [scrcpy](https://github.com/Genymobile/scrcpy) built with Tauri v2, React 19, and Rust.

📖 **[使用指南 / User Guide](GUIDE.md)**

---

## Installation

### Prerequisites

- [Node.js](https://nodejs.org/) (v18+)
- [Rust](https://rust-lang.org/) & Cargo
- [Tauri v2 Prerequisites](https://v2.tauri.app/start/prerequisites/)
- [Python](https://www.python.org/) 3.8+ (required for scripts)

### Build

```bash
cp .env.example .env   # fill in your API key and backend URL
npm install
npm run tauri dev    # Development
npm run tauri build  # Production
```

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

The [Release CI](.github/workflows/release.yml) builds for macOS (universal), Linux, and Windows, then creates a draft release on GitHub. Review the draft and publish it when ready.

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

## Scripts (Python)

The `scripts/` directory contains Python automation scripts for controlling Android devices.

### Requirements

- Python 3.8+

Optional dependencies (only install what your scripts need):

```bash
# Image matching: screenshot(), find_image(), wait_image()
pip install opencv-python-headless numpy

# OCR text recognition: find_text(), wait_text()
pip install "rapidocr>=3.9" onnxruntime

# OSS screenshot upload: capture_burst() with oss= parameter
pip install oss2
```

> **Important**: Make sure you install into the same Python that runs the scripts.
> If you see `ModuleNotFoundError`, use the exact interpreter path shown in the error message:
> ```bash
> /path/to/python -m pip install <package>
> ```

If the download is slow, use a mirror:

```bash
pip install opencv-python-headless numpy oss2 -i https://pypi.tuna.tsinghua.edu.cn/simple
pip install "rapidocr>=3.9" onnxruntime -i https://pypi.tuna.tsinghua.edu.cn/simple
```

### Configuration

Copy the example files and fill in your credentials:

```bash
cp scripts/configs/backend.json.example scripts/configs/backend.json
cp scripts/configs/oss.json.example scripts/configs/oss.json
```

`backend.json` — backend URL and API key:

```json
{
  "url": "http://your-server/api",
  "api_key": "your_api_key",
  "timeout": 10,
  "max_retries": 3,
  "retry_delay": 2.0
}
```

`oss.json` — Aliyun OSS credentials (required for screenshot upload):

```json
{
  "access_key_id": "YOUR_ACCESS_KEY_ID",
  "access_key_secret": "YOUR_ACCESS_KEY_SECRET",
  "bucket_name": "YOUR_BUCKET_NAME",
  "endpoint": "https://oss-cn-hangzhou.aliyuncs.com"
}
```

Both files are gitignored — never commit real credentials.

### Running a Script

```bash
cd scripts
python examples/example.py
```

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

---

## License

MIT — see [LICENSE](LICENSE) for details.
