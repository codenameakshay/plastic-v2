import assert from 'node:assert/strict';
import {
  existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync,
  renameSync, rmSync, statSync, writeFileSync,
} from 'node:fs';
import { homedir } from 'node:os';
import { join, relative, resolve } from 'node:path';
import { cli, command, copiedBundle, freeBytes, plastic, privateDirectory, probe, proof, read, removeFullExportStaging, requireSpace, takeLibraryLock, waitForIdle } from './commands.mjs';
import { checkAuthoredJoins, checkEmpty, checkEmptyVerification, checkProbe, checkRange, checkRenderJoins, checkSavedTimeline } from './checks.mjs';
import { fullProbeMode, probeFull } from './full-probe.mjs';
import { projects } from './projects.mjs';
import { hashBundle, sha256File } from './integrity.mjs';
import { BUNDLE_EXT, LIBRARY_DIR } from '../format-ids.mjs';

const accounts = resolve(process.env.PLASTIC_LIBRARY_ACCOUNTS ?? join(homedir(), LIBRARY_DIR));
const videos = resolve(process.env.PLASTIC_LIBRARY_REFERENCES ?? join(homedir(), 'Development/videos'));
const selected = process.argv.slice(2);
const index = new Map(projects.map((row) => [row[0], row]));
const inputName = 'input.plastic';
const hour = 60 * 60_000;
const put = (path, data) => writeFileSync(path, JSON.stringify(data, null, 2) + '\n', { flag: 'wx' });
function status(r) {
  const lines = r.stderr.trim().split('\n').filter(Boolean);
  const drawTimeouts = lines.filter((line) => line.includes('code draw check timed out (')).length;
  const drawRetries = lines.reduce((sum, line) =>
    sum + Number(line.match(/^code draw check (?:open|frame): retries: (\d+)$/)?.[1] ?? 0), 0);
  const error = drawTimeouts ? drawTimeouts + ' draw checks timed out' :
    lines.find((line) => line.startsWith('Error:')) ??
    lines.findLast((line) => !line.startsWith('code draw check ') && !line.startsWith('{"stage":')) ??
    (r.signal ? 'signal ' + r.signal : 'exit ' + r.code);
  return { ok: r.ok, exit: r.code, signal: r.signal, reason: r.reason,
    error: r.ok ? undefined : error, drawTimeouts: drawTimeouts || undefined, drawRetries: drawRetries || undefined };
}

function bundles() {
  const found = new Map();
  for (const account of readdirSync(accounts, { withFileTypes: true }).filter((entry) => entry.isDirectory())) {
    const dir = join(accounts, account.name);
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      if (!entry.isDirectory() || !entry.name.endsWith(BUNDLE_EXT)) continue;
      assert(!found.has(entry.name), 'Ambiguous project across accounts: ' + entry.name);
      found.set(entry.name, join(dir, entry.name));
    }
  }
  const expected = projects.map(([, name]) => name + BUNDLE_EXT).sort();
  assert.deepEqual([...found.keys()].sort(), expected, 'The live library changed; review the project manifest');
  return found;
}

async function copy(dir, projectDir, slug, name, source) {
  const target = copiedBundle(slug, name);
  for (const old of [join(projectDir, name + BUNDLE_EXT), join(projectDir, 'input' + BUNDLE_EXT)]) {
    if (existsSync(target) || !existsSync(old)) continue;
    assert(lstatSync(old).isDirectory());
    renameSync(old, target); // Reuse an earlier private clone without copying the live bundle again.
    break;
  }
  if (!existsSync(target)) {
    const staging = join(dir, 'copy.bundle');
    const result = await command(dir, 'clone', '/bin/cp', ['-c', '-R', source, staging]);
    assert(result.ok, result.reason ?? result.stderr);
    renameSync(staging, target);
  }
  assert(lstatSync(target).isDirectory() && realpathSync(target) === target, 'Not a private bundle copy');
  return target;
}

