// Scan artifacts without printing matching content. Canary is public and valueless.
import { createReadStream } from 'node:fs';
import { stat, readdir, realpath } from 'node:fs/promises';
import { resolve, join } from 'node:path';

const args = process.argv.slice(2);
const release = args.includes('--release');
const paths = args.filter(arg => arg !== '--release');
const needles = [Buffer.from('metabook-public-canary-not-a-credential-2026')];
if (release) {
  for (const token of ['METABOOK_E2E_VALIDATE_URL', 'METABOOK_E2E_CREDENTIAL_NAMESPACE', 'release-override-canary']) {
    needles.push(Buffer.from(token));
  }
}
if (!paths.length) {
  console.error('Usage: node scripts/check-api-key-bundle.mjs [--release] <dist/maps/binary paths...>');
  process.exit(2);
}
const visited = new Set();
let failed = false;
const overlap = Math.max(...needles.map(n => n.length)) - 1;
async function scan(path) {
  try {
    const canonical = await realpath(path);
    if (visited.has(canonical)) return;
    visited.add(canonical);
    const info = await stat(path);
    if (info.isDirectory()) {
      for (const entry of await readdir(path)) await scan(join(path, entry));
    } else if (info.isFile()) {
      let tail = Buffer.alloc(0);
      for await (const chunk of createReadStream(path)) {
        const data = Buffer.concat([tail, chunk]);
        if (needles.some(needle => data.includes(needle))) {
          console.error(path);
          failed = true;
          break;
        }
        tail = data.subarray(Math.max(0, data.length - overlap));
      }
    }
  } catch {
    // Missing or unreadable artifacts are failures, not successful empty scans.
    console.error(path);
    failed = true;
  }
}
for (const path of paths) await scan(resolve(path));
process.exitCode = failed ? 1 : 0;
