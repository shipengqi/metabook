# metabook

A GUI for [scrcpy](https://github.com/Genymobile/scrcpy) built with Tauri v2, React 19, and Rust.

---

## Installation

### Prerequisites

- [Node.js](https://nodejs.org/) (v18+)
- [Rust](https://rust-lang.org/) & Cargo
- [Tauri v2 Prerequisites](https://v2.tauri.app/start/prerequisites/)

### Build

```bash
npm install
npm run tauri dev    # Development
npm run tauri build  # Production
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
