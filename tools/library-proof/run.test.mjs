import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, linkSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { hardwareReadFrames } from './full-probe.mjs';
import { projects } from './projects.mjs';
import { BUNDLE_EXT } from '../format-ids.mjs';

function fixture(t, probeMode = 'ffprobe') {
  const work = mkdtempSync(join(tmpdir(), 'plastic-library-runner-'));
  t.after(() => rmSync(work, { recursive: true, force: true }));
  const runner = join(work, 'tools/library-proof/run.mjs');
  const proof = join(work, '.local/proofs/library');
  mkdirSync(join(work, 'tools/library-proof'), { recursive: true });
  for (const name of ['checks.mjs', 'commands.mjs', 'full-probe.mjs', 'integrity.mjs', 'projects.mjs', 'run.mjs']) {
    cpSync(new URL(name, import.meta.url), join(work, 'tools/library-proof', name));
  }
  cpSync(new URL('../format-ids.mjs', import.meta.url), join(work, 'tools/format-ids.mjs'));
  return { work, proof, run: (...args) => spawnSync(process.execPath, [runner, ...args], {
    encoding: 'utf8', timeout: 15_000,
    env: { ...process.env, PLASTIC_LIBRARY_ACCOUNTS: join(work, 'accounts'),
      PLASTIC_LIBRARY_REFERENCES: join(work, 'references'), PLASTIC_LIBRARY_FULL_PROBE: probeMode },
  }) };
}

test('the hardware probe uses the final frame count and rejects an incomplete or altered decode', () => {
  const progress = 'frame=2\ndup_frames=0\ndrop_frames=0\nprogress=continue\n' +
    'frame=19\ndup_frames=0\ndrop_frames=0\nprogress=end\n';
  assert.equal(hardwareReadFrames(progress), 19);
  assert.throws(() => hardwareReadFrames(progress.replace('progress=end', 'progress=continue')), /did not finish/);
  assert.throws(() => hardwareReadFrames(progress.replace('frame=19', 'frame=0')), /Missing decoded frames/);
  assert.throws(() => hardwareReadFrames(progress.replace('frame=19\ndup_frames=0', 'frame=19\ndup_frames=1')), /duplicated frames/);
  assert.throws(() => hardwareReadFrames(progress.replace('frame=19\ndup_frames=0\ndrop_frames=0', 'frame=19\ndup_frames=0\ndrop_frames=1')), /dropped frames/);
});

