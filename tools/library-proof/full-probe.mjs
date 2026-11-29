import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { command, probe } from './commands.mjs';

const mode = process.env.PLASTIC_LIBRARY_FULL_PROBE ?? 'ffprobe';
assert(['ffprobe', 'videotoolbox'].includes(mode), 'Invalid PLASTIC_LIBRARY_FULL_PROBE');
export const fullProbeMode = mode;

export function hardwareReadFrames(progress) {
  const final = progress.trim().split(/^progress=continue\r?\n/m).at(-1);
  const fields = Object.fromEntries(final.split(/\r?\n/).map((line) => line.split('=')));
  const frames = Number(fields.frame);
  assert.equal(fields.progress, 'end', 'Decoder did not finish');
  assert.equal(fields.dup_frames, '0', 'Decoder output duplicated frames');
  assert.equal(fields.drop_frames, '0', 'Decoder output dropped frames');
  assert(Number.isSafeInteger(frames) && frames > 0, 'Missing decoded frames');
  return frames;
}

export async function probeFull(dir, file) {
  if (mode === 'ffprobe') return probe(dir, 'export-probe', file, true);
  const metadata = await probe(dir, 'export-metadata', file);
  if (!metadata.ok) return metadata;
  const result = await command(dir, 'export-decoder', 'ffmpeg', [
    '-nostdin', '-v', 'error', '-xerror', '-nostats',
    '-hwaccel', 'videotoolbox', '-hwaccel_output_format', 'videotoolbox_vld',
    '-i', file, '-map', '0:v:0', '-an', '-sn', '-dn', '-fps_mode', 'passthrough',
    '-progress', 'pipe:1', '-f', 'null', '-',
  ]);
  if (!result.ok || result.stderr.trim()) return { ...result, ok: false };
  try {
    const frames = hardwareReadFrames(readFileSync(join(dir, 'export-decoder.json'), 'utf8'));
    const video = metadata.json?.streams?.find((stream) => stream.codec_type === 'video');
    assert(video, 'No video stream in probe metadata');
    video.nb_read_frames = String(frames);
    writeFileSync(join(dir, 'export-probe.json'), JSON.stringify(metadata.json, null, 2) + '\n', { flag: 'wx' });
    return metadata;
  } catch (error) {
    return { ...result, ok: false, stderr: error.message };
  }
}
