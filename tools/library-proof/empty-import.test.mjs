import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { cpSync, createReadStream, lstatSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { test } from 'node:test';
import { cli, read, root } from './commands.mjs';

function privateBundle(slug, name) {
  // Worktrees can share .local. Resolve only that link, not any link under the proof tree.
  let dir = realpathSync(join(root, '.local'));
  for (const part of ['proofs', 'library', slug, name + '.bundle']) {
    dir = join(dir, part);
    assert(lstatSync(dir, { throwIfNoEntry: false })?.isDirectory(),
      'Prepare the private same-name bundle copy first: ' + dir);
  }
  return dir;
}

async function snapshot(dir) {
  const entries = [];
  for (const name of readdirSync(dir).sort()) {
    const path = join(dir, name);
    const entry = lstatSync(path);
    if (entry.isDirectory()) {
      entries.push([name, await snapshot(path)]);
    } else {
      assert(entry.isFile(), 'Expected a regular file: ' + path);
      const hash = createHash('sha256');
      for await (const chunk of createReadStream(path)) hash.update(chunk);
      entries.push([name, hash.digest('hex')]);
    }
  }
  return entries;
}

function stage(source, bundle, manifest, hasRecipe) {
  mkdirSync(bundle);
  if (hasRecipe) cpSync(join(source, 'recipe'), join(bundle, 'recipe'), { recursive: true });
  const expectedPaths = new Map();
  for (const [index, record] of manifest.media.entries()) {
    const { mediaId, nativePath, ownedByBundle } = record;
    const folder = ownedByBundle ? 'media' : 'linked';
    const name = ownedByBundle ? basename(nativePath) : `video-${index}.mov`;
    assert(name && name !== '.' && name !== '..', 'Invalid media name in proof input');
    mkdirSync(join(bundle, folder), { recursive: true });
    const file = join(bundle, folder, name);
    if (ownedByBundle) {
      const owned = join(source, 'media', name);
      assert(lstatSync(owned).isFile() && realpathSync(owned) === owned, 'Expected private bundled media');
      cpSync(owned, file, { force: false, errorOnExist: true });
      record.nativePath = `${folder}/${name}`;
    } else {
      // This is a path-resolution check, not a decode check. Never touch the original linked recording.
      writeFileSync(file, '', { flag: 'wx' });
      record.nativePath = file;
    }
    assert(!expectedPaths.has(mediaId), 'Duplicate media record');
    expectedPaths.set(mediaId, file);
  }
  writeFileSync(join(bundle, 'project.json'), JSON.stringify(manifest), { flag: 'wx' });
  return expectedPaths;
}

for (const [slug, name, audio, video, hasRecipe] of [
  ['match-cut-sfx-edit', 'Match-Cut SFX Edit', 12, 2, true],
  ['untitled-project', 'Untitled Project', 0, 0, false],
]) {
  test(slug, { timeout: 120_000 }, async (t) => {
    const source = privateBundle(slug, name);
    const before = await snapshot(source);
    const manifest = read(join(source, 'project.json'));
    const expected = manifest.project.media;
    assert.equal(expected.length, audio + video);
    assert.equal(expected.filter(({ data }) => data.type === 'audio').length, audio);
    assert.equal(expected.filter(({ data }) => data.type === 'video').length, video);
    assert(expected.every(({ data }) => data.filePath == null), 'Media must resolve through the staged manifest');
    assert.equal(manifest.media.length, expected.length);
    const types = new Map(expected.map(({ id, data }) => [id, data.type]));
    for (const { mediaId, ownedByBundle } of manifest.media) {
      assert.equal(types.get(mediaId), ownedByBundle ? 'audio' : 'video');
    }
    assert.deepEqual(manifest.project.tracks ?? [], []);
    assert.deepEqual(manifest.project.timelineItems ?? [], []);

    const recipe = before.find(([name]) => name === 'recipe')?.[1];
    assert.equal(recipe !== undefined, hasRecipe, 'Expected recipe in the private copy');
    const dir = mkdtempSync(join(tmpdir(), 'empty-import-'));
    const bundle = join(dir, name + '.bundle');
    const project = join(dir, 'projects', name + '.plastic');
    const run = async (label, args) => {
      const result = await cli(dir, label, args, { timeout: 25_000 });
      assert(result.ok, label + ': ' + (result.reason || result.stderr || JSON.stringify(result.json)));
      return result.json;
    };
    let staged;
    try {
      const expectedPaths = stage(source, bundle, manifest, hasRecipe);
      staged = await snapshot(bundle);
      const imported = await run('import', ['import', bundle, '--out', project]);
      assert.deepEqual(imported.warnings, []);
      assert.equal(imported.media, expected.length);

      const shown = await run('show', ['show', project]);
      assert.equal(shown.id, manifest.project.id);
      assert.equal(shown.media_count, expected.length);
      assert.deepEqual(shown.tracks, []);
      assert.equal(shown.duration, 0);

      const { media } = await run('media', ['media', 'ls', project]);
      assert.deepEqual(media.map(({ id }) => id).sort(), expected.map(({ id }) => id).sort());
      for (const { id, data } of expected) {
        const actual = media.find((entry) => entry.id === id);
        assert.equal(actual.name, data.fileName);
        assert.equal(actual.kind.type, data.type);
        assert.equal(actual.items, 0);
        assert.equal(actual.exists, true, data.fileName);
        assert.equal(actual.path, expectedPaths.get(id), data.fileName);
      }

      const importedRecipe = join(project, 'recipe');
      const recipeEntry = lstatSync(importedRecipe, { throwIfNoEntry: false });
      if (hasRecipe) {
        assert(recipeEntry?.isDirectory(), 'Expected the imported project recipe directory');
        assert.deepEqual(await snapshot(importedRecipe), recipe);
      } else {
        assert.equal(recipeEntry, undefined);
      }

      t.diagnostic(`${audio} bundled audio, ${video} scratch video references; empty timeline`);
      const verified = await run('verify', ['verify', project]);
      assert.equal(verified.ok, true);
      assert.equal(verified.errors, 0);
      assert.deepEqual(verified.issues.map(({ severity, description }) => [severity, description]),
        [['warning', 'timeline is empty']]);
      assert.deepEqual(verified.join_check_errors, {});
      assert.deepEqual(await run('fix-joins', ['verify', project, '--fix-joins']), verified);
    } finally {
      try {
        if (staged) assert.deepEqual(await snapshot(bundle), staged, 'Import must leave the staged bundle unchanged');
        assert.deepEqual(await snapshot(source), before, 'Import must leave the private copy unchanged');
      }
      finally { rmSync(dir, { recursive: true, force: true }); }
    }
  });
}
