// size: 1080x1920
// Retro history explainer: the proof. A hard vertical whip-pan up (real motion blur) lands on an aged newspaper lying on
// crimson linen, tilted, beside photographic props. A yellow highlighter sweeps the headline line by line on the voice.
// Edit CONFIG only. Times are seconds from the start of THIS clip. Write distinct body text for each column.
// Assets (optional): cloth = crimson woven linen, photo = the article's picture (a micrograph, a portrait), plus any
// names listed in `props` (photographic cut-outs: a stethoscope, a thermometer). Missing assets are skipped or drawn plain.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, width, height, assets }) {
const CONFIG = {
  masthead: 'The Daily Chronicle',
  left: 'ESTABLISHED 1847 VOL. XII',
  right: 'MONDAY EDITION PRICE 2d.',
  headline: ['Scientific evidence', 'confirms microbes', 'cause disease'], // one highlighter sweep per line
  highlight: [[0.8, 1.4], [1.4, 1.85], [1.85, 2.25]], // [start, end] of each sweep
  highlighter: '#f6b71c',
  standfirst: 'Germ theory, once doubted, is now proven by new research, showing that microscopic organisms are responsible for illness.',
  columns: [
    { head: 'A Turning Point in Medicine', body: 'Physicians who once dismissed the notion of invisible agents of disease now concede that careful washing of the hands before attending a patient prevents fever. Wards that adopted the practice report far fewer deaths among mothers.' },
    { head: 'New Discoveries, Healthier Lives', body: 'Across the continent, surgeons boil their instruments and scrub their hands. Patients recover sooner, and the dreaded childbed fever grows rare.' },
    { head: 'Global Impact', body: 'From Vienna to London, the lesson spreads. Public health boards order clean water and sanitary wards, and the death rate in maternity clinics falls year after year.' },
  ],
  // Paper pose: centre px, rotate, scale. Keep the paper ~15% smaller than the frame and left of centre so props show.
  paper: { x: 480, y: 830, rotate: -8, scale: 0.9 },
  // Photographic props: { asset, x, y, w, rotate } in px. Drawn under the paper.
  props: [{ asset: 'prop1', x: 560, y: 180, w: 640, rotate: 0 }, { asset: 'prop2', x: 40, y: 1440, w: 380, rotate: 150 }],
  whip: 0.75, // s the whip-pan takes to land
  cloth: '#9a2020',
};

const C = CONFIG;
const A = { position: 'absolute' };
const io = (x) => x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
const oc = (x) => 1 - Math.pow(1 - x, 3);
const kf = (t, keys) => { if (t <= keys[0][0]) return keys[0][1]; for (let i = 1; i < keys.length; i++) { if (t <= keys[i][0]) { const u = (t - keys[i - 1][0]) / (keys[i][0] - keys[i - 1][0]); const e = keys[i][2] === 1 ? u : keys[i][2] === 2 ? oc(u) : io(u); return keys[i - 1][1] + (keys[i][1] - keys[i - 1][1]) * e; } } return keys[keys.length - 1][1]; };
const k = Math.max(width / 1080, height / 1920);
const cloth = assets && assets.cloth;
const photo = assets && assets.photo;
const P = C.paper;
const hl = { position: 'relative', display: 'inline-block' };
const bar = (p) => ({ position: 'absolute', left: -6, top: 8, height: 56, width: `calc(${p * 100}% + 12px)`, background: C.highlighter, opacity: p > 0 ? 0.92 : 0 });
const body = { fontSize: 12, lineHeight: 1.25, color: '#3a3428', textAlign: 'justify', overflow: 'hidden' };