function transcript(bundle, project, source) {
  const cache = join(bundle, 'cache/transcripts');
  if (!existsSync(cache)) return { caches: 0, words: 0 };
  const files = readdirSync(cache, { withFileTypes: true })
    .filter((d) => d.isDirectory()).map((d) => join(cache, d.name, 'transcript.json')).filter(existsSync);
  // Multiple models can cache the same media. Use the latest cache per source.
  files.sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs || a.localeCompare(b));
  const byMedia = new Map();
  for (const file of files) {
    const data = read(file).transcription;
    if (!data || !Object.hasOwn(source.media, data.mediaId) || byMedia.has(data.mediaId)) continue;
    const raw = data.globalWords ?? data.segments?.flatMap((segment) => segment.words ?? []) ?? [];
    const words = raw.flatMap(({ word, punctuatedWord, start, end }) =>
      typeof word === 'string' && word.trim() && Number.isFinite(start) && Number.isFinite(end) && end > start && start >= 0
        ? [{ text: punctuatedWord ?? word, start, end, media: data.mediaId, src: [start, end] }] : []);
    if (words.length) byMedia.set(data.mediaId, words);
  }
  const words = [...byMedia.values()].flat();
  if (words.length) put(join(project, 'transcript.json'), words);
  return { caches: files.length, matchedSources: byMedia.size, words: words.length };
}

function findingSummary(result) {
  const data = result.json ?? {};
  const countKeys = (map) => map ? Object.keys(map).length : undefined;
  return {
    ...status(result), valid: data.ok === true, problems: data.problems ?? [], joins: data.joins?.length,
    joinCheckErrors: countKeys(data.join_check_errors), findings: data.findings?.length,
    errors: data.findings?.filter((f) => f.severity === 'error').length,
    unsupported: [...new Set(data.unsupported?.flatMap((item) => item.attributes))].sort(),
  };
}

function measured(result, stderr) {
  const { streams, format } = result.json ?? {};
  const video = streams?.find((s) => s.codec_type === 'video');
  const audio = streams?.find((s) => s.codec_type === 'audio');
  const delta = (a, b) => a !== undefined && b !== undefined ? Number(a) - Number(b) : undefined;
  const value = (n) => n === undefined ? undefined : Number(n);
  return {
    seconds: value(stderr.match(/^\s*([\d.]+)\s+real\b/m)?.[1]),
    rssBytes: value(stderr.match(/^\s*(\d+)\s+maximum resident set size\b/m)?.[1]),
    frames: Number(video?.nb_read_frames) || undefined, duration: Number(format?.duration) || undefined,
    video, audio, audioMinusVideoStart: delta(audio?.start_time, video?.start_time),
    audioMinusVideoDuration: delta(audio?.duration, video?.duration),
  };
}

async function contact(dir, reference, output, row) {
  const sources = [reference, output];
  const durations = [row.reference.duration, row.export?.duration];
  const frames = [];
  const times = [];
  for (let i = 0; i < 10; i++) {
    const sample = [];
    for (const [side, file] of sources.entries()) {
      const time = durations[side] ? durations[side] * (i + 0.5) / 10 : undefined;
      const frame = join(dir, 'sample-' + i + '-' + side + '.png');
      const scale = 'scale=320:200:force_original_aspect_ratio=decrease,pad=320:200:(ow-iw)/2:(oh-ih)/2,setsar=1';
      const args = file && time !== undefined ? ['-ss', time.toFixed(6), '-i', file, '-vf', scale]
        : ['-f', 'lavfi', '-i', 'color=c=0x303238:s=320x200:r=1'];
      const result = await command(dir, 'sample-' + i + '-' + side, 'ffmpeg',
        ['-nostdin', '-v', 'error', ...args, '-frames:v', '1', '-threads', '1', frame]);
      assert(result.ok && existsSync(frame), 'Frame sample failed: ' + result.stderr);
      frames.push(frame);
      sample.push(time ?? null);
    }
    times.push(sample);
  }
  const sheet = join(dir, 'contact.jpg');
  const layout = frames.map((_, i) => (i % 2 * 324) + '_' + (Math.floor(i / 2) * 204)).join('|');
  const result = await command(dir, 'contact', 'ffmpeg', ['-nostdin', '-v', 'error',
    ...frames.flatMap((frame) => ['-i', frame]), '-filter_complex',
    'xstack=inputs=20:layout=' + layout + ':fill=black', '-frames:v', '1', '-threads', '1', '-q:v', '3', sheet]);
  assert(result.ok && existsSync(sheet), result.stderr);
  row.contact = relative(proof, sheet);
  row.sampleSeconds = times;
}

async function renderFull(dir, imported, output) {
  const args = ['render', imported, '--out', output];
  const start = performance.now();
  const timeout = 24 * hour;
  const first = await cli(dir, 'render', args, { timed: true, timeout });
  const remaining = timeout - (performance.now() - start);
  if (first.ok || first.code !== 1 || first.reason || first.signal || remaining <= 0 || existsSync(output) ||
      !/^Error: page\.setContent: Timeout \d+ms exceeded\.$/m.test(first.stderr)) return first;

  for (const ext of ['json', 'stderr']) {
    renameSync(join(dir, 'render.' + ext), join(dir, 'render-first.' + ext));
  }
  removeFullExportStaging(dir);
  requireSpace();
  console.log('Retrying full render after Chromium page-open timeout; retaining completed graphics frames');
  return cli(dir, 'render', args, { timed: true, timeout: remaining });
}

