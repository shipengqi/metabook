import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, writeFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';

test('scanner covers maps, split canaries, release overrides, missing files and path-only failures', async () => {
  const root = await mkdtemp(join(tmpdir(), 'metabook-bundle-scan-'));
  const file = join(root, 'artifact.map');
  const scan = (...args) => spawnSync(process.execPath, ['scripts/check-api-key-bundle.mjs', ...args], {encoding:'utf8'});
  try {
    await writeFile(file, 'clean bundle');
    assert.equal(scan('--release',root).status, 0);
    const canary = 'metabook-public-canary-not-a-credential-2026';
    await writeFile(file, 'x'.repeat(65520) + canary);
    const found = scan(root);
    assert.equal(found.status, 1);
    assert.equal(found.stderr.trim(), file);
    assert.equal(found.stderr.includes(canary), false);
    for (const token of ['METABOOK_E2E_VALIDATE_URL', 'METABOOK_E2E_CREDENTIAL_NAMESPACE', 'release-override-canary']) {
      await writeFile(file, token);
      assert.equal(scan(root).status, 0);
      assert.equal(scan('--release',root).status, 1);
    }
    assert.equal(scan(join(root, 'missing')).status, 1);
    assert.equal(scan().status, 2);
  } finally { await rm(root, {recursive:true,force:true}); }
});
