// size: 1080x1080
// Lyric collage reel: sans and italic-serif lyric words that rise in letter by letter on the beat,
// with an optional exit where every letter streaks outward with directional motion blur.
// Edit CONFIG. Times are seconds from the start of THIS clip. Place the clip at 0 for the whole reel
// so they are song times. All sizes and positions are in a 1080x1080 frame and scale with the frame.
import { MotionBlur } from 'plastic/motion';
export default function Graphic({ time, width, height }) {

const CONFIG = {
  color: '#EFEAE5', // flat warm off-white. No glow, no shadow.
  rise: 40, // px a letter climbs while it fades in
  riseTime: 0.22, // seconds per letter
  // One entry per lyric word. kind 'sans' = Poppins 600, 'serif' = Playfair Display italic 600.
  // x, y = top-left of the word. at = the beat the first letter lands. step = seconds between letters.
  // times (optional) = one onset per letter, overrides at/step. rot = degrees, negative is counter-clockwise.
  words: [
    { text: 'Words on', kind: 'sans', x: 150, y: 150, size: 150, at: 0.3, step: 0.1, rot: 0 },
    { text: 'the beat', kind: 'sans', x: 230, y: 420, size: 62, at: 1.2, step: 0.12, rot: -12 },
    { text: 'of any song', kind: 'serif', x: 640, y: 380, size: 62, at: 2.0, step: 0.08, rot: 0 },
  ],
  // Exit streak: from exitAt each letter flies out from the centre along its own direction and is blurred along it.
  exitAt: 4.2,
  exitDur: 0.25,
  exitDistance: 150, // px offset added to each letter's push from the centre
  exitGain: 7, // how far the streak travels, as a multiple of the letter's distance from the centre. 7 clears the frame.
};

const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
const out = (x) => 1 - Math.pow(1 - x, 3);
const FONT = {
  sans: { fontFamily: 'Poppins, Inter, sans-serif', fontWeight: 600, fontStyle: 'normal', cw: 0.62 },
  serif: { fontFamily: 'Playfair Display, Georgia, serif', fontWeight: 600, fontStyle: 'italic', cw: 0.5 },
};

  const C = CONFIG;
  const k = Math.min(width, height) / 1080;
  const ox = (width - 1080 * k) / 2;
  const oy = (height - 1080 * k) / 2;

  const draw = (T) => {
    const exitP = C.exitAt == null ? 0 : C.exitDur > 0 ? clamp((T - C.exitAt) / C.exitDur, 0, 1) : (T >= C.exitAt ? 1 : 0);
    const kk = C.exitGain * exitP * exitP;
    return (
      <div style={{ position: 'absolute', left: ox, top: oy, width: 1080, height: 1080, transformOrigin: '0 0', transform: `scale(${k})` }}>
        {C.words.map((w, wi) => {
          const f = FONT[w.kind] || FONT.sans;
          const cw = w.size * f.cw; // rough advance, only used to aim the exit streaks
          return (
            <div key={wi} style={{ position: 'absolute', left: w.x, top: w.y, fontSize: w.size, lineHeight: 1, whiteSpace: 'pre',
              color: C.color, fontFamily: f.fontFamily, fontWeight: f.fontWeight, fontStyle: f.fontStyle,
              transformOrigin: `0px ${0.85 * w.size}px`, transform: `rotate(${w.rot || 0}deg)` }}>
              {w.text.split('').map((ch, i) => {
                const on = Array.isArray(w.times) && w.times[i] != null ? w.times[i] : (w.at ?? 0) + i * (w.step ?? 0.1);
                const e = C.riseTime > 0 ? out(clamp((T - on) / C.riseTime, 0, 1)) : (T >= on ? 1 : 0);
                const cx = w.x + (i + 0.5) * cw;
                const dir = cx < 540 ? -1 : 1;
                return (
                  <span key={i} style={{ display: 'inline-block', whiteSpace: 'pre', opacity: e,
                    transform: `translate(${((cx - 540) + dir * C.exitDistance) * kk}px, ${(1 - e) * C.rise}px)` }}>{ch}</span>
                );
              })}
            </div>
          );
        })}
      </div>
    );
  };
  const exiting = C.exitAt != null && C.exitDur > 0 && time > C.exitAt && time < C.exitAt + C.exitDur + 0.2;
  return (
    <div style={{ position: 'absolute', left: 0, top: 0, width, height, overflow: 'hidden' }}>
      {exiting ? <MotionBlur time={time} render={draw} samples={16} /> : draw(time)}
    </div>
  );
}
