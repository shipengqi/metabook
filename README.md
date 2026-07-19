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
```

If the download is slow, use a mirror:

```bash
pip install opencv-python-headless numpy -i https://pypi.tuna.tsinghua.edu.cn/simple
pip install "rapidocr>=3.9" onnxruntime -i https://pypi.tuna.tsinghua.edu.cn/simple
```

### Configuration

Copy or edit `scripts/configs/backend.json` to set your backend URL and API key:

```json
{
  "url": "http://your-server/api",
  "api_key": "your_api_key",
  "timeout": 10,
  "max_retries": 3,
  "retry_delay": 2.0
}
```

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
