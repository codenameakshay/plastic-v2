// size: 1080x1920
// Creator tutorial captions: short white lines with lime keywords and red negatives, in the TV window.
// Edit CONFIG. Times are seconds from the start of THIS clip; place the clip at 0 over the whole reel so they are reel times.
// A line is { start, end, x, y, size, color, words, fade?, mode? }.
//   x, y: fractions of the TV window (0..1). 0.5 is centred. Default y 0.735 sits low in the window.
//   words: [time, text, colour?]. A word is hidden until its time (the colour is optional, the line colour is the default).
//   mode 'k': words build up one by one and the newest word from the 3rd on is highlighted (the "here's how i made this video" step).
//   fade: seconds of cross-fade in and out for a centred opener (0 = hard cut, the default).
// Hard cuts on and off. A line changes about every 0.3-1.2 s. Lock every start to the voice onset (transcript word time).
export default function Graphic({ time, width, height }) {
const CONFIG = {
  font: 'Helvetica Neue, Inter, sans-serif',
  weight: 700,
  shadow: '0 2px 7px rgba(0,0,0,0.65), 0 0 2px rgba(0,0,0,0.5)', // dark, tight: the only thing that keeps white readable on a bright shot
  white: '#ffffff',
  lime: '#dcf55e', // keyword highlight; the pastel yellow-green for the newest word is #e2f06a
  newest: '#e2f06a',
  red: '#ff4a3c', // negative word ("sloppy"); the first try, #d42a1c, was judged too dark
  tint: '#eee63c', // lines over the dark app screen use this yellow instead of white
  // Default rows (fractions of the window height) the reference used. Pick one per line.
  rows: { mid: 0.5, center: 0.45, low: 0.735, under: 0.835, app: 0.72 },
  lines: [
    { start: 0.2, end: 1.1, x: 0.5, y: 0.735, size: 50, color: '#ffffff', words: [[0.2, 'so'], [0.35, 'here’s', '#dcf55e'], [0.6, 'the'], [0.7, 'trick']] },
    { start: 1.1, end: 2.2, x: 0.5, y: 0.735, size: 50, color: '#ffffff', words: [[1.1, 'a'], [1.15, 'GOOD', '#dcf55e'], [1.4, 'prompt'], [1.8, 'beats'], [1.95, 'a'], [2.0, 'sloppy', '#ff4a3c']] },
    { start: 2.2, end: 3.4, x: 0.5, y: 0.45, size: 46, color: '#ffffff', fade: 0.17, mode: 'k',
      words: [[2.2, 'here’s'], [2.2, 'how'], [2.2, 'i'], [2.6, 'made'], [2.8, 'this'], [3.0, 'video']] },
    { start: 3.4, end: 4.8, x: 0.5, y: 0.835, size: 44, color: '#ffffff', words: [[3.4, 'upload'], [3.4, 'your'], [3.5, 'assets', '#dcf55e'], [4.1, 'and'], [4.2, 'describe', '#dcf55e']] },
  ],
};

const C = CONFIG;
const RW = width * (1032 / 1080); // the TV window: 95.6% of the width, centred
const RH = RW * (586 / 1032);
const RX = (width - RW) / 2;
const RY = (height - RH) / 2;
const k = RW / 1032; // sizes are px of a 1080-wide frame
const clamp = (v) => Math.max(0, Math.min(1, v));

const out = C.lines.map((line, i) => {
  if (time < line.start || time >= line.end) return null;
  const op = line.fade ? clamp((time - line.start) / line.fade) * clamp((line.end - time) / line.fade) : 1;
  const shown = line.mode === 'k' ? line.words.filter((w) => time >= w[0]) : line.words;
  const newest = shown.length - 1;
  return (
    <div key={i} style={{
      position: 'absolute', left: RX + line.x * RW, top: RY + line.y * RH, transform: 'translate(-50%, -50%)',
      whiteSpace: 'nowrap', fontFamily: C.font, fontWeight: C.weight, fontSize: line.size * k, letterSpacing: -0.4 * k, lineHeight: 1,
      textShadow: C.shadow, opacity: op,
    }}>
      {shown.map((w, j) => {
        const visible = line.mode === 'k' || time >= w[0];
        const colour = line.mode === 'k' ? (j === newest && j >= 2 ? C.newest : C.white) : (w[2] || line.color);
        return <span key={j} style={{ color: colour, opacity: visible ? 1 : 0 }}>{(j ? ' ' : '') + w[1]}</span>;
      })}
    </div>
  );
});
return <div style={{ position: 'relative', width, height, overflow: 'hidden' }}>{out}</div>;
}
