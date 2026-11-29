// Generate a reference with the unmodified the reference editor Node compositor.
// Args: temporary copy of CLI chunks, fixture bundle, output folder, ffmpeg wrapper, ffprobe.
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { basename, join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const [chunks, bundle, out, ffmpegPath, ffprobePath] = process.argv.slice(2).map(p => resolve(p));
const from = (file) => import(pathToFileURL(join(chunks, file)));
const { w: CanvasRenderer, a: fitSlot } = await from('chunk-BU5SVFMK.mjs');
const { la: frameZoom, na: frameLayout, oa: frameDim } = await from('chunk-UQT4XXHK.mjs');
const { a: configureTools } = await from('chunk-5MJIUZ2L.mjs');
configureTools({ ffmpegPath, ffprobePath });

const { project, media } = JSON.parse(await readFile(join(bundle, 'project.json')));
await mkdir(out, { recursive: true });
const width = 640, height = 360;
const renderer = new CanvasRenderer({ width, height, projectHeight: 1080 });
const tracks = new Map(project.tracks.map(track => [track.id, track]));
const mediaItems = project.media.map(item => {
  const filePath = join(bundle, 'media', basename(media.find(entry => entry.mediaId === item.id).nativePath));
  return { ...item, data: { ...item.data, filePath, src: pathToFileURL(filePath).href } };
});
const rectangles = [];
try {
  await renderer.prepareForExport(mediaItems, project.timelineItems);
  for (const currentTime of [0, 2, 4, 4.6]) {
    const state = { timelineItems: project.timelineItems, tracks: project.tracks, mediaItems, currentTime, masterVolume: 1 };
    const layout = frameLayout(state, tracks), zoom = frameZoom(state, tracks);
    const clips = Object.fromEntries(project.timelineItems.filter(i => i.type === 'video' && i.startTime <= currentTime && currentTime < i.endTime).map(item => {
      const slot = layout?.slotTransforms.get(item.trackId);
      const rect = slot ? fitSlot({ canvasWidth: width, canvasHeight: height, sourceWidth: 640, sourceHeight: 360, slotGeometry: slot }).clipRect : { left: 0, top: 0, right: width, bottom: height };
      const zoomAxis = (edge, length, focus) => (edge - length / 2) * zoom.scale - focus * length * (zoom.scale - 1) / 2 + length / 2;
      const edges = zoom ? [zoomAxis(rect.left, width, zoom.centerX), zoomAxis(rect.top, height, zoom.centerY), zoomAxis(rect.right, width, zoom.centerX), zoomAxis(rect.bottom, height, zoom.centerY)] : [rect.left, rect.top, rect.right, rect.bottom];
      return [item.id, edges];
    }));
    rectangles.push({ currentTime, dim: frameDim(state, tracks), zoom, clips });
    const filename = `frame-${currentTime.toFixed(3).replace('.', '_')}.png`;
    await writeFile(join(out, filename), await renderer.renderAndCapturePng(state));
  }
  await writeFile(join(out, 'rectangles.json'), JSON.stringify(rectangles, null, 2) + '\n');
} finally {
  renderer.destroy();
}
