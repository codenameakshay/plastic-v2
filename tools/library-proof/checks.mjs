import assert from 'node:assert/strict';
import { existsSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { cli, flicks, probe, read } from './commands.mjs';
import { sha256File } from './integrity.mjs';

// the reference editor ExportDialog: ceil((range end - range start) * frame rate).
// Recover the integer time base before multiplying to avoid rounding up a
// floating-point value just above a frame boundary.
export const exportFrames = (duration, fps) => Math.ceil(Math.round(duration * flicks) / (flicks / fps));

export function checkProbe(result, canvas, frames) {
  const video = result.json?.streams?.find((stream) => stream.codec_type === 'video');
  const duration = frames / canvas.fps;
  const formatDuration = Number(result.json?.format?.duration);
  const rate = video?.r_frame_rate?.split('/').map(Number) ?? [];
  assert(result.ok && video, 'No decoded video: ' + (result.reason ?? result.stderr));
  assert(!result.stderr.trim(), 'Export probe reported decode errors: ' + result.stderr.trim());
  assert.equal(Number(video.nb_read_frames), frames, 'Decoded frame count');
  assert.deepEqual([video.width, video.height, rate[0] / rate[1]], [canvas.width, canvas.height, canvas.fps],
    'Export canvas and frame rate');
  assert(Math.abs(Number(video.duration) - duration) <= 0.001, 'Video duration does not match its frame count');
  // The MP4 container can include the final AAC packet after the last frame.
  const tolerance = Math.max(1 / canvas.fps, 1024 / canvas.sample_rate) + 0.001;
  assert(Math.abs(formatDuration - duration) <= tolerance, 'Container duration does not match its frame count');
}

const hasCut = ({ type }) => type === 'audio' || type === 'video';

export function checkSavedTimeline(saved, imported, shown) {
  assert(Array.isArray(saved.timelineItems), 'No the reference editor timeline to compare');
  const { canvas } = shown;
  assert.deepEqual(imported.canvas, canvas);
  assert(Number.isInteger(canvas.fps) && canvas.fps > 0, 'Invalid export frame rate');
  const near = (a, b) => Number.isFinite(a) && Number.isFinite(b) && Math.abs(a - b) <= 1 / canvas.fps + 1e-9;
  const duration = saved.timelineItems.reduce((end, item) => Math.max(end, item.endTime), 0);
  const frames = exportFrames(duration, canvas.fps);
  assert(frames > 0, 'No saved timeline to export');
  assert(Math.abs(shown.duration - duration) <= 0.000_5 + 1e-9, 'Imported duration differs from the saved timeline');
  assert.equal(shown.frames, frames, 'Imported frame count differs from the reference editor export semantics');

  const cuts = new Map();
  for (const item of saved.timelineItems.filter(hasCut)) {
    const rate = item.playbackSpeed ?? 1;
    const sourceIn = item.trimStart;
    const sourceOut = item.trimEnd ?? sourceIn + (item.endTime - item.startTime) * rate;
    assert(!cuts.has(item.id), 'Duplicate saved cut: ' + item.id);
    cuts.set(item.id, { item, sourceIn, sourceOut });
  }
  const found = new Set();
  for (const track of imported.tracks) {
    for (const clip of track.items.filter(hasCut)) {
      const cut = cuts.get(clip.id);
      assert(cut && !found.has(clip.id), 'Added cut: ' + clip.id);
      found.add(clip.id);
      const { item, sourceIn, sourceOut } = cut;
      assert(track.id === item.trackId && clip.media === item.mediaItemId && !clip.audio_source && clip.type === item.type,
        'Changed cut identity: ' + clip.id);
      const reverse = clip.speed?.reverse ?? false;
      assert.equal(reverse, item.playbackDirection === 'reverse', 'Changed cut direction: ' + clip.id);
      const start = clip.start / flicks;
      const end = clip.end / flicks;
      const srcIn = clip.src_in / flicks;
      const srcOut = reverse && clip.speed.source_end != null ? clip.speed.source_end / flicks
        : srcIn + (end - start) * (clip.speed?.rate ?? 1);
      for (const [label, actual, expected] of [
        ['timeline in', start, item.startTime], ['timeline out', end, item.endTime],
        ['source in', srcIn, sourceIn], ['source out', srcOut, sourceOut],
      ]) {
        assert(near(actual, expected), 'Moved cut: ' + clip.id + ' ' + label);
      }
      cut.imported = { start, end, srcIn, srcOut };
    }
  }
  for (const id of cuts.keys()) assert(found.has(id), 'Missing saved cut: ' + id);
  return { canvas, duration, frames, cuts, near };
}

export function checkAuthoredJoins(result, timeline) {
  assert.deepEqual(result.json?.join_check_errors, {}, 'Join scan errors');
  assert(Array.isArray(result.json.joins), 'Missing join scan');
  const seen = new Set();
  return result.json.joins.map(({ item, media, side, timeline_time: timelineTime, source_time: sourceTime }) => {
    const cut = timeline.cuts.get(item);
    assert(cut && cut.item.mediaItemId === media && (side === 'in' || side === 'out'), 'New mid-speech join: ' + item);
    const key = item + ':' + side;
    assert(!seen.has(key), 'Duplicate mid-speech join: ' + key);
    seen.add(key);
    const atIn = side === 'in';
    const savedTimelineTime = atIn ? cut.item.startTime : cut.item.endTime;
    assert(timeline.near(timelineTime, savedTimelineTime) && timeline.near(sourceTime, atIn ? cut.sourceIn : cut.sourceOut)
      && Math.abs(timelineTime - (atIn ? cut.imported.start : cut.imported.end)) <= 1e-9
      && Math.abs(sourceTime - (atIn ? cut.imported.srcIn : cut.imported.srcOut)) <= 1e-9,
    'Moved mid-speech join: ' + key);
    return { item, media, side, timelineTime, sourceTime, savedTimelineTime,
      savedSourceIn: cut.sourceIn, savedSourceOut: cut.sourceOut };
  });
}

export function checkRenderJoins(result, timeline, expected) {
  const observed = checkAuthoredJoins(result, timeline);
  const keys = (joins) => joins.map(({ item, side }) => item + ':' + side).sort();
  assert.deepEqual(keys(observed), keys(expected), 'Render join scan differs from verify');
  return observed.length;
}

export async function checkRange(dir, project, timeline, authoredJoins, { options, seconds = 10 } = {}) {
  const { canvas, duration } = timeline;
  const from = duration >= seconds + 1 ? 1 : 0;
  const to = Math.min(duration, from + seconds);
  const frames = exportFrames(to - from, canvas.fps);
  assert(frames > 0, 'No saved timeline to export');
  const movie = join(dir, 'range.mp4');
  // Leave the end implicit when the timeline end has sub-millisecond precision.
  const bounds = ['--from', String(from), ...(to < duration ? ['--to', String(to)] : [])];
  try {
    const result = await cli(dir, 'range-render', ['render', project, '--out', movie, ...bounds], options?.());
    assert(result.ok, 'Range render: ' + (result.reason ?? result.stderr));
    assert(existsSync(movie) && statSync(movie).size > 0, 'Range render did not write an MP4');
    const inspected = await probe(dir, 'range-probe', movie, true, options?.());
    const receipt = { ok: false, from, to, frames, duration: Number(inspected.json?.format?.duration),
      sha256: await sha256File(movie) };
    try {
      checkProbe(inspected, canvas, frames);
      const end = from + frames / canvas.fps;
      receipt.joins = checkRenderJoins(result, timeline, authoredJoins.filter(({ timelineTime }) => timelineTime >= from && timelineTime < end));
      receipt.ok = true;
      return receipt;
    } catch (error) {
      receipt.error = error.message;
      receipt.decodedFrames = Number(inspected.json?.streams?.find((stream) => stream.codec_type === 'video')?.nb_read_frames);
      throw error;
    } finally {
      writeFileSync(join(dir, 'range-proof.json'), JSON.stringify(receipt, null, 2) + '\n', { flag: 'wx' });
    }
  } finally {
    rmSync(movie, { force: true });
  }
}

export function checkEmpty(bundle, imported, shown) {
  const saved = read(join(bundle, 'project.json')).project;
  const presets = { '4:3': [1440, 1080], '16:9': [1920, 1080] };
  assert.deepEqual(saved.timelineItems ?? [], [], 'bundle now has saved timeline items');
  assert.deepEqual(saved.tracks ?? [], [], 'bundle now has saved tracks');
  assert(Object.hasOwn(presets, saved.aspectRatio), 'No the reference editor preset checked for ' + saved.aspectRatio);
  const [width, height] = presets[saved.aspectRatio];
  const canvas = { width, height, fps: 30, sample_rate: 48_000 };
  assert.deepEqual(shown.canvas, canvas);
  assert.equal(imported.name, saved.name);
  const media = Object.fromEntries(saved.media.map(({ id, data }) => [id, { name: data.fileName, type: data.type }]));
  const items = Object.fromEntries(Object.entries(imported.media).map(([id, { name, type }]) => [id, { name, type }]));
  assert.deepEqual(items, media, 'Media IDs, names and types must match the bundle');
  assert.deepEqual(imported.tracks, []);
  assert.equal(shown.frames, 0);
  assert.equal(shown.duration, 0);
  return { ok: true, canvas, mediaCount: Object.keys(media).length };
}

export function checkEmptyVerification(result) {
  const verified = result.json;
  assert(result.ok && verified?.ok === true && verified.errors === 0, 'Verify must accept an empty timeline');
  assert.deepEqual(verified.problems, []);
  assert.deepEqual(verified.join_check_errors, {});
  assert.deepEqual(verified.joins, []);
  assert.deepEqual(verified.issues.map(({ severity, description }) => [severity, description]),
    [['warning', 'timeline is empty']]);
}
