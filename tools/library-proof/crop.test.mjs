import assert from 'node:assert/strict';
import { mkdtempSync, realpathSync, rmSync, statSync } from 'node:fs';
import { homedir } from 'node:os';
import { join, resolve } from 'node:path';
import { test } from 'node:test';
import { cli, command, copiedBundle, privateDirectory, proof, takeLibraryLock, waitForIdle } from './commands.mjs';
import { projects } from './projects.mjs';

test('best-moments-camera-crop', { timeout: 285_000 }, async (t) => {
  const [slug, name, referenceFile] = projects.find(([id]) => id === 'best-moments-vertical-reels');
  const source = copiedBundle(slug, name);
  assert(realpathSync(source) === source && statSync(source).isDirectory(), 'Use the private bundle copy');
  const reference = resolve(process.env.PLASTIC_LIBRARY_REFERENCES ?? join(homedir(), 'Development/videos'), referenceFile);
  const times = [2, 7, 10.5, 14, 22, 30.5, 44, 61, 81, 103];
  const threshold = 0.95;
  // Static detail on the right of the camera panel isolates geometry from motion.
  const crop = 'crop=136:384:936:1256,format=gray';
  const dir = mkdtempSync(join(privateDirectory(proof), 'parity-crop-'));
  const project = join(dir, 'untrimmed.plastic');
  const frames = join(dir, 'frames');
  const start = Date.now();
  const remaining = () => ({ timeout: Math.max(1, 270_000 - (Date.now() - start)) });
  const check = (result) => assert(result.ok, result.reason ?? result.stderr);
  let release;
  try {
    release = takeLibraryLock();
    await waitForIdle(dir, 'parity-crop', 0, 600);
    check(await cli(dir, 'import', ['import', source, '--out', project], remaining()));
    check(await cli(dir, 'look', ['look', project, '--at', times.join(','), '--out', frames], remaining()));
    const scores = {};
    for (const [i, time] of times.entries()) {
      const measured = await command(dir, 'ssim-' + i, 'ffmpeg', [
        '-nostdin', '-hide_banner', '-filter_complex_threads', '1',
        '-ss', String(time), '-threads', '1', '-i', reference,
        '-threads', '1', '-i', join(frames, `frame-${time.toFixed(3)}.png`),
        '-filter_complex', `[0:v]${crop}[a];[1:v]${crop}[b];[a][b]ssim`,
        '-frames:v', '1', '-threads', '1', '-f', 'null', '-',
      ], remaining());
      check(measured);
      scores[time] = Number(measured.stderr.match(/SSIM Y:([.\d]+)/)?.[1]);
    }
    t.diagnostic('Luma SSIM by timeline second: ' + JSON.stringify(scores));
    assert(Object.values(scores).every((score) => score >= threshold), `All crop scores must be at least ${threshold}`);
  } finally {
    try { rmSync(dir, { recursive: true, force: true }); }
    finally { release?.(); }
  }
});