const scene = (t) => {
  const w = C.whip;
  const cam = kf(t, [[0, -1920], [w * 0.23, -1540, 1], [w * 0.43, -540, 1], [w * 0.63, -280, 2], [w, 0, 2]]);
  const settle = kf(t, [[w * 0.4, 1.25], [w * 0.6, 1.18], [w + 0.4, 1.06], [w + 1.2, 1.0], [w + 4, 0.98, 1]]);
  const tilt = kf(t, [[w * 0.4, -14], [w + 0.2, P.rotate - 1], [w + 1.2, P.rotate]]);
  return (
    <div style={{ ...A, inset: 0, overflow: 'hidden', background: C.cloth }}>
      <div style={{ ...A, inset: 0, transform: `translateY(${cam}px)` }}>
        <div style={{ ...A, left: -100, top: -2300, width: 1280, height: 4400 }}>
          {cloth ? <img src={cloth.url} style={{ ...A, inset: 0, width: 1280, height: 4400, objectFit: 'cover', filter: 'saturate(1.1) brightness(1.1)' }} /> : null}
          <div style={{ ...A, inset: 0, backgroundImage: 'repeating-linear-gradient(0deg, rgba(60,0,0,0.16) 0px, rgba(60,0,0,0.16) 1px, transparent 1px, transparent 4px), repeating-linear-gradient(90deg, rgba(255,220,220,0.08) 0px, rgba(255,220,220,0.08) 1px, transparent 1px, transparent 4px)' }} />
          <div style={{ ...A, inset: 0, background: 'rgba(200,24,30,0.28)', mixBlendMode: 'multiply' }} />
        </div>
        {C.props.map((p, i) => assets && assets[p.asset]
          ? <img key={i} src={assets[p.asset].url} style={{ ...A, left: p.x, top: p.y, width: p.w, transform: `rotate(${p.rotate}deg)`, filter: 'drop-shadow(0px 10px 12px rgba(40,0,0,0.5))' }} />
          : null)}
        <div style={{ ...A, left: P.x, top: P.y, width: 0, height: 0, transform: `rotate(${tilt}deg) scale(${P.scale * settle})` }}>
          <div style={{ ...A, left: -372, top: -478, width: 744, height: 980, transform: 'rotate(3deg)', background: '#d9ccae', boxShadow: '0 10px 24px rgba(0,0,0,0.35)' }} />
          <div style={{ ...A, left: -365, top: -482, width: 730, height: 965, background: 'linear-gradient(135deg, #f3ead6, #e6d9bb)', boxShadow: '0 12px 28px rgba(0,0,0,0.45), inset 0 0 40px rgba(130,100,50,0.35)', overflow: 'hidden', fontFamily: 'Old Standard TT, Georgia, serif', color: '#1a1712' }}>
            <div style={{ ...A, left: 0, top: 22, width: 730, textAlign: 'center', fontSize: 56, fontWeight: 700, letterSpacing: -1, whiteSpace: 'nowrap' }}>{C.masthead}</div>
            <div style={{ ...A, left: 20, top: 28, width: 110, fontSize: 9, lineHeight: 1.2, color: '#4a4436' }}>{C.left}</div>
            <div style={{ ...A, left: 600, top: 28, width: 110, fontSize: 9, lineHeight: 1.2, color: '#4a4436', textAlign: 'right' }}>{C.right}</div>
            <div style={{ ...A, left: 18, top: 94, width: 694, height: 3, background: '#2a251c' }} />
            <div style={{ ...A, left: 18, top: 100, width: 694, height: 1, background: '#2a251c' }} />
            <div style={{ ...A, left: 26, top: 110, width: 680, fontSize: 60, fontWeight: 700, lineHeight: '62px', letterSpacing: -1 }}>
              {C.headline.map((line, i) => {
                const h = C.highlight[i] ? kf(t, [[C.highlight[i][0], 0], [C.highlight[i][1], 1, 1]]) : 0;
                return <div key={i} style={{ whiteSpace: 'nowrap' }}><span style={hl}><span style={bar(h)} /><span style={{ position: 'relative' }}>{line}</span></span></div>;
              })}
            </div>
            <div style={{ ...A, left: 26, top: 312, width: 680, fontSize: 15, lineHeight: 1.15, color: '#2f2a20' }}>{C.standfirst}</div>
            <div style={{ ...A, left: 26, top: 370, width: 190, fontSize: 25, fontWeight: 700, lineHeight: 1.0 }}>{C.columns[0].head}</div>
            <div style={{ ...A, left: 26, top: 456, width: 190, height: 220, ...body }}>{C.columns[0].body}</div>
            <div style={{ ...A, left: 232, top: 372, width: 474, height: 300, overflow: 'hidden', background: '#2a2a2a' }}>
              {photo ? <img src={photo.url} style={{ ...A, left: 0, top: 0, width: 474, height: 300, objectFit: 'cover', filter: 'grayscale(1) contrast(1.35) brightness(1.3)' }} /> : null}
            </div>
            <div style={{ ...A, left: 18, top: 690, width: 694, height: 2, background: '#2a251c' }} />
            <div style={{ ...A, left: 26, top: 706, width: 210, fontSize: 21, fontWeight: 700, lineHeight: 1.0 }}>{C.columns[1].head}</div>
            <div style={{ ...A, left: 26, top: 760, width: 210, height: 180, ...body }}>{C.columns[1].body}</div>
            <div style={{ ...A, left: 260, top: 706, width: 210, fontSize: 21, fontWeight: 700, lineHeight: 1.0 }}>{C.columns[2].head}</div>
            <div style={{ ...A, left: 260, top: 740, width: 210, height: 200, ...body }}>{C.columns[2].body}</div>
            <div style={{ ...A, left: 494, top: 706, width: 210, height: 230, background: 'repeating-linear-gradient(#cbbd9c 0px, #cbbd9c 2px, transparent 2px, transparent 14px)', opacity: 0.6 }} />
          </div>
        </div>
      </div>
      <div style={{ ...A, inset: 0, background: 'radial-gradient(ellipse at 50% 45%, rgba(0,0,0,0) 50%, rgba(40,0,0,0.5))' }} />
    </div>
  );
};

return (
  <div style={{ ...A, left: 0, top: 0, width, height, overflow: 'hidden', background: C.cloth }}>
    <div style={{ ...A, left: (width - 1080 * k) / 2, top: (height - 1920 * k) / 2, width: 1080, height: 1920, transformOrigin: '0 0', transform: `scale(${k})`, overflow: 'hidden' }}>
      {time < C.whip ? <MotionBlur time={time} samples={32} render={scene} /> : scene(time)}
    </div>
  </div>
);
}