test('report rebuild never overwrites a linked file outside the proof directory', (t) => {
  for (const link of [symlinkSync, linkSync]) {
    const { work, proof, run } = fixture(t);
    mkdirSync(proof, { recursive: true });
    const original = join(work, 'original-report');
    const report = join(proof, 'REPORT.md');
    writeFileSync(original, 'keep original\n');
    link(original, report);
    const result = run('--report-only');
    assert.equal(result.status, 0, result.stderr);
    assert.equal(readFileSync(original, 'utf8'), 'keep original\n');
    assert.match(readFileSync(report, 'utf8'), /^# Plastic library proof\n/);
  }
});

test('report rebuild rejects a linked proof ancestor without writing into it', (t) => {
  const { work, run } = fixture(t);
  const external = join(work, 'originals');
  mkdirSync(external);
  symlinkSync(external, join(work, '.local'), 'dir');
  const result = run('--report-only');
  assert.equal(result.status, 1);
  assert.match(result.stderr, /Not a private directory/);
  assert.throws(() => readFileSync(join(external, 'proofs/library/REPORT.md')), { code: 'ENOENT' });
});

function fakeLibrary(t, { empty = false, broken = false, changedBundle = false, staleClone = '', legacyClone = '', joinCase = 'none',
  badMedia = false, drift = '', renderFailure = '', lowDisk = '', badShow = false, probeError = '',
  cleanupReceiptCollision = false, probeMode } = {}) {
  const { work, proof, run } = fixture(t, probeMode);
  const tools = join(work, 'tools/library-proof');
  const bundle = join(work, 'accounts/only/Example' + BUNDLE_EXT);
  mkdirSync(join(bundle, 'cache/transcripts/fixture'), { recursive: true });
  writeFileSync(join(bundle, 'project.json'), JSON.stringify({
    project: { name: 'Example', aspectRatio: '4:3', media: [{ id: 'camera', data: { fileName: 'camera.mov', type: 'video' } }],
      ...(!empty && { tracks: [{ id: 'video' }], timelineItems: [
        { id: 'left', trackId: 'video', type: 'video', mediaItemId: 'camera', startTime: 0, endTime: 0.7, trimStart: 2, trimEnd: 2.7 },
        { id: 'first', trackId: 'video', type: 'video', mediaItemId: 'camera', startTime: 0.7, endTime: 1.5, trimStart: 4, trimEnd: 4.8 },
      ] }) },
  }));
  if (!empty) {
    writeFileSync(join(bundle, 'cache/transcripts/fixture/transcript.json'), JSON.stringify({
      transcription: { mediaId: 'camera', globalWords: [{ word: 'um', start: 0, end: 0.2 }] },
    }));
  }
  if (staleClone) {
    const clone = join(proof, 'example/Example.bundle');
    mkdirSync(join(proof, 'example'), { recursive: true });
    cpSync(bundle, clone, { recursive: true });
    if (staleClone === 'extra-media') writeFileSync(join(clone, 'stale-media.mov'), 'different media bytes');
    else writeFileSync(join(bundle, 'new-media'), 'added after cloning');
  }
  if (legacyClone) {
    mkdirSync(join(proof, 'example'), { recursive: true });
    if (legacyClone === 'input' || legacyClone === 'both') {
      const inputClone = join(proof, 'example', 'input' + BUNDLE_EXT);
      cpSync(bundle, inputClone, { recursive: true });
      if (legacyClone === 'both') writeFileSync(join(inputClone, 'stale-copy'), 'not canonical');
    }
    if (legacyClone === 'named' || legacyClone === 'both') {
      cpSync(bundle, join(proof, 'example', 'Example' + BUNDLE_EXT), { recursive: true });
    }
  }
  writeFileSync(join(tools, 'projects.mjs'), `export const projects = [['example', 'Example', undefined, { empty: ${empty} }]];`);
  renameSync(join(tools, 'commands.mjs'), join(tools, 'commands-real.mjs'));
  // Keep the real orchestration and disk layout. Stub host tools so the test does not wait for HID idle or run a movie.
  writeFileSync(join(tools, 'commands.mjs'), `
import { cpSync, existsSync, mkdirSync, truncateSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { flicks } from './commands-real.mjs';
export * from './commands-real.mjs';
export const plastic = process.execPath;
let spaceSamples = 0;
export const freeBytes = () => (spaceSamples++ === 0 ? 64 : 63) * 1024 ** 3;
let phase;
export const waitForIdle = async (_dir, next) => { phase = next; return 601; };
export const requireSpace = () => {
  if (phase === ${JSON.stringify(lowDisk)}) throw new Error('Disk safety stop: 32.00 GiB free (<33)');
};
const ok = (json, stderr = '') => ({ ok: true, code: 0, json, stderr });
const failed = (stderr) => ({ ok: false, code: 1, stderr });
export async function command(dir, label, _program, args) {
  if (label === 'clone') {
    writeFileSync(${JSON.stringify(join(tools, 'clone.called'))}, 'yes');
    cpSync(args.at(-2), args.at(-1), { recursive: true });
  } else if (label === 'export-decoder') {
    writeFileSync(join(dir, 'export-decoder.json'), ${JSON.stringify('frame=90\ndup_frames=0\ndrop_frames=0\nprogress=end\n')});
  } else {
    if (${empty}) throw new Error('An empty import must not sample or render frames');
    writeFileSync(args.at(-1), 'proof image');
  }
  return ok();
}
const canvas = ${empty ? '{ width: 1440, height: 1080, fps: 30, sample_rate: 48_000 }' : '{ width: 32, height: 24, fps: 60, sample_rate: 48_000 }'};
const original = { id: 'first', type: 'video', media: 'camera', start: flicks * 0.7, end: flicks * 1.5,
  src_in: Math.round(flicks * (4 + ${joinCase === 'moved' ? '2 / 60' : joinCase === 'authored' ? '1 / 60' : '0'})),
  speed: { rate: ${joinCase === 'moved-out' ? '1 + 2 / 60 / 0.8' : '1'} } };
const left = { id: 'left', type: 'video', media: 'camera', start: 0, end: original.start, src_in: 2 * flicks };
const track = { id: 'video', visible: true, items: [left, original, ...${joinCase === 'extra' ? "[{ ...left, id: 'extra' }]" : '[]'}] };
const joins = ${joinCase === 'none' ? '[]' : `[{ item: '${joinCase === 'extra' ? 'extra' : 'first'}', media: 'camera', side: 'in',
  timeline_time: 0.7, source_time: original.src_in / flicks }]`};
export async function cli(dir, label, args) {
  switch (label) {
    case 'import':
      mkdirSync(args.at(-1));
      return ok({ warnings: [], unsupported: 0 });
    case 'source-before': return ok({ project: { name: 'Example', media: { camera: { name: '${badMedia ? 'different.mov' : 'camera.mov'}', type: 'video' } },
      tracks: ${empty ? '[]' : '[track]'}, canvas }, revision: 'rev' });
    case 'show-before':
      return { ...ok({ canvas, duration: ${empty ? 0 : 1.5}, frames: ${empty ? 0 : 90} }), ok: ${!badShow} };
    case 'timeline-tsx': return ok();
    case 'verify-before':
      return { ...ok(), json: { ok: true, errors: 0, problems: [],
        issues: ${empty ? "[{ severity: 'warning', description: 'timeline is empty' }]" : '[]'},
        findings: ${empty ? "[{ severity: 'warning', message: 'timeline is empty' }]" : '[]'},
        joins, join_check_errors: {} } };
    case 'look':
      writeFileSync(join(dir, 'look.jpg'), 'sheet');
      return ok();
    case 'range-render':
      writeFileSync(join(dir, 'range.mp4'), 'range');
      return ok({ joins, join_check_errors: {} });
    case 'render': {
      const failure = ${JSON.stringify(renderFailure)};
      if (failure) {
        const cache = join(dir, 'home', 'code');
        const frame = join(cache, 'frame.png');
        if (failure !== 'open-once' || !existsSync(frame)) {
          mkdirSync(cache, { recursive: true });
          writeFileSync(frame, 'cached frame');
          phase = 'retry';
          const stderr = failure === 'other' ? 'Error: could not read input' :
            'Error: page.setContent: Timeout 30000ms exceeded.';
          writeFileSync(join(dir, 'render.json'), '', { flag: 'wx' });
          writeFileSync(join(dir, 'render.stderr'), stderr, { flag: 'wx' });
          return failed(stderr);
        }
      }
      writeFileSync(args.at(-1), 'movie');
      truncateSync(args.at(-1), 51 * 1024 ** 2);
      if (${cleanupReceiptCollision}) {
        mkdirSync(join(dir, 'home/code'), { recursive: true });
        mkdirSync(join(dir, 'tmp'));
        mkdirSync(join(dir, 'full.mp4.plastic-123-1.tmp'));
        writeFileSync(join(dir, 'export-cleanup.json'), 'existing receipt');
      }
      return ok({ joins, join_check_errors: {} }, ' 1.23 real\\n 4096 maximum resident set size\\n');
    }
    case 'verify-originals':
      ${changedBundle ? `writeFileSync(${JSON.stringify(join(bundle, 'new-file'))}, 'changed original');` : ''}
      return ${broken ? "failed('changed since import')" : 'ok({ checked: 1, changed: 0 })'};
    default: throw new Error('Unstubbed operation: ' + label);
  }
}
export async function probe(_dir, label) {
  if (label === 'range-probe') phase = 'range finished';
  return ok({ streams: [{ codec_type: 'video', width: 32, height: 24, r_frame_rate: '60/1',
    nb_read_frames: ${probeMode === 'videotoolbox' ? "label === 'export-metadata' ? undefined : '90'" :
      drift === 'range' ? "label === 'range-probe' ? '89' : '90'" :
      drift === 'full' ? "label === 'export-probe' ? '89' : '90'" : "'90'"}, duration: '1.5' }],
    format: { duration: '${drift === 'duration' ? '1.7' : '1.5'}' } },
    label === ${JSON.stringify(probeError)} ? 'Error while decoding frame' : '');
}
`);
  const result = run('example');
  const match = result.stdout.match(/example: start \(([^)]+)\)/);
  assert(match, result.stderr);
  const record = JSON.parse(readFileSync(join(proof, match[1], 'result.json'), 'utf8'));
  return { result, record, dir: join(proof, match[1]), proof, work, report: readFileSync(join(proof, 'REPORT.md'), 'utf8') };
}

