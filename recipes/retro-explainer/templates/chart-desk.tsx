// size: 1080x1920
// Retro history explainer: the graph-paper desk. A big italic serif date sits on tilted graph paper, an old photo drops in
// with vertical motion blur and gets taped down, a chalkboard chart card slides in from the right, the camera punches in
// on the chart's origin and pans along as a red line draws the rise.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
// Assets (optional): photo = a period group photo (graded to grey sepia here). Without it, a dark plate stands in.
// The graph paper is drawn, so it never shows tile seams.
export default function Graphic({ time, width, height, assets }) {
const CONFIG = {
  heading: '1840s', // the era, Playfair Display italic 900
  headingSize: 195,
  photoDrop: [0.33, 0.57], // the photo falls from above and lands
  tapeAt: [1.43, 1.7],
  chartIn: [1.5, 2.1], // the chart card slides in from the right
  lineDraw: [2.73, 4.6], // the red line draws from the first point to the last
  red: '#d4161d',
  chalk: '#e9e6dd',
  yLabel: 'Women Deaths',
  xLabel: 'Years',
  xRange: [1846, 1860], xStep: 2,
  yRange: [0, 500], yStep: 50,
  // Data points [x, y] in axis units, left to right.
  points: [[1846, 6], [1848, 11], [1850, 21], [1852, 38], [1854, 71], [1856, 132], [1857, 180], [1858, 245], [1858.6, 298]],
  // Camera keys [time, centre x, centre y, zoom, rotate deg]. The card sits at x 990-1810, y 680-1320 in frame px.
  // Default: settle on the date, rise to the photo, swing to the chart, punch in on the origin at 2.5, then pan right.
  camera: [[0, 540, 1000, 1.35, -12], [0.5, 540, 1000, 1.0, 0], [1.0, 540, 700, 0.92, 0], [2.0, 560, 660, 0.95, 2], [2.37, 1148, 1020, 1.235, 2.9], [2.49, 1160, 1022, 1.24, 3], [2.5, 1003, 1152, 2.2, 0], [2.9, 1214, 1168, 2.1, 0], [3.4, 1342, 1196, 1.9, 0], [4.0, 1362, 1167, 1.85, 0], [4.8, 1526, 999, 1.55, -6], [5.43, 1613, 940, 1.25, -9]],
};

const C = CONFIG;
const A = { position: 'absolute' };
const io = (x) => x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
const oc = (x) => 1 - Math.pow(1 - x, 3);
const kf = (t, keys) => { if (t <= keys[0][0]) return keys[0][1]; for (let i = 1; i < keys.length; i++) { if (t <= keys[i][0]) { const u = (t - keys[i - 1][0]) / (keys[i][0] - keys[i - 1][0]); const e = keys[i][2] === 1 ? u : keys[i][2] === 2 ? oc(u) : io(u); return keys[i - 1][1] + (keys[i][1] - keys[i - 1][1]) * e; } } return keys[keys.length - 1][1]; };
const cam = (j) => kf(time, C.camera.map((c, i) => i > 0 && c[0] - C.camera[i - 1][0] < 0.02 ? [c[0], c[j], 1] : [c[0], c[j]]));
const k = Math.max(width / 1080, height / 1920);
const photo = assets && assets.photo;
const T = time;

const pin = kf(T, [[C.photoDrop[0], 0], [C.photoDrop[1], 1, 2]]);
const vbs = pin > 0 && pin < 1 ? (1 - pin) * 40 : 0;
const prot = kf(T, [[C.photoDrop[0], -12], [C.photoDrop[1], -8, 2], [2.0, -6, 1]]);
const cin = kf(T, [[C.chartIn[0], 0], [C.chartIn[1], 1, 2]]);
const tape = kf(T, [[C.tapeAt[0], 0], [C.tapeAt[1], 1, 2]]);
const blr = kf(T, [[0, 7], [0.4, 0]]);

// Chart space: a 728x538 board, axes from (90, 470) to (690, 40).
const [x0, x1] = C.xRange;
const [y0, y1] = C.yRange;
const px = (x) => 90 + ((x - x0) / (x1 - x0)) * 600;
const py = (y) => 470 - ((y - y0) / (y1 - y0)) * 430;
const xs = [];
for (let x = x0; x <= x1; x += C.xStep) xs.push(x);
const ys = [];
for (let y = y0; y <= y1; y += C.yStep) ys.push(y);
const first = C.points[0][0];
const last = C.points[C.points.length - 1][0];
const tip = first + (last - first) * kf(T, [[C.lineDraw[0], 0], [C.lineDraw[1], 1, 1]]);
let path = '';
for (let i = 0; i < C.points.length; i++) {
  const [x, y] = C.points[i];
  if (x > tip) {
    const [ax, ay] = C.points[i - 1];
    const u = (tip - ax) / (x - ax);
    path += ` L ${px(tip).toFixed(1)} ${py(ay + (y - ay) * u).toFixed(1)}`;
    break;
  }
  path += `${i ? ' L' : 'M'} ${px(x).toFixed(1)} ${py(y).toFixed(1)}`;
}
const card = { background: '#e7dcc2', borderRadius: 10, boxShadow: '0 10px 26px rgba(0,0,0,0.35), inset 0 0 22px rgba(120,85,30,0.55), inset 0 0 3px rgba(90,60,20,0.8)' };
const tapeS = { background: 'rgba(214,201,170,0.92)', boxShadow: '0 2px 5px rgba(0,0,0,0.15)' };
const label = { fill: C.chalk, fontFamily: 'Old Standard TT, Georgia, serif' };
const grid = 'linear-gradient(rgba(70,90,100,0.5) 2px, transparent 2px), linear-gradient(90deg, rgba(70,90,100,0.5) 2px, transparent 2px), linear-gradient(rgba(70,90,100,0.22) 1px, transparent 1px), linear-gradient(90deg, rgba(70,90,100,0.22) 1px, transparent 1px)';

return (
  <div style={{ ...A, left: 0, top: 0, width, height, overflow: 'hidden', background: '#d8d8d4' }}>
    <div style={{ ...A, left: (width - 1080 * k) / 2, top: (height - 1920 * k) / 2, width: 1080, height: 1920, transformOrigin: '0 0', transform: `scale(${k})`, overflow: 'hidden' }}>
      <div style={{ ...A, left: 0, top: 0, width: 1080, height: 1920, transformOrigin: '0 0', transform: `translate(540px,960px) rotate(${cam(4)}deg) scale(${cam(3)}) translate(${-cam(1)}px,${-cam(2)}px)`, filter: blr > 0.05 ? `blur(${blr}px)` : 'none' }}>
        <div style={{ ...A, left: -1400, top: -1400, width: 5120, height: 4800, transform: 'rotate(-15deg)', background: '#ecebe4', backgroundImage: grid, backgroundSize: '200px 200px, 200px 200px, 40px 40px, 40px 40px' }} />
        <div style={{ ...A, left: -1400, top: -1400, width: 5120, height: 4800, background: 'linear-gradient(115deg, rgba(255,236,200,0) 30%, rgba(255,236,200,0.35) 45%, rgba(255,236,200,0) 60%)' }} />
        <div style={{ ...A, left: 240, top: 910, width: 600, height: 180, display: 'flex', alignItems: 'center', justifyContent: 'center', transform: 'rotate(-6deg) skewX(-6deg)', fontFamily: 'Playfair Display, Georgia, serif', fontStyle: 'italic', fontWeight: 900, fontSize: C.headingSize, color: '#262626', opacity: 0.92, letterSpacing: -2, whiteSpace: 'nowrap' }}>{C.heading}</div>
        <svg width={1} height={1} style={{ ...A, left: 0, top: 0 }}><defs><filter id="vblur" x="-5%" y="-40%" width="110%" height="180%"><feGaussianBlur stdDeviation={`0 ${vbs}`} /></filter></defs></svg>
        <div style={{ ...A, left: 40, top: 140, width: 1000, height: 700, transform: `translate(0px,${(1 - pin) * -1500}px) rotate(${prot}deg)`, filter: vbs > 0.2 ? 'url(#vblur)' : 'none', ...card }}>
          {photo
            ? <img src={photo.url} style={{ ...A, left: 34, top: 34, width: 932, height: 632, objectFit: 'cover', objectPosition: '50% 35%', filter: 'grayscale(1) contrast(1.35) brightness(0.66) sepia(0.2)', borderRadius: 4 }} />
            : <div style={{ ...A, left: 34, top: 34, width: 932, height: 632, background: 'radial-gradient(ellipse at 50% 40%, #6d6253, #2a241c)', borderRadius: 4 }} />}
          <div style={{ ...A, inset: 34, boxShadow: 'inset 0 0 40px rgba(0,0,0,0.5)', borderRadius: 4 }} />
        </div>
        <div style={{ ...A, left: 930, top: 80, width: 200, height: 64, transform: 'rotate(40deg)', ...tapeS, opacity: tape }} />
        <div style={{ ...A, left: -60, top: 900, width: 220, height: 68, transform: 'rotate(40deg)', ...tapeS, opacity: tape }} />
        <div style={{ ...A, left: 990, top: 680, width: 820, height: 640, transform: `translate(${(1 - cin) * 600}px,0px) rotate(-3deg)`, ...card }}>
          <div style={{ ...A, left: 46, top: 46, width: 728, height: 538, background: 'radial-gradient(ellipse at 40% 40%, #1d2022, #0e1011)', borderRadius: 3, overflow: 'hidden' }}>
            <svg width={728} height={538} style={{ ...A, left: 0, top: 0 }}>
              <line x1={90} y1={470} x2={710} y2={470} stroke={C.chalk} strokeWidth={2} />
              <line x1={90} y1={470} x2={90} y2={22} stroke={C.chalk} strokeWidth={2} />
              <polygon points="710,464 722,470 710,476" fill={C.chalk} />
              <polygon points="84,24 90,12 96,24" fill={C.chalk} />
              {xs.map((x) => <line key={`xt${x}`} x1={px(x)} y1={466} x2={px(x)} y2={476} stroke={C.chalk} strokeWidth={1.5} />)}
              {xs.map((x) => <text key={`xl${x}`} x={px(x)} y={498} fontSize={15} textAnchor="middle" {...label}>{x}</text>)}
              {ys.map((y) => <line key={`yt${y}`} x1={85} y1={py(y)} x2={95} y2={py(y)} stroke={C.chalk} strokeWidth={1.5} />)}
              {ys.map((y) => <text key={`yl${y}`} x={76} y={py(y) + 5} fontSize={14} textAnchor="end" {...label}>{y}</text>)}
              <text x={30} y={250} fontSize={17} fontWeight={700} textAnchor="middle" transform="rotate(-90 30 250)" {...label}>{C.yLabel}</text>
              <text x={390} y={524} fontSize={17} fontWeight={700} textAnchor="middle" {...label}>{C.xLabel}</text>
              {T > C.lineDraw[0] ? <path d={path} stroke={C.red} strokeWidth={5} fill="none" strokeLinecap="round" strokeLinejoin="round" /> : null}
            </svg>
          </div>
        </div>
        <div style={{ ...A, left: 1560, top: 640, width: 240, height: 70, transform: 'rotate(-5deg)', ...tapeS, opacity: cin }} />
      </div>
      <div style={{ ...A, inset: 0, background: 'linear-gradient(160deg, rgba(255,255,255,0.3) 0%, rgba(255,255,255,0) 45%, rgba(0,0,0,0.12) 100%)' }} />
    </div>
  </div>
);
}