async function project(rowInfo, source) {
  const [slug, name, referencePath, { empty = false } = {}] = rowInfo;
  const folder = privateDirectory(join(proof, slug));
  const dir = mkdtempSync(join(folder, 'run-'));
  const output = join(dir, 'full.mp4');
  const row = { slug, name, run: relative(proof, dir), plastic, started: new Date().toISOString(), freeBefore: freeBytes() };
  const sampleDisk = () => { row.minFree = Math.min(row.minFree ?? row.freeBefore, freeBytes()); };
  const disk = setInterval(sampleDisk, 2000).unref();
  console.log(slug + ': start (' + row.run + ')');
  try {
    await waitForIdle(dir, 'project');
    requireSpace();
    row.plasticSha256 = await sha256File(plastic);
    row.originalBundle = { beforeSha256: await hashBundle(source) };
    const bundle = await copy(dir, folder, slug, name, source);
    row.cloneSha256 = await hashBundle(bundle);
    assert.equal(row.cloneSha256, row.originalBundle.beforeSha256, 'Private bundle copy differs from original: ' + bundle);
    const imported = join(dir, inputName);
    const reference = referencePath ? join(videos, referencePath) : undefined;
    const refProbe = reference && existsSync(reference) ? await probe(dir, 'reference-probe', reference) : undefined;
    row.reference = { file: referencePath, found: !!refProbe?.ok, ...measured(refProbe ?? {}, '') };
    const ingest = await cli(dir, 'import', ['import', bundle, '--out', imported], { timeout: 2 * hour });
    row.import = { ...status(ingest), ...ingest.json };
    if (ingest.ok) {
      const before = await cli(dir, 'source-before', ['source', 'print', imported]);
      const shown = await cli(dir, 'show-before', ['show', imported]);
      const tsx = await cli(dir, 'timeline-tsx', ['source', 'print', imported, '--tsx']);
      assert(before.ok && shown.ok && shown.json && tsx.ok, 'Could not read the imported project');
      const show = shown.json;
      row.canvas = show.canvas;
      row.sourceDuration = show.duration;
      row.transcript = transcript(bundle, imported, before.json.project);
      const initialVerify = await cli(dir, 'verify-before', ['verify', imported]);
      row.before = findingSummary(initialVerify);
      if (empty) {
        checkEmptyVerification(initialVerify);
        row.empty = checkEmpty(bundle, before.json.project, show);
      } else {
        assert(initialVerify.ok && row.before.valid, 'Verify failed: ' + (initialVerify.reason ?? (initialVerify.stderr || JSON.stringify(initialVerify.json))));
        const saved = read(join(bundle, 'project.json')).project;
        const timeline = checkSavedTimeline(saved, before.json.project, show);
        const { frames: expectedFrames, canvas } = timeline;
        row.savedTimeline = { duration: timeline.duration, frames: expectedFrames, clips: timeline.cuts.size };
        row.authoredJoins = checkAuthoredJoins(initialVerify, timeline);
        // The CLI rounds to milliseconds, then rounds up to a frame. Stay on or below each frame.
        const indices = new Set([Math.floor(expectedFrames / 4), Math.floor(expectedFrames / 2), expectedFrames - 1]);
        const times = [...indices].map((frame) => Math.floor(frame * 1000 / canvas.fps) / 1000);
        const look = await cli(dir, 'look', ['look', imported, '--at', times.map((t) => t.toFixed(6)).join(','),
          '--out', join(dir, 'look'), '--sheet', join(dir, 'look.jpg'), '--width', '480']);
        row.look = { ...status(look), times, sheet: existsSync(join(dir, 'look.jpg')) };
        const idle = await waitForIdle(dir, 'export');
        requireSpace();
        try { row.range = await checkRange(dir, imported, timeline, row.authoredJoins); }
        catch (error) { row.range = { ok: false, error: error.message }; }
        requireSpace();
        row.freeBeforeExport = freeBytes();
        console.log(slug + ': render at ' + idle + 's HID idle');
        const render = await renderFull(dir, imported, output);
        row.export = { ...status(render), ...measured({}, render.stderr), idle, expectedFrames };
        if (render.ok) {
          assert(existsSync(output) && statSync(output).size > 0, 'Full render did not write an MP4');
          row.export.sha256 = await sha256File(output);
          row.export.probeMode = fullProbeMode;
          const inspection = await probeFull(dir, output);
          Object.assign(row.export, measured(inspection, render.stderr));
          try {
            checkProbe(inspection, canvas, expectedFrames);
            row.export.joins = checkRenderJoins(render, timeline, row.authoredJoins);
          } catch (error) { Object.assign(row.export, { ok: false, error: error.message }); }
        }
      }
      const originals = await cli(dir, 'verify-originals', ['verify-originals', imported]);
      row.originals = { ...originals.json, ...status(originals) };
    }
    row.reference.durationDelta = row.export?.duration && row.reference.duration
      ? row.export.duration - row.reference.duration : undefined;
    if (!empty) {
      await contact(dir, row.reference.found ? reference : undefined,
        row.export?.duration && existsSync(output) ? output : undefined, row);
    }
  } catch (error) {
    row.error = error.message;
  } finally {
    try {
      if (row.originalBundle) {
        try {
          row.originalBundle.afterSha256 = await hashBundle(source);
          row.originalBundle.ok = row.originalBundle.beforeSha256 === row.originalBundle.afterSha256;
        } catch (error) {
          row.originalBundle.error = error.message;
        }
      }
      clearInterval(disk);
      sampleDisk();
      if (existsSync(output)) row.exportBytes = statSync(output).size;
      row.freeAfter = freeBytes();
      row.finished = new Date().toISOString();
      row.failed = failures(row, referencePath, empty);
      put(join(dir, 'result.json'), row);
      report();
    } finally {
      // Publish the probe, hash, result and aggregate report before deleting the movie.
      // A failed report must not strand a full export on disk either.
      const hadOutput = existsSync(output);
      const cleanupErrors = [];
      for (const cleanup of [
        () => rmSync(output, { force: true }),
        () => removeFullExportStaging(dir),
        ...['copy.bundle', 'home/code', 'tmp'].map((path) =>
          () => rmSync(join(dir, path), { recursive: true, force: true })),
      ]) {
        try { cleanup(); } catch (error) { cleanupErrors.push(error); }
      }
      if (cleanupErrors.length) throw new AggregateError(cleanupErrors, 'Could not clean proof exports and caches');
      if (hadOutput) put(join(dir, 'export-cleanup.json'), { removed: 'full.mp4', bytes: row.exportBytes, freeAfter: freeBytes() });
    }
  }
  return row;
}