test('old private bundle clones migrate to the neutral name without recopying or changing the source', (t) => {
  for (const legacyClone of ['input', 'named', 'both']) {
    const { result, record, proof, work } = fakeLibrary(t, { legacyClone });
    assert.equal(result.status, 0, result.stderr);
    const migratedName = (legacyClone === 'input' ? 'input' : 'Example') + BUNDLE_EXT;
    assert.equal(existsSync(join(proof, 'example', migratedName)), false);
    assert.equal(existsSync(join(proof, 'example', 'Example.bundle')), true);
    if (legacyClone === 'both') assert.equal(existsSync(join(proof, 'example', 'input' + BUNDLE_EXT)), true);
    assert.equal(existsSync(join(work, 'tools/library-proof/clone.called')), false, 'live source was copied instead of reusing the private clone');
    assert.equal(record.cloneSha256, record.originalBundle.beforeSha256);
    assert.equal(record.originalBundle.afterSha256, record.originalBundle.beforeSha256);
  }
});

test('a successful render does not hide changed originals', (t) => {
  const { result, record, report } = fakeLibrary(t, { broken: true });
  assert.equal(record.export.ok, true);
  assert.equal(result.status, 1, result.stderr);
  assert.deepEqual(record.failed, ['verify originals']);
  assert.match(result.stderr, /failed: verify originals/);
  assert.match(report, /verify originals/);
});

