#!/usr/bin/env node
/**
 * Downloads the pinned scrcpy release for the current platform and unpacks it
 * into src-tauri/binaries/scrcpy-bin/ so Tauri can bundle it as a resource.
 *
 * Usage:
 *   npm run prepare-binaries
 *   node scripts/prepare-binaries.mjs [--version 3.2] [--platform windows|macos|linux]
 *
 * Only Windows is bundled by default; macOS/Linux users rely on system installs.
 */

import { createWriteStream, mkdirSync, existsSync, rmSync, readdirSync, statSync, renameSync } from 'fs';
import { join, dirname, basename } from 'path';
import { fileURLToPath } from 'url';
import { pipeline } from 'stream/promises';
import { createGunzip } from 'zlib';
import { exec } from 'child_process';
import { promisify } from 'util';
import https from 'https';

const execAsync = promisify(exec);
const __dirname = dirname(fileURLToPath(import.meta.url));
const ROOT = join(__dirname, '..');

// ---------------------------------------------------------------------------
// Config
// ---------------------------------------------------------------------------

function parseArgs() {
  const args = process.argv.slice(2);
  const result = {};
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--version' && args[i + 1]) result.version = args[++i];
    if (args[i] === '--platform' && args[i + 1]) result.platform = args[++i];
  }
  return result;
}

const argv = parseArgs();

// Read pinned version from package.json config.scrcpy_version
const pkg = JSON.parse(await import('fs').then(fs => fs.promises.readFile(join(ROOT, 'package.json'), 'utf8')));
const SCRCPY_VERSION = argv.version ?? pkg?.config?.scrcpy_version ?? '5.0.1';

const rawPlatform = argv.platform ?? process.platform;
const PLATFORM = rawPlatform === 'win32' ? 'windows'
  : rawPlatform === 'darwin' ? 'macos'
  : 'linux';

const OUTPUT_DIR = join(ROOT, 'src-tauri', 'binaries', 'scrcpy-bin');

// ---------------------------------------------------------------------------
// Platform asset selection
// ---------------------------------------------------------------------------

function getAssetName(version, platform) {
  const tag = `v${version}`;
  if (platform === 'windows') {
    return `scrcpy-win64-${tag}.zip`;
  }
  if (platform === 'macos') {
    const arch = process.arch === 'arm64' ? 'aarch64' : 'x86_64';
    return `scrcpy-macos-${arch}-${tag}.tar.gz`;
  }
  // linux x86_64
  return `scrcpy-linux-x86_64-${tag}.tar.gz`;
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

function httpsGet(url) {
  return new Promise((resolve, reject) => {
    const req = https.get(url, { headers: { 'User-Agent': 'metabook-prepare-binaries' } }, res => {
      if (res.statusCode === 301 || res.statusCode === 302) {
        resolve(httpsGet(res.headers.location));
      } else {
        resolve(res);
      }
    });
    req.on('error', reject);
  });
}

async function download(url, destPath) {
  console.log(`  Downloading ${basename(url)}...`);
  const res = await httpsGet(url);
  if (res.statusCode !== 200) throw new Error(`HTTP ${res.statusCode} for ${url}`);
  const out = createWriteStream(destPath);
  await pipeline(res, out);
  console.log(`  Saved to ${destPath}`);
}

// ---------------------------------------------------------------------------
// Extraction helpers
// ---------------------------------------------------------------------------

async function extractZip(zipPath, outDir) {
  // Use unzip on macOS/Linux, PowerShell Expand-Archive on Windows
  if (process.platform === 'win32') {
    await execAsync(`powershell -Command "Expand-Archive -Force -Path '${zipPath}' -DestinationPath '${outDir}'"`, { shell: true });
  } else {
    await execAsync(`unzip -o "${zipPath}" -d "${outDir}"`);
  }
}

async function extractTarGz(tgzPath, outDir) {
  await execAsync(`tar -xzf "${tgzPath}" -C "${outDir}"`);
}

// After extraction a versioned subfolder is created (e.g. scrcpy-win64-v3.2/).
// Flatten its contents directly into OUTPUT_DIR.
function flattenSubdir(outDir) {
  const entries = readdirSync(outDir);
  if (entries.length === 1) {
    const subdir = join(outDir, entries[0]);
    if (statSync(subdir).isDirectory()) {
      console.log(`  Flattening ${entries[0]}/`);
      for (const f of readdirSync(subdir)) {
        renameSync(join(subdir, f), join(outDir, f));
      }
      rmSync(subdir, { recursive: true });
    }
  }
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

console.log(`\nprepare-binaries: scrcpy v${SCRCPY_VERSION} for ${PLATFORM}\n`);

if (PLATFORM !== 'windows') {
  console.log(`Platform is ${PLATFORM} — skipping binary bundling (use system package manager).`);
  process.exit(0);
}

// Create output dir fresh
if (existsSync(OUTPUT_DIR)) {
  console.log(`  Cleaning ${OUTPUT_DIR}`);
  rmSync(OUTPUT_DIR, { recursive: true });
}
mkdirSync(OUTPUT_DIR, { recursive: true });

const assetName = getAssetName(SCRCPY_VERSION, PLATFORM);
const downloadUrl = `https://github.com/Genymobile/scrcpy/releases/download/v${SCRCPY_VERSION}/${assetName}`;
const tmpFile = join(ROOT, 'src-tauri', 'binaries', `_tmp_${assetName}`);

await download(downloadUrl, tmpFile);

console.log(`  Extracting...`);
if (assetName.endsWith('.zip')) {
  await extractZip(tmpFile, OUTPUT_DIR);
} else {
  await extractTarGz(tmpFile, OUTPUT_DIR);
}

rmSync(tmpFile);
flattenSubdir(OUTPUT_DIR);

console.log(`\nDone. Binaries ready in src-tauri/binaries/scrcpy-bin/`);
console.log(readdirSync(OUTPUT_DIR).join('\n'));
