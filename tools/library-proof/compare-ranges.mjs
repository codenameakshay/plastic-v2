import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { sha256File } from './integrity.mjs';

const [left, right] = process.argv.slice(2);
assert(left && right && process.argv.length === 4, 'Usage: node compare-ranges.mjs LEFT.mp4 RIGHT.mp4');

function run(program, args) {
  return execFileSync('/usr/sbin/taskpolicy', ['-b', 'nice', '-n', '10', program, ...args], { encoding: 'utf8' });
}

async function inspect(file) {
  const probe = JSON.parse(run('ffprobe', ['-v', 'error', '-show_streams', '-show_format', '-of', 'json', file]));
  const ffmpeg = (args) => run('ffmpeg', ['-nostdin', '-v', 'error', '-xerror', '-i', file, ...args]);
  const decoded = ffmpeg(['-map', '0:v:0', '-c:v', 'rawvideo', '-threads:v', '1', '-fps_mode', 'passthrough',
    '-f', 'framehash', '-hash', 'sha256', '-']);
  const frames = decoded.split('\n').filter((line) => /^\d/.test(line)).map((line) => {
    const [, , pts, duration, size, sha256] = line.split(',').map((field) => field.trim());
    return { pts: Number(pts), duration: Number(duration), size: Number(size), sha256 };
  });
  const timeBase = decoded.match(/^#tb 0: (\S+)$/m)?.[1];
  assert(timeBase && frames.length && frames.every(({ sha256 }) => /^[a-f\d]{64}$/.test(sha256)),
    'Missing decoded frame hashes or time base: ' + file);
  const video = probe.streams.find(({ codec_type }) => codec_type === 'video');
  const h264 = video.codec_name === 'h264';
  return {
    file, mp4Sha256: await sha256File(file), duration: probe.format.duration,
    videoFormat: [video.width, video.height, video.pix_fmt],
    streams: probe.streams.map(({ codec_type, codec_name, width, height, pix_fmt, r_frame_rate, bit_rate }) =>
      ({ codec_type, codec_name, width, height, pix_fmt, r_frame_rate, bit_rate })),
    encodedStreams: ffmpeg(['-map', '0:v:0', '-map', '0:a?', '-c', 'copy', '-f', 'streamhash', '-hash', 'sha256', '-']).trim(),
    h264WithoutSei: h264 ? ffmpeg(['-map', '0:v:0', '-c:v', 'copy', '-bsf:v', 'filter_units=remove_types=6',
      '-f', 'hash', '-hash', 'sha256', '-']).trim() : null,
    decodedAudio: probe.streams.some(({ codec_type }) => codec_type === 'audio')
      ? ffmpeg(['-map', '0:a:0', '-c:a', 'pcm_f32le', '-f', 'hash', '-hash', 'sha256', '-']).trim() : null,
    timeBase, frames,
  };
}

const [a, b] = [await inspect(left), await inspect(right)];
const differences = [];
for (let index = 0; index < Math.max(a.frames.length, b.frames.length); index++) {
  const left = a.frames[index];
  const right = b.frames[index];
  if (JSON.stringify(left) !== JSON.stringify(right)) differences.push({ index, left, right });
}
const summary = ({ frames, ...rest }) => ({ ...rest, frameCount: frames.length });
const sameVideoFormat = a.videoFormat.every((field, index) => field === b.videoFormat[index]);
console.log(JSON.stringify({ left: summary(a), right: summary(b), sameMp4: a.mp4Sha256 === b.mp4Sha256,
  sameH264WithoutSei: a.h264WithoutSei === null || b.h264WithoutSei === null ? null : a.h264WithoutSei === b.h264WithoutSei,
  sameDecodedAudio: a.decodedAudio === b.decodedAudio,
  sameDecodedFrames: sameVideoFormat && a.timeBase === b.timeBase && differences.length === 0, differences }, null, 2));