test('the optional hardware probe records decoded frames with the file metadata', (t) => {
  const { result, record, dir } = fakeLibrary(t, { probeMode: 'videotoolbox' });
  assert.equal(result.status, 0, result.stderr);
  assert.equal(record.export.probeMode, 'videotoolbox');
  const metadata = JSON.parse(readFileSync(join(dir, 'export-probe.json'), 'utf8'));
  assert.equal(metadata.streams[0].nb_read_frames, '90');
  assert.equal(record.export.frames, 90);
});

test('a successful hardware decode does not hide a changed live bundle', (t) => {
  const { result, record, dir } = fakeLibrary(t, { changedBundle: true, probeMode: 'videotoolbox' });
  assert.equal(result.status, 1, result.stderr);
  assert.equal(record.export.ok, true);
  assert.equal(record.originals.ok, true);
  assert.equal(record.originals.changed, 0);
  assert.notEqual(record.originalBundle.beforeSha256, record.originalBundle.afterSha256);
  assert.deepEqual(record.failed, ['source bundle hash']);
  assert.equal(JSON.parse(readFileSync(join(dir, 'export-cleanup.json'))).removed, 'full.mp4');
});

test('an unchanged live bundle does not validate a stale private clone', (t) => {
  const { result, record } = fakeLibrary(t, { staleClone: 'extra-media' });
  assert.equal(result.status, 1, result.stderr);
  assert.equal(record.originalBundle.beforeSha256, record.originalBundle.afterSha256);
  assert.match(record.failed.join('; '), /Private bundle copy differs from original/);
  assert.equal(record.import, undefined);
});

test('a successful originals check does not hide a changed source bundle', (t) => {
  const { result, record } = fakeLibrary(t, { changedBundle: true });
  assert.equal(record.originals.ok, true);
  assert.equal(result.status, 1, result.stderr);
  assert.deepEqual(record.failed, ['source bundle hash']);
  assert.notEqual(record.originalBundle.beforeSha256, record.originalBundle.afterSha256);
});

