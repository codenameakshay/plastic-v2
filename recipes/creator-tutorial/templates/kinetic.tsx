// size: 1080x1920
// Creator tutorial kinetic type: full-window condensed display titles with strobe, blur-in, one-frame echoes and word pops,
// plus an optional big centred wordmark. Edit CONFIG. Times are seconds from the start of THIS clip; place the clip at 0
// over the whole reel so they are reel times.
//
// LAYERS. One file draws one layer; set CONFIG.layer and add the clip once per layer you use:
//   'front'  over the host (default): "AND THAT'S IT.", "IN 4K", the promo titles, the wordmark.
//   'behind' the opening words that sit BEHIND the host. Put this clip on a track UNDER the host cutout
//            (`plastic cutout` / `plastic mattes --range a,b`, see STYLE.md). Only the words you decide go here.
//   'under'  a script drawn under a card collage (the cards sit above it on the inserts track).
// A title is { start, end, x, y, width, size, font, mode, parts, layer?, echo?, weight? }.
//   x, y: centre, fractions of the TV window. width: fraction of the window width the text is stretched to
//   (textLength), -1 = natural width. width and size together set the proportion: stretching a condensed font
//   15-35% too tall was a judge complaint, so check each title's mid frame (`look --against`).
//   font: 'anton' | 'stint' (ultra-condensed, for the 600+ px promo words) | 'serif' (italic) | 'sans'.
//   parts: [time, text, colour]. A part is hidden until its time (the word pop). The first draw pops from 105% over 0.1 s.
//   echo: [seconds, ...] draws a one-frame ghost (112%, 50% opacity) at each time, even outside start..end.
//   mode:
//     ''        flat colours, 105% pop in
//     'k'       words build up, the newest word is lime ("WAS MADE IN 3 STEPS")
//     'strobe'  the whole title alternates cream and pastel pink every frame (12 Hz at 24 fps)
//     'blur'    blurs in and out over 3 frames; 'blurin' blurs in only; 'hblur' is a horizontal smear in and out
//     'stutter' on, off, on, off every frame (a 4-frame flash-in)
//     'blink'   as '' but one frame dark at `blinkAt`
//     'sweep'   the highlight colour steps across the words as their times arrive
//     any mode with count: { to: 99, secs: 0.58 } replaces the text with a number that counts 0 -> to with a cubic ease-in, then holds
//               ("lv. 0 -> 99": a separate "lv." title on the left, the count on the right, backgrounds flash every 3 frames)
//     'italic'  the serif style for the "character sheet," lines
//     'flat'    no pop and no blur, for a one-frame strobe cut to the host
export default function Graphic({ time, frame: frameProp, fps: fpsProp, width, height }) {
const CONFIG = {
  layer: 'front',
  fps: 24,
  fonts: {
    anton: 'Anton, Inter, sans-serif',
    stint: 'Stint Ultra Condensed, Inter, sans-serif',
    serif: 'Playfair Display, Georgia, serif', // use a condensed italic serif if you have one
    sans: 'Helvetica Neue, Inter, sans-serif',
  },
  colors: { white: '#ffffff', lime: '#dcf55e', cream: '#f5f1c6', pink: '#e8a0e8', pastelPink: '#eda6ef', yellow: '#f7f13a', blue: '#a9c7f3', cyan: '#7ed4ec', red: '#d42a1c', yg: '#e2f06a' },
  strobe: ['#f5f1c6', '#e8a0e8'], // warm cream and soft pastel pink, NOT neon magenta
  titles: [
    { start: 0.2, end: 1.3, x: 0.3, y: 0.48, width: 0.44, size: 176, font: 'anton', mode: '', parts: [[0.2, 'ALL OF THIS?', '#dcf55e']], echo: [35 / 24] }, // 35 / 24: echo times must land on a frame
    { start: 0.2, end: 1.3, x: 0.76, y: 0.5, width: 0.17, size: 330, font: 'anton', mode: '', layer: 'behind', parts: [[0.2, 'now', '#dcf55e']] },
    { start: 1.5, end: 2.4, x: 0.49, y: 0.5, width: 0.97, size: 308, font: 'anton', mode: 'strobe', parts: [[1.5, 'THE NEW 4K', '#f5f1c6']] },
    { start: 2.4, end: 3.4, x: 0.26, y: 0.5, width: 0.32, size: 127, font: 'anton', mode: 'hblur', parts: [[2.4, 'MODEL 1.0', '#dcf55e']] },
    { start: 3.4, end: 4.2, x: 0.5, y: 0.71, width: 0.4, size: 130, font: 'serif', mode: 'italic', parts: [[3.4, 'character', '#dcf55e'], [3.4, 'sheet,', '#f5f1c6']] },
    { start: 4.2, end: 4.9, x: 0.5, y: 0.49, width: 0.95, size: 454, font: 'anton', mode: 'blink', blinkAt: 4.5, parts: [[4.2, 'AND', '#f7f13a'], [4.3, 'THAT’S', '#f7f13a'], [4.55, 'IT.', '#f7f13a']] },
  ],
  // The big promo wordmark: blurs in over ~3 frames, holds, fades out. Put the user's brand in `brand`.
  brand: 'Your Brand',
  brandColor: '#d6f03c',
  wordmarks: [{ start: 3.4, end: 4.2, x: 0.5, y: 0.28, size: 130, fadeOut: 0.17 }],
};

const C = CONFIG;
const RW = width * (1032 / 1080); // the TV window: 95.6% of the width, centred
const RH = RW * (586 / 1032);
const RX = (width - RW) / 2;
const RY = (height - RH) / 2;
const k = RW / 1032; // sizes are px of a 1080-wide frame
const clamp = (v) => Math.max(0, Math.min(1, v));
const fps = fpsProp || C.fps;
const frame = typeof frameProp === 'number' ? frameProp : Math.round(time * fps);
const F = 1 / fps;

const kids = [];
const filters = [];
C.titles.forEach((T, i) => {
  if ((T.layer || 'front') !== C.layer) return;
  const ghost = (T.echo || []).some((e) => frame === Math.round(e * fps));
  const live = time >= T.start && time < T.end;
  if (!live && !ghost) return;
  if (live && T.mode === 'blink' && frame === Math.round(T.blinkAt * fps)) return;
  if (live && T.mode === 'stutter' && (frame - Math.round(T.start * fps)) % 2 === 1) return;
  const cx = RX + T.x * RW, cy = RY + T.y * RH;
  const still = ['blur', 'blurin', 'hblur', 'flat'].includes(T.mode);
  let pop = still ? 1 : 1 + 0.05 * (1 - clamp((time - T.start) / 0.1));
  if (!live) pop = 1.12;
  let last = 0;
  T.parts.forEach((p, j) => { if (time >= p[0]) last = j; });
  const len = T.width > 0 ? { textLength: T.width * RW, lengthAdjust: 'spacingAndGlyphs' } : {};
  const inB = 1 - clamp((time - T.start) / (3 * F)), outB = 1 - clamp((T.end - time) / (3 * F));
  const bl = !live ? 0 : T.mode === 'blur' ? Math.max(inB, outB) : T.mode === 'blurin' ? inB : 0;
  const hb = live && T.mode === 'hblur' ? Math.max(1 - clamp((time - T.start) / (4 * F)), 1 - clamp((T.end - time) / (4 * F))) : 0;
  const strobe = T.mode === 'strobe' ? C.strobe[frame % 2] : null;
  const num = T.count ? String(Math.round(T.count.to * Math.pow(T.count.secs > 0 ? clamp((time - T.start) / T.count.secs) : 1, 3))) : null;
  let css = 'drop-shadow(0 4px 12px rgba(0,0,0,0.45))', svgFilter;
  if (bl > 0.01) css = `blur(${bl * 22 * k}px)`;
  if (hb > 0.01) {
    filters.push(<filter key={'f' + i} id={'hb' + i} x="-50%" y="-10%" width="200%" height="120%"><feGaussianBlur stdDeviation={`${hb * 60 * k} 0`} /></filter>);
    svgFilter = `url(#hb${i})`;
    css = undefined;
  }
  const fill = (p, j) => strobe || (T.mode === 'k' ? (j === last ? C.colors.lime : C.colors.white) : T.mode === 'sweep' ? (time >= p[0] ? p[2] : C.colors.white) : p[2]);
  kids.push(
    <g key={'k' + i} transform={`translate(${cx} ${cy}) scale(${pop}) translate(${-cx} ${-cy})`} filter={svgFilter}
      style={{ filter: css, opacity: !live ? 0.5 : (1 - bl * 0.7) * (1 - hb * 0.5) }}>
      <text x={cx} y={cy} textAnchor="middle" dominantBaseline="central" {...len}
        style={{ fontFamily: C.fonts[T.font] || C.fonts.anton, fontStyle: T.mode === 'italic' ? 'italic' : 'normal', fontWeight: T.weight || 400, fontSize: T.size * k, letterSpacing: T.weight ? -2 * k : 0 }}>
        {num !== null ? <tspan fill={C.colors.lime}>{num}</tspan> : T.parts.map((p, j) => (
          <tspan key={j} fill={fill(p, j)} fillOpacity={T.mode === 'sweep' || time >= p[0] ? 1 : 0}>{(j ? ' ' : '') + p[1]}</tspan>
        ))}
      </text>
    </g>
  );
});

const marks = C.layer !== 'front' ? [] : C.wordmarks.map((m, i) => {
  if (time < m.start || time >= m.end) return null;
  const size = m.size * k;
  const bin = 1 - clamp((time - m.start) / (3 * F));
  const op = m.fadeOut > 0 ? clamp((m.end - time) / m.fadeOut) : 1;
  return (
    <div key={'w' + i} style={{
      position: 'absolute', left: RX + m.x * RW, top: RY + m.y * RH, transform: 'translate(-50%, -50%)', display: 'flex', alignItems: 'center',
      gap: size * 0.16, whiteSpace: 'nowrap', opacity: op * (1 - bin * 0.6),
      filter: bin > 0.01 ? `blur(${bin * 20 * k}px)` : 'drop-shadow(0 2px 6px rgba(0,0,0,0.45))',
    }}>
      <svg width={size * 0.9} height={size * 0.9} viewBox="0 0 40 40"><path d="M20 2 C21 13 27 19 38 20 C27 21 21 27 20 38 C19 27 13 21 2 20 C13 19 19 13 20 2 Z" fill={C.brandColor} /></svg>
      <span style={{ fontFamily: C.fonts.sans, fontWeight: 700, fontSize: size, color: C.brandColor, letterSpacing: -2 * k, lineHeight: 1 }}>{C.brand}</span>
    </div>
  );
});

return (
  <div style={{ position: 'relative', width, height, overflow: 'hidden' }}>
    {kids.length ? <svg width={width} height={height} style={{ position: 'absolute', left: 0, top: 0 }}><defs>{filters}</defs>{kids}</svg> : null}
    {marks}
  </div>
);
}
