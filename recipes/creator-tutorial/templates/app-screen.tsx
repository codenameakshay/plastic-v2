// size: 1080x1920
// Creator tutorial app screen: the tool the tutorial shows, rebuilt as motion graphics. A dark prompt box with typing text, a model pill,
// option chips, a lime action button, a cursor, an optional model dropdown, a title badge, and a camera push into the button.
// Edit CONFIG. Times are seconds from the start of THIS clip (place the clip at the screen's start). Design units are px of a 1080x1920 frame.
// Put the user's product name in `headline`, `model`, `button` and `badges`. Do NOT copy the reference's brand names.
// Thumbnails and the sky photo are optional assets: bind `a`, `b`, `c` (thumbnails) and `sky`. Without them the template draws
// neutral swatches, so it always renders.
// ZOOM CAP: the push into the button ends at 1.7x the resting framing (CONFIG.zoomCap). A 5-6x push that fills the frame with the
// button was marked down; the dark card and the paper border must stay visible. Start the push early and ease it continuously.
export default function Graphic({ time, width, height, assets }) {
const CONFIG = {
  headline: 'BRING YOUR IDEAS TO LIFE',
  placeholder: 'Describe what you want to create...',
  prompt: 'A close portrait, smiling, soft even studio light. Next, a seated front view from the waist up looking straight into the lens. No text, no labels.',
  type: [0.6, 2.0], // the prompt types in between these times
  model: 'Model 1.0',
  chips: ['16:9', '2K', 'Auto', '1/4'],
  button: 'GENERATE',
  cost: '3.5',
  thumbs: ['a', 'b', 'c'], // asset keys; swatches if missing
  bg: 'grid', // 'grid' graph paper, 'sky' sky and checker floor, 'none' (a host shows behind the translucent card)
  alpha: 1, // card opacity: 1 over paper, about 0.85 over a host
  bezel: true, // the light grey card bezel around the panel (keep it through the zoom)
  compact: false, // true = the shorter, wider bar of the sky screen
  baseZoom: 0.625, // resting panel scale: the 1400 px panel is 65% of the frame width
  zoomCap: 1.7, // hard cap on the push, in multiples of the resting framing
  // Camera keys: [time, zoom (x baseZoom), panel centre x, panel centre y, panel opacity]. Cubic ease between keys.
  cam: [[0, 0.8, 540, 960, 0], [0.4, 0.88, 545, 945, 1], [0.8, 0.9, 560, 935, 1], [1.4, 0.96, 700, 925, 1], [2.6, 0.99, 545, 958, 1], [4.0, 1, 540, 960, 1]],
  // Push into the button: starts at `from` from the last cam key, ends at `to` with the button centred at `zoom` (capped).
  push: { from: 4.0, to: 4.9, zoom: 1.7 },
  cursor: [[0.2, 560, 280], [0.8, 520, 250], [1.6, 340, 360], [3.4, 1240, 560], [3.8, 1290, 400], [4.9, 1290, 400]], // panel px
  beams: [[0.4, 1.9]], // [from, to] windows where the cursor is a text beam
  clicks: [[3.95, 4.05]], // cursor squashes to 85% in these windows
  dropdown: { from: 2.2, to: 3.1, items: [['Model 1.0', 'Fast, 1080p', ''], ['Model 2.0', 'Best quality, 4K', 'TOP'], ['Model 2.0 Flash', 'Draft quality', 'NEW']], selected: 1 },
  // Big title cards (the "PRODUCT 5.5" card): two stacked words with a soft glow. x, y are fractions of the TV window.
  badges: [{ from: 3.1, to: 4.0, line1: 'YOUR APP', line2: '1.0', x: 0.5, y: 0.5, scale: 1 }],
  colors: { lime: '#d8f22e', limeHi: '#e9ff4a', limeLo: '#b5d11e', ink: '#141414', panel: '17,18,20', box: '30,31,34', chip: '#222326', badgeBlue: '#a9c4ff' },
};

const C = CONFIG;
const S = width / 1080;
const t = time;
const RX = 24, RY = 667, RW = 1032, RH = 586; // TV window in design px
const fx = (x) => RX + x * RW, fy = (y) => RY + y * RH;
const SANS = 'Helvetica Neue, Inter, sans-serif', WIDE = 'Archivo Black, Inter, sans-serif';
const clamp = (v) => Math.max(0, Math.min(1, v));
const ease = (v) => { const x = clamp(v); return x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2; };
const track = (keys) => {
  if (t <= keys[0][0]) return keys[0].slice(1);
  for (let i = 0; i < keys.length - 1; i++) {
    const a = keys[i], b = keys[i + 1];
    if (t <= b[0]) { const u = ease((t - a[0]) / (b[0] - a[0])); return a.slice(1).map((v, j) => v + (b[j + 1] - v) * u); }
  }
  return keys[keys.length - 1].slice(1);
};
const src = (a) => (assets && assets[a] ? assets[a].url : '');

// Panel geometry (px of the 1400-wide panel).
const PW = 1400;
const L = C.compact
  ? { ph: 560, titleTop: 30, title: 56, boxTop: 116, boxH: 336, textTop: 124, textH: 96, barTop: 256, genTop: 176, genH: 170, sideTop: 160 }
  : { ph: 820, titleTop: 72, title: 64, boxTop: 210, boxH: 420, textTop: 140, textH: 190, barTop: 338, genTop: 300, genH: 190, sideTop: 360 };
const PH = L.ph;
const BTN = { x: 1186 + 100, y: L.genTop + L.genH / 2 }; // button centre in panel px

// Camera: normal keys, then the capped push that centres the button.
const last = C.cam[C.cam.length - 1];
let keys = C.cam;
if (C.push && last) {
  const zoomEnd = Math.min(C.push.zoom, C.zoomCap);
  const kEnd = C.baseZoom * zoomEnd;
  keys = [...C.cam.filter((c) => c[0] < C.push.from), [C.push.from, last[1], last[2], last[3], 1],
    [C.push.to, zoomEnd, 540 - (BTN.x - PW / 2) * kEnd, 960 - (BTN.y - PH / 2) * kEnd, 1]];
}
const [zoom, cx, cy, vis] = track(keys);
const k = C.baseZoom * zoom;
const fadeIn = clamp(t / 0.3);

// Typed prompt.
const typedProgress = C.type[1] > C.type[0] ? clamp((t - C.type[0]) / (C.type[1] - C.type[0])) : (t >= C.type[0] ? 1 : 0);
const typed = C.prompt.slice(0, Math.round(C.prompt.length * typedProgress));
const showPrompt = t >= C.type[0];
const chip = (label, key, extra) => (
  <div key={key} style={{ display: 'flex', alignItems: 'center', gap: 10, height: 54, padding: '0 18px', borderRadius: 14, background: C.colors.chip, color: '#e8e8e8', fontFamily: SANS, fontWeight: 600, fontSize: 22, ...extra }}>{label}</div>
);
const bars = <svg width={26} height={22} viewBox="0 0 26 22"><rect x={0} y={6} width={5} height={16} fill={C.colors.lime} /><rect x={7} y={0} width={5} height={22} fill={C.colors.lime} /><rect x={14} y={8} width={5} height={14} fill={C.colors.lime} /><rect x={21} y={3} width={5} height={19} fill={C.colors.lime} /></svg>;

// Background.
let bg = null;
if (C.bg === 'grid') {
  const lines = [];
  for (let i = 0; i < 40; i++) lines.push(<line key={'v' + i} x1={i * 34} y1={0} x2={i * 34 + 6} y2={1920} stroke="#8fa3c4" strokeOpacity={0.55} strokeWidth={1.6} />);
  for (let i = 0; i < 60; i++) lines.push(<line key={'h' + i} x1={0} y1={i * 34} x2={1080} y2={i * 34 - 4} stroke="#8fa3c4" strokeOpacity={0.55} strokeWidth={1.6} />);
  bg = (
    <div style={{ position: 'absolute', left: 0, top: 0, width: 1080, height: 1920, background: 'radial-gradient(ellipse at 40% 45%, #f7f8f9 0%, #e7eaee 60%, #d9dde3 100%)' }}>
      <svg width={1080} height={1920} style={{ position: 'absolute', left: 0, top: 0 }}>{lines}</svg>
    </div>
  );
} else if (C.bg === 'sky') {
  const tiles = [];
  const horizon = fy(0.74);
  for (let r = 0; r < 9; r++) {
    const y0 = horizon + 260 * (1 - 1 / (1 + r * 0.35)), y1 = horizon + 260 * (1 - 1 / (1 + (r + 1) * 0.35));
    const w0 = 70 * (1 + r * 0.35) * 0.55, w1 = 70 * (1 + (r + 1) * 0.35) * 0.55;
    for (let c = -14; c < 14; c++) {
      if ((r + c) % 2 === 0) continue;
      tiles.push(<polygon key={r + '_' + c} points={`${540 + c * w0},${y0} ${540 + (c + 1) * w0},${y0} ${540 + (c + 1) * w1},${y1} ${540 + c * w1},${y1}`} fill="#0b0b0e" />);
    }
  }
  const drift = (t * 14) % 1300;
  bg = (
    <div style={{ position: 'absolute', left: 0, top: 0, width: 1080, height: 1920, overflow: 'hidden' }}>
      {src('sky')
        ? <img src={src('sky')} style={{ position: 'absolute', left: RX - 40 - t * 10, top: RY - 30, width: RW + 120, height: RH * 0.8, objectFit: 'cover', filter: 'saturate(1.1) brightness(1.22)' }} />
        : <div style={{ position: 'absolute', left: 0, top: RY - 30, width: 1080, height: RH * 0.8, background: 'linear-gradient(#5a9cf0, #bfdcff)' }}>
            {[0, 1, 2].map((i) => <div key={i} style={{ position: 'absolute', left: ((i * 420 + drift) % 1300) - 200, top: 60 + i * 70, width: 360, height: 90, borderRadius: 90, background: 'rgba(255,255,255,0.9)', filter: 'blur(14px)' }} />)}
          </div>}
      <div style={{ position: 'absolute', left: 0, top: horizon, width: 1080, height: 400, background: '#f7f7f9' }} />
      <svg width={1080} height={1920} style={{ position: 'absolute', left: 0, top: 0 }}>{tiles}</svg>
    </div>
  );
}

// The panel.
const panel = (
  <div style={{ position: 'absolute', left: 0, top: 0, width: PW, height: PH, borderRadius: 64, background: `rgba(${C.colors.panel},${C.alpha})`, boxShadow: '0 30px 80px rgba(0,0,0,0.55), inset 0 0 0 2px rgba(255,255,255,0.06)', overflow: 'hidden' }}>
    <div style={{ position: 'absolute', left: 0, width: PW, top: L.titleTop, textAlign: 'center', fontFamily: WIDE, fontSize: L.title, letterSpacing: -1.5, color: '#d9d9d9', textShadow: '0 2px 0 #6d6d6d, 0 6px 18px rgba(0,0,0,0.7)' }}>{C.headline}</div>
    <div style={{ position: 'absolute', left: 32, top: L.sideTop, width: 110, height: 230, display: 'flex', flexDirection: 'column', gap: 14 }}>
      {['Image', 'Video'].map((label, i) => (
        <div key={label} style={{ height: 108, borderRadius: 18, background: i ? 'transparent' : '#1d1e21', color: i ? '#9a9a9a' : '#e5e5e5', fontFamily: SANS, fontWeight: 600, fontSize: 18, display: 'flex', flexDirection: 'column', alignItems: 'center', justifyContent: 'center', gap: 8 }}>
          <div style={{ width: 26, height: 22, border: '2.5px solid currentColor', borderRadius: 4 }} />{label}
        </div>
      ))}
    </div>
    <div style={{ position: 'absolute', left: 170, top: L.boxTop, width: 1040, height: L.boxH, borderRadius: 30, background: `rgba(${C.colors.box},0.92)` }}>
      <div style={{ position: 'absolute', left: 30, top: 26, display: 'flex', gap: 14 }}>
        {C.thumbs.map((a, i) => (
          <div key={a + i} style={{ width: 86, height: 86, borderRadius: 14, overflow: 'hidden', background: `linear-gradient(135deg, hsl(${200 + i * 50},30%,38%), hsl(${230 + i * 50},35%,24%))` }}>
            {src(a) ? <img src={src(a)} style={{ width: 86, height: 86, objectFit: 'cover' }} /> : null}
          </div>
        ))}
        <div style={{ width: 66, height: 86, borderRadius: 14, background: '#25262a', display: 'flex', alignItems: 'center', justifyContent: 'center', color: '#cfcfcf', fontFamily: SANS, fontSize: 26 }}>{'✕'}</div>
      </div>
      <div style={{ position: 'absolute', left: 30, top: L.textTop, width: 960, height: L.textH, fontFamily: SANS, fontSize: 24, lineHeight: 1.45, color: showPrompt ? '#ececec' : '#77787c', whiteSpace: 'pre-wrap', overflow: 'hidden' }}>
        {showPrompt ? typed : C.placeholder}
        <span style={{ display: 'inline-block', width: 2, height: 26, marginLeft: 2, background: '#ececec', opacity: Math.floor(t * 3) % 2 ? 1 : 0, verticalAlign: 'middle' }} />
      </div>
      <div style={{ position: 'absolute', left: 30, top: L.barTop, display: 'flex', gap: 12 }}>
        {chip('+', 'plus', { width: 54, padding: 0, justifyContent: 'center', fontSize: 30 })}
        {chip(<span style={{ display: 'flex', alignItems: 'center', gap: 12 }}>{bars}{C.model}<span style={{ color: '#9a9a9a' }}>{'›'}</span></span>, 'model')}
        {C.chips.map((c, i) => chip(c, 'c' + i))}
      </div>
    </div>
    <div style={{ position: 'absolute', left: 1186, top: L.genTop, width: 200, height: L.genH, borderRadius: 22, background: `linear-gradient(160deg, ${C.colors.limeHi}, ${C.colors.lime} 55%, ${C.colors.limeLo})`, boxShadow: '0 0 30px rgba(216,242,46,0.25)', display: 'flex', flexDirection: 'column', alignItems: 'center', justifyContent: 'center', fontFamily: SANS, fontWeight: 800, color: C.colors.ink, fontSize: 24, letterSpacing: 0.5 }}>
      {C.button}<span style={{ fontSize: 20, fontWeight: 700, marginTop: 6 }}>{'✦ ' + C.cost}</span>
    </div>
    {C.dropdown && t >= C.dropdown.from && t < C.dropdown.to ? (
      <div style={{ position: 'absolute', left: 300, top: 120, width: 560, height: 470, borderRadius: 22, background: 'rgba(29,30,33,0.9)', boxShadow: '0 20px 60px rgba(0,0,0,0.6)', fontFamily: SANS, color: '#eee', padding: '18px 0', opacity: clamp((t - C.dropdown.from) / 0.1) }}>
        {C.dropdown.items.map((m, i) => (
          <div key={i} style={{ margin: i === C.dropdown.selected ? '34px 14px 0' : '8px 14px 0', padding: '14px 18px', borderRadius: 14, background: i === C.dropdown.selected ? '#2a2b2f' : 'transparent', display: 'flex', flexDirection: 'column', gap: 6 }}>
            <span style={{ fontSize: 24, fontWeight: 700 }}>{m[0]} {m[2] ? <span style={{ fontSize: 15, padding: '2px 8px', borderRadius: 6, background: m[2] === 'TOP' ? '#3b6cf2' : C.colors.lime, color: m[2] === 'TOP' ? '#fff' : '#111', fontStyle: 'italic' }}>{m[2]}</span> : null}</span>
            <span style={{ fontSize: 17, color: '#8c8c8c' }}>{m[1]}</span>
          </div>
        ))}
      </div>
    ) : null}
  </div>
);

// Cursor: an arrow, or a text beam inside the beam windows. Squashes on a click.
const [cux, cuy] = track(C.cursor);
const beam = C.beams.some((b) => t >= b[0] && t < b[1]);
const clicking = C.clicks.some((c) => t >= c[0] && t < c[1]);
const cursor = (
  <div style={{ position: 'absolute', left: cux, top: cuy, transform: `scale(${clicking ? 0.85 : 1})`, transformOrigin: '0 0' }}>
    {beam
      ? <svg width={22} height={44} viewBox="0 0 22 44"><path d="M3 3 H19 M11 3 V41 M3 41 H19" stroke="#fff" strokeWidth={3} /><path d="M3 3 H19 M11 3 V41 M3 41 H19" stroke="#000" strokeWidth={1} /></svg>
      : <svg width={40} height={52} viewBox="0 0 20 26"><path d="M1 1 L1 20 L6 15 L9.5 23 L12.5 21.7 L9 14 L16 14 Z" fill="#fff" stroke="#000" strokeWidth={1.2} strokeLinejoin="round" /></svg>}
  </div>
);

const bezel = C.bezel ? <div style={{ position: 'absolute', left: -46, top: -46, width: PW + 92, height: PH + 92, borderRadius: 104, background: 'linear-gradient(160deg, #e4e6e9, #c9ccd1)', boxShadow: '0 24px 60px rgba(0,0,0,0.35), inset 0 0 0 3px rgba(255,255,255,0.6)' }} /> : null;

// Title badges: two stacked words, the second overlapping the first's baseline, with a soft glow.
const badges = C.badges.filter((b) => t >= b.from && t < b.to).map((b, i) => {
  const u = (t - b.from) / 0.18;
  const sc = (0.92 + 0.08 * ease(u)) * b.scale;
  const op = clamp(u / 1.2) * (1 - clamp((t - (b.to - 0.208)) / 0.208));
  return (
    <div key={i} style={{ position: 'absolute', left: fx(b.x), top: fy(b.y), transform: `translate(-50%, -50%) scale(${sc})`, textAlign: 'center', lineHeight: 0.9, opacity: op, filter: 'drop-shadow(0 0 22px rgba(170,195,255,0.55))' }}>
      <div style={{ fontFamily: WIDE, fontSize: 74, color: '#fbfbfb', letterSpacing: -1.5, textShadow: '0 2px 0 #9aa4b8, 0 4px 0 #4b5470, 0 0 18px rgba(255,255,255,0.35)' }}>{b.line1}</div>
      <div style={{ fontFamily: WIDE, fontSize: 104, color: C.colors.badgeBlue, letterSpacing: -2, marginTop: -26, textShadow: '0 3px 0 #6f8fe6, 0 6px 0 #3b52b8, 0 0 24px rgba(160,190,255,0.6)' }}>{b.line2}</div>
      <div style={{ position: 'absolute', left: -30, top: 30, color: '#9fbaff', fontSize: 44 }}>{'✦'}</div>
      <div style={{ position: 'absolute', right: -34, top: -18, color: '#9fbaff', fontSize: 38 }}>{'✦'}</div>
    </div>
  );
});

return (
  <div style={{ position: 'relative', width, height, overflow: 'hidden' }}>
    <div style={{ position: 'absolute', left: 0, top: 0, width: 1080, height: 1920, transform: `scale(${S})`, transformOrigin: '0 0', opacity: fadeIn, filter: fadeIn < 1 ? `blur(${(1 - fadeIn) * 8}px)` : 'none' }}>
      {bg}
      <div style={{ position: 'absolute', left: cx - (PW * k) / 2, top: cy - (PH * k) / 2, width: PW, height: PH, transform: `scale(${k})`, transformOrigin: '0 0', opacity: vis }}>
        {bezel}
        {panel}
        {cursor}
      </div>
      {badges}
    </div>
  </div>
);
}