test('an unchanged original cannot certify a stale private clone', (t) => {
  const { result, record } = fakeLibrary(t, { staleClone: 'missing-media' });
  assert.equal(result.status, 1, result.stderr);
  assert.equal(record.originalBundle.ok, true);
  assert.match(record.failed[0], /Private bundle copy differs from original/);
  assert.equal(record.import, undefined);
});

test('a successful ffprobe exit with decode errors cannot certify a movie', (t) => {
  for (const probeError of ['range-probe', 'export-probe']) {
    const { result, record, dir } = fakeLibrary(t, { probeError });
    const range = probeError === 'range-probe';
    assert.equal(result.status, 1, result.stderr);
    assert.deepEqual(record.failed, [range ? 'range export' : 'full export']);
    assert.match((range ? record.range : record.export).error, /Error while decoding frame/);
    assert.deepEqual(readdirSync(dir).filter((name) => name.endsWith('.mp4')), []);
  }
});

test('a cleanup receipt write failure does not strand staging or frame caches', (t) => {
  const { result, dir } = fakeLibrary(t, { cleanupReceiptCollision: true });
  assert.equal(result.status, 1);
  assert.match(result.stderr, /EEXIST/);
  assert.equal(readFileSync(join(dir, 'export-cleanup.json'), 'utf8'), 'existing receipt');
  const entries = readdirSync(dir, { recursive: true });
  for (const name of ['full.mp4', 'full.mp4.plastic-123-1.tmp', 'home/code', 'tmp']) {
    assert(!entries.includes(name), 'cleanup left ' + name);
  }
});

test('a nonempty project without a reference still executes three distinct look samples', (t) => {
  const { result, record } = fakeLibrary(t);
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(record.look.times, [0.366, 0.75, 1.483]);
  assert.equal(record.export.frames, 90);
});

test('an interrupted show cannot pass just because it printed project JSON', (t) => {
  const { result, record } = fakeLibrary(t, { badShow: true });
  assert.equal(result.status, 1, result.stderr);
  assert.deepEqual(record.failed, ['Could not read the imported project']);
  assert.equal(record.export, undefined);
});

test('a render cannot start below the start floor after waiting or probing', (t) => {
  for (const lowDisk of ['export', 'range finished']) {
    const { result, record } = fakeLibrary(t, { lowDisk });
    assert.equal(result.status, 1, result.stderr);
    assert.deepEqual(record.failed, ['Disk safety stop: 32.00 GiB free (<33)']);
    assert.equal(record.range?.ok, lowDisk === 'range finished' ? true : undefined);
    assert.equal(record.export, undefined);
  }
});

test('a passing run retains hashes and decoded probes but deletes the movies', (t) => {
  const { dir, result, record, report } = fakeLibrary(t);
  assert.equal(result.status, 0, result.stderr);
  assert.equal(record.exportBytes, 51 * 1024 ** 2);
  assert.match(record.originalBundle.beforeSha256, /^[a-f0-9]{64}$/);
  assert.equal(record.cloneSha256, record.originalBundle.beforeSha256);
  assert.equal(record.originalBundle.afterSha256, record.originalBundle.beforeSha256);
  assert.equal(record.originalBundle.ok, true);
  assert(record.minFree > 0 && record.minFree < record.freeBefore && record.minFree <= record.freeAfter);
  assert.equal(record.range.sha256, createHash('sha256').update('range').digest('hex'));
  assert.equal(record.export.sha256, createHash('sha256').update('movie')
    .update(Buffer.alloc(record.exportBytes - 5)).digest('hex'));
  assert.equal(record.export.probeMode, 'ffprobe');
  assert.equal(record.export.video.nb_read_frames, '90');
  const range = JSON.parse(readFileSync(join(dir, 'range-proof.json'), 'utf8'));
  assert.deepEqual(range, record.range);
  assert.equal(range.frames, 90);
  assert.match(report, /90 frames/);
  assert.deepEqual(readdirSync(dir, { recursive: true }).filter((name) => name.endsWith('.mp4')), []);
  assert.equal(JSON.parse(readFileSync(join(dir, 'export-cleanup.json'))).removed, 'full.mp4');
});

