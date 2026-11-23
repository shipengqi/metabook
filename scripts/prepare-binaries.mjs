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
import { join, dirname, basename, resolve } from 'path';
import { fileURLToPath } from 'url';
import { pipeline } from 'stream/promises';
import { execFile } from 'child_process';
import { promisify } from 'util';
import https from 'https';

const execFileAsync = promisify(execFile);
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
  // Windows ships bsdtar, which handles ZIPs without PowerShell's
  // Expand-Archive module. Pass paths as arguments without a shell.
  if (process.platform === 'win32') {
    await execFileAsync('tar.exe', ['-xf', zipPath, '-C', outDir]);
  } else {
    await execFileAsync('unzip', ['-o', zipPath, '-d', outDir]);
  }
}

async function extractTarGz(tgzPath, outDir) {
  await execFileAsync('tar', ['-xzf', tgzPath, '-C', outDir]);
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

export async function unpackBinaries(archivePath, outDir) {
  if (archivePath.endsWith('.zip')) {
    await extractZip(archivePath, outDir);
  } else {
    await extractTarGz(archivePath, outDir);
  }
  flattenSubdir(outDir);

  // An extractor's zero exit code is not enough: an empty output used to
  // report success here and fail later in Tauri's resource-glob validation.
  const missing = ['adb.exe', 'scrcpy.exe', 'scrcpy-server'].filter(name => {
    const path = join(outDir, name);
    return !existsSync(path) || !statSync(path).isFile() || statSync(path).size === 0;
  });
  if (missing.length > 0) {
    throw new Error(`scrcpy bundle missing or empty required files: ${missing.join(', ')} (in ${outDir})`);
  }
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

async function main() {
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
  await unpackBinaries(tmpFile, OUTPUT_DIR);

  rmSync(tmpFile);

  console.log(`\nDone. Binaries ready in src-tauri/binaries/scrcpy-bin/`);
  console.log(readdirSync(OUTPUT_DIR).join('\n'));
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await main();
}
