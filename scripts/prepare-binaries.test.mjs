import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, mkdir, writeFile, readFile, readdir, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { unpackBinaries } from './prepare-binaries.mjs';

// Small ZIPs with the same versioned directory layout as the upstream release.
const archives = {
  complete: 'UEsDBBQAAAAAAAAAIVwAAAAAAAAAAAAAAAAVAAAAc2NyY3B5LXdpbjY0LWZpeHR1cmUvUEsDBBQAAAAAAAAAIVxLu30+DgAAAA4AAAAfAAAAc2NyY3B5LXdpbjY0LWZpeHR1cmUvc2NyY3B5LmV4ZXNjcmNweSBmaXh0dXJlUEsDBBQAAAAAAAAAIVz6CLsxCwAAAAsAAAAcAAAAc2NyY3B5LXdpbjY0LWZpeHR1cmUvYWRiLmV4ZWFkYiBmaXh0dXJlUEsDBBQAAAAAAAAAIVxu2OsCDgAAAA4AAAAiAAAAc2NyY3B5LXdpbjY0LWZpeHR1cmUvc2NyY3B5LXNlcnZlcnNlcnZlciBmaXh0dXJlUEsBAhQDFAAAAAAAAAAhXAAAAAAAAAAAAAAAABUAAAAAAAAAAAAQAO1BAAAAAHNjcmNweS13aW42NC1maXh0dXJlL1BLAQIUAxQAAAAAAAAAIVxLu30+DgAAAA4AAAAfAAAAAAAAAAAAAACkgTMAAABzY3JjcHktd2luNjQtZml4dHVyZS9zY3JjcHkuZXhlUEsBAhQDFAAAAAAAAAAhXPoIuzELAAAACwAAABwAAAAAAAAAAAAAAKSBfgAAAHNjcmNweS13aW42NC1maXh0dXJlL2FkYi5leGVQSwECFAMUAAAAAAAAACFcbtjrAg4AAAAOAAAAIgAAAAAAAAAAAAAApIHDAAAAc2NyY3B5LXdpbjY0LWZpeHR1cmUvc2NyY3B5LXNlcnZlclBLBQYAAAAABAAEACoBAAARAQAAAAA=',
  empty: 'UEsDBBQAAAAAAAAAIVwAAAAAAAAAAAAAAAAVAAAAc2NyY3B5LXdpbjY0LWZpeHR1cmUvUEsBAhQDFAAAAAAAAAAhXAAAAAAAAAAAAAAAABUAAAAAAAAAAAAQAO1BAAAAAHNjcmNweS13aW42NC1maXh0dXJlL1BLBQYAAAAAAQABAEMAAAAzAAAAAAA=',
  incomplete: 'UEsDBBQAAAAAAAAAIVxLu30+DgAAAA4AAAAfAAAAc2NyY3B5LXdpbjY0LWZpeHR1cmUvc2NyY3B5LmV4ZXNjcmNweSBmaXh0dXJlUEsBAhQDFAAAAAAAAAAhXEu7fT4OAAAADgAAAB8AAAAAAAAAAAAAAKSBAAAAAHNjcmNweS13aW42NC1maXh0dXJlL3NjcmNweS5leGVQSwUGAAAAAAEAAQBNAAAASwAAAAAA',
};

async function withArchive(contents, run) {
  const root = await mkdtemp(join(tmpdir(), "metabook scrcpy's-"));
  const archive = join(root, 'scrcpy.zip');
  const output = join(root, 'scrcpy-bin');
  try {
    await mkdir(output);
    await writeFile(archive, contents);
    await run(archive, output);
  } finally {
    await rm(root, { recursive: true, force: true });
  }
}

test('unpacks and flattens a complete bundle in a path with spaces and an apostrophe', async () => {
  await withArchive(Buffer.from(archives.complete, 'base64'), async (archive, output) => {
    await unpackBinaries(archive, output);
    assert.deepEqual((await readdir(output)).sort(), ['adb.exe', 'scrcpy-server', 'scrcpy.exe']);
    assert.equal(await readFile(join(output, 'scrcpy.exe'), 'utf8'), 'scrcpy fixture');
    assert.equal(await readFile(join(output, 'adb.exe'), 'utf8'), 'adb fixture');
    assert.equal(await readFile(join(output, 'scrcpy-server'), 'utf8'), 'server fixture');
  });
});

for (const kind of ['empty', 'incomplete']) {
  test(`rejects an ${kind} bundle even when the extractor exits successfully`, async () => {
    await withArchive(Buffer.from(archives[kind], 'base64'), async (archive, output) => {
      await assert.rejects(unpackBinaries(archive, output), /missing or empty.*adb\.exe/);
    });
  });
}

test('rejects a corrupt archive and surfaces the extraction error', async () => {
  await withArchive('not a zip file', async (archive, output) => {
    await assert.rejects(unpackBinaries(archive, output), /Command failed/);
  });
});