test('a page-open timeout retries the full export with completed graphics frames intact', (t) => {
  const { dir, result, record } = fakeLibrary(t, { renderFailure: 'open-once' });
  assert.equal(result.status, 0, result.stderr);
  assert.equal(record.export.frames, 90);
  assert.equal(record.range.frames, 90);
  assert.match(readFileSync(join(dir, 'render-first.stderr'), 'utf8'), /page.setContent: Timeout 30000ms/);
  assert.equal(JSON.parse(readFileSync(join(dir, 'export-cleanup.json'))).removed, 'full.mp4');
});

test('a page-open timeout cannot start a retry below the disk start floor', (t) => {
  const { dir, result, record } = fakeLibrary(t, { renderFailure: 'open-once', lowDisk: 'retry' });
  assert.equal(result.status, 1, result.stderr);
  assert.deepEqual(record.failed, ['Disk safety stop: 32.00 GiB free (<33)']);
  assert.equal(record.range.ok, true);
  assert.equal(record.export, undefined);
  assert.match(readFileSync(join(dir, 'render-first.stderr'), 'utf8'), /page.setContent: Timeout/);
});

test('an unrelated render error fails without a retry', (t) => {
  const { dir, result, record } = fakeLibrary(t, { renderFailure: 'other' });
  assert.equal(result.status, 1, result.stderr);
  assert.deepEqual(record.failed, ['full export']);
  assert.equal(record.export.error, 'Error: could not read input');
  assert.throws(() => readFileSync(join(dir, 'render-first.stderr')), { code: 'ENOENT' });
});

test('a second page-open timeout still fails the run', (t) => {
  const { dir, result, record } = fakeLibrary(t, { renderFailure: 'open-always' });
  assert.equal(result.status, 1, result.stderr);
  assert.deepEqual(record.failed, ['full export']);
  assert.match(readFileSync(join(dir, 'render-first.stderr'), 'utf8'), /page.setContent: Timeout 30000ms/);
  assert.match(record.export.error, /page.setContent: Timeout 30000ms/);
});

test('an authored join within one frame passes and stays in the advisory receipt', (t) => {
  const { result, record, report } = fakeLibrary(t, { joinCase: 'authored' });
  assert.equal(result.status, 0, result.stderr);
  assert.deepEqual(record.authoredJoins, [{ item: 'first', media: 'camera', side: 'in', timelineTime: 0.7,
    sourceTime: 4 + 1 / 60, savedTimelineTime: 0.7, savedSourceIn: 4, savedSourceOut: 4.8 }]);
  assert.equal(record.range.joins, 1);
  assert.equal(record.export.joins, 1);
  assert.match(report, /1 authored advisory/);
});

test('a new mid-speech join fails even on a matching source', (t) => {
  const { result, record } = fakeLibrary(t, { joinCase: 'extra' });
  assert.equal(result.status, 1, result.stderr);
  assert.deepEqual(record.failed, ['Added cut: extra']);
  assert.equal(record.export, undefined);
});

test('a saved cut moved by two frames fails', (t) => {
  const { result, record } = fakeLibrary(t, { joinCase: 'moved' });
  assert.equal(result.status, 1, result.stderr);
  assert.deepEqual(record.failed, ['Moved cut: first source in']);
  assert.equal(record.export, undefined);
});

test('a matching source in point does not excuse a moved source out point', (t) => {
  const { result, record } = fakeLibrary(t, { joinCase: 'moved-out' });
  assert.equal(result.status, 1, result.stderr);
  assert.deepEqual(record.failed, ['Moved cut: first source out']);
  assert.equal(record.export, undefined);
});

test('the expected frame count does not excuse the wrong container duration', (t) => {
  const { result, record } = fakeLibrary(t, { drift: 'duration' });
  assert.equal(result.status, 1, result.stderr);
  assert.equal(record.export.frames, 90);
  assert.match(record.export.error, /Container duration/);
  assert.match(record.range.error, /Container duration/);
});