function failures(row, reference, expectedEmpty) {
  if (row.error) return [row.error];
  const failed = [];
  if (!row.import?.ok) return ['import'];
  if (!row.originalBundle?.ok) failed.push('source bundle hash');
  if (!row.originals?.ok) failed.push('verify originals');
  if (expectedEmpty) {
    if (!row.empty?.ok) failed.push('empty import behavior');
  } else {
    if (!row.look?.ok || !row.look.sheet) failed.push('look');
    if (!row.range?.ok) failed.push('range export');
    if (!row.export?.ok) failed.push('full export');
    else if (!Number.isFinite(row.export.seconds) || !Number.isFinite(row.export.rssBytes)) failed.push('export timing');
  }
  if (reference && !row.reference?.found) failed.push('reference probe');
  if (!expectedEmpty && !row.contact) failed.push('contact sheet');
  return failed;
}

function report() {
  const rows = projects.map(([slug, name, reference]) => {
    const dir = join(proof, slug);
    const pending = { slug, name, reference: { file: reference } };
    if (!existsSync(dir)) return pending;
    const latest = readdirSync(dir).filter((part) => part.startsWith('run-') && existsSync(join(dir, part, 'result.json')))
      .map((part) => read(join(dir, part, 'result.json'))).sort((a, b) => b.started.localeCompare(a.started))[0];
    return latest ?? pending;
  });
  const cell = (value) => String(value ?? '—').replaceAll('|', '\\|').replaceAll('\n', ' ');
  const verify = (v) => !v ? '—' : (v.ok && v.valid ? 'OK' : 'flagged') + ', ' + v.problems.length + ' problems, ' +
    (v.findings ?? '?') + ' findings (' + (v.errors ?? '?') + ' errors), ' + (v.joins ?? '?') + ' joins (' +
    (v.joinCheckErrors ?? '?') + ' scan errors)' + (v.drawRetries ? ', ' + v.drawRetries + ' draw retries' : '') +
    (v.problems.length ? ': ' + v.problems.slice(0, 3).join('; ') : '');
  const number = (n) => Number.isFinite(n) ? n.toFixed(3) : '—';
  const lines = rows.map((r) => {
    const e = r.export;
    const i = r.import;
    const ref = r.reference;
    return '| ' + [r.name, i ? (i.ok ? 'OK; ' + i.warnings.length + ' warnings; ' + i.unsupported + ' unsupported' +
      (i.drawRetries ? '; ' + i.drawRetries + ' draw retries' : '') : i.reason ?? i.error) : r.error ?? 'Pending',
      r.empty?.ok && r.before?.valid ? 'OK; empty timeline warning' : r.before ? verify(r.before) +
        (r.authoredJoins ? '; ' + r.authoredJoins.length + ' authored advisory' : r.after ? ' → ' + verify(r.after) : '') : undefined,
      r.look?.ok ? 'OK' : r.look?.error,
      r.range?.ok ? r.range.frames + ' frames / ' + number(r.range.duration) + ' s' : r.range?.error,
      e ? (e.ok ? 'OK' : 'Failed: ' + (e.reason ?? e.error)) + '; ' + number(e.seconds) + ' s / ' +
        number(e.rssBytes / 1024 ** 2) + ' MiB / ' + (e.frames ?? '—') + ' frames'
        : r.empty?.ok ? r.empty.mediaCount + ' media; import only' : undefined,
      e?.video ? number(e.audioMinusVideoStart) + ' s / ' + number(e.audioMinusVideoDuration) + ' s' : undefined,
      ref?.file ? ref.file + (ref.found ? '; Δ ' + number(ref.durationDelta) + ' s' : '; not sampled') : 'No matched export',
      r.run ? [
        r.contact && '[Sheet](' + r.contact + ')',
        '[Result](' + r.run + '/result.json)',
        i && (!i.ok ? '[Import error](' + r.run + '/import.stderr)' : '[Import](' + r.run + '/import.json)'),
        r.before && '[Verify before](' + r.run + '/verify-before.json)',
        r.after && !r.empty && '[Verify after](' + r.run + '/' + (r.repair?.ok ? 'repair-joins' : 'verify-after') + '.json)',
      ].filter(Boolean).join(' · ') : undefined,
      r.run && r.failed?.length ? r.failed.join(', ') : undefined,
    ].map(cell).join(' | ') + ' |';
  });
  const notes = existsSync(join(proof, 'NOTES.md')) ? '\nSee [Bug list and notes](NOTES.md).\n' : '';
  const reportText = [
    '# Plastic library proof',
    '',
    'The library glob contains 11 bundles: nine saved timelines and two without saved timeline fields.',
    'Each run used a private copy. New passing exports retain their decoded probes and SHA-256, not the MP4.',
    'Time and peak RSS are one /usr/bin/time -l render invocation per project. They are not a benchmark or a sum of subprocess RSS.',
    'The A/V columns show audio minus video stream start and duration. Reference delta is Plastic minus the reference editor container duration.',
    'Each sheet uses ten fractions (5%, 15%, …, 95%) of each output. The reference editor is on the left, Plastic on the right.',
    'Gray cells have no available export. Earlier receipts used a standard edit, which can shift the matching scenes.',
    'New receipts record authored mid-speech joins as advisories. The proof does not repair or edit the imported timeline.',
    '',
    '| Project | Import | Verify | Look | Range | Full export | A/V start / duration | The reference editor reference | Artifacts | Failures |',
    '| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |',
    ...lines, notes,
  ].join('\n') + '\n';
  const staging = mkdtempSync(join(proof, 'report-'));
  try {
    const path = join(staging, 'REPORT.md');
    writeFileSync(path, reportText, { flag: 'wx' });
    assert.equal(readFileSync(path, 'utf8').split('\n').filter((line) => line.startsWith('| ')).length, projects.length + 2);
    renameSync(path, join(proof, 'REPORT.md'));
  } finally {
    rmSync(staging, { recursive: true, force: true });
  }
}

privateDirectory(proof);
if (selected[0] !== '--report-only') {
  assert(existsSync(plastic), 'Plastic binary not found: ' + plastic);
  const sources = bundles();
  const rows = selected.length ? selected.map((slug) => {
    assert(index.has(slug), 'Unknown project: ' + slug);
    return index.get(slug);
  }) : projects;
  const release = takeLibraryLock();
  try {
    for (const row of rows) {
      requireSpace();
      const result = await project(row, sources.get(row[1] + BUNDLE_EXT));
      if (result.failed.length) {
        process.exitCode = 1;
        console.error(row[0] + ': failed: ' + result.failed.join(', ') + ' (logs: ' + result.run + ')');
      } else {
        console.log(row[0] + ': complete (' + result.run + ')');
      }
    }
  } finally {
    release();
  }
} else {
  report();
}