test('a one-frame range drift fails even when the full export matches', (t) => {
  const { dir, result, record } = fakeLibrary(t, { drift: 'range' });
  assert.equal(result.status, 1, result.stderr);
  assert.equal(record.export.frames, 90);
  assert.match(record.range.error, /Decoded frame count/);
  assert.deepEqual(record.failed, ['range export']);
  const receipt = JSON.parse(readFileSync(join(dir, 'range-proof.json'), 'utf8'));
  assert.equal(receipt.ok, false);
  assert.match(receipt.error, /Decoded frame count/);
  assert.equal(receipt.sha256, createHash('sha256').update('range').digest('hex'));
  assert.equal(receipt.decodedFrames, 89);
  assert.throws(() => readFileSync(join(dir, 'range.mp4')), { code: 'ENOENT' });
});

test('a one-frame full export drift fails even when the range matches', (t) => {
  const { dir, result, record } = fakeLibrary(t, { drift: 'full' });
  assert.equal(result.status, 1, result.stderr);
  assert.equal(record.range.frames, 90);
  assert.match(record.export.error, /Decoded frame count/);
  assert.deepEqual(record.failed, ['full export']);
  assert.equal(record.export.sha256, createHash('sha256').update('movie')
    .update(Buffer.alloc(record.exportBytes - 5)).digest('hex'));
  assert.equal(record.export.video.nb_read_frames, '89');
  assert.throws(() => readFileSync(join(dir, 'full.mp4')), { code: 'ENOENT' });
});

test('a shorter verifier range still checks exact bounds and decoded frames', (t) => {
  for (const [slug, fps, to, frames] of [
    ['make-7-vertical-reels-9', 30, 2, 30],
    ['cancelling-my-openai-plan', 60, 5, 240],
  ]) {
    const { work } = fixture(t);
    const seconds = to - 1;
    const configuredSeconds = projects.find(([id]) => id === slug)?.[3]?.parityRangeSeconds;
    writeFileSync(join(work, 'tools/library-proof/commands.mjs'), `
import assert from 'node:assert/strict';
import { writeFileSync } from 'node:fs';
export const flicks = 705_600_000;
export const read = () => { throw new Error('Unexpected read'); };
export async function cli(_dir, label, args) {
  assert.equal(label, 'range-render');
  assert.deepEqual(args.slice(-4), ['--from', '1', '--to', '${to}']);
  writeFileSync(args[3], 'range');
  return { ok: true, json: { joins: [], join_check_errors: {} } };
}
export async function probe() {
  return { ok: true, stderr: '', json: { streams: [{ codec_type: 'video', width: 32, height: 24, r_frame_rate: '${fps}/1',
    nb_read_frames: '${frames}', duration: '${seconds}' }], format: { duration: '${seconds}' } } };
}
`);
    const result = spawnSync(process.execPath, ['--input-type=module', '-e', `
    import { checkRange } from './tools/library-proof/checks.mjs';
    const canvas = { width: 32, height: 24, fps: ${fps}, sample_rate: 48_000 };
    console.log(JSON.stringify(await checkRange(process.cwd(), 'input.plastic', { canvas, duration: 20 }, [], { seconds: ${configuredSeconds} })));
  `], { cwd: work, encoding: 'utf8', timeout: 15_000 });
    assert.equal(result.status, 0, result.stderr);
    assert.deepEqual(JSON.parse(result.stdout), { ok: true, from: 1, to, frames, duration: seconds, joins: 0,
      sha256: createHash('sha256').update('range').digest('hex') });
  }
});

test('an expected empty import keeps the canvas and media and verifies without rendering', (t) => {
  const { result, record } = fakeLibrary(t, { empty: true });
  assert.equal(result.status, 0, result.stderr);
  assert.equal(record.sourceDuration, 0);
  assert.equal(record.originals.ok, true);
  assert.equal(record.export, undefined);
  assert.equal(record.contact, undefined);
  assert.deepEqual(record.empty, { ok: true, canvas: { width: 1440, height: 1080, fps: 30, sample_rate: 48_000 },
    mediaCount: 1 });
});

test('an empty import with the wrong media name fails', (t) => {
  const { result, record } = fakeLibrary(t, { empty: true, badMedia: true });
  assert.equal(result.status, 1, result.stderr);
  assert.match(record.error, /Media IDs, names and types must match the bundle/);
});
