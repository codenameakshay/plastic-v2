// size: 1920x1080 or 1080x1920
// Centered mark: flowing waves, splines, waveforms, scanlines and converging ribbons anchored on a pixel-exact centered mark.
// Modes: rainbow-wave, sine-ribbon, audio-waveform, curved-scanlines, radiating-splines, converging-ribbons.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, width, height, fps }) {
const CONFIG = {
  mode: 'converging-ribbons', // 'rainbow-wave' | 'sine-ribbon' | 'audio-waveform' | 'curved-scanlines' | 'radiating-splines' | 'converging-ribbons'
  bg: '#fcf7f4',
  accent: '#0F52C7',
  markFill: 'rainbow', // hex color or 'rainbow'
  markPath: 'M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z',
  waveColor: '', // optional override for sine-ribbon; defaults to bright shade of accent
  barColor: '#e81c4f',
  rainbowColors: ['#61BB46', '#FDB827', '#F5821F', '#E03A3E', '#963D97', '#009DDC'],
  duration: 0.533,
  retractAt: 0.35, // converging-ribbons: time when ribbons zip inward into the mark with MotionBlur
  blurSamples: 14,
};

const C = CONFIG;
const A = { position: 'absolute' };
const hexToRgb = (hex) => {
  const h = String(hex || '#000000').replace('#', '');
  const f = h.length === 3 ? h.split('').map((c) => c + c).join('') : h.slice(0, 6);
  const n = parseInt(f, 16) || 0;
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
};
const mixHex = (hexA, hexB, weightA) => {
  const [r1, g1, b1] = hexToRgb(hexA);
  const [r2, g2, b2] = hexToRgb(hexB);
  const w = Math.max(0, Math.min(1, weightA));
  const c = (a, b) => Math.round(a * w + b * (1 - w)).toString(16).padStart(2, '0');
  return `#${c(r1, r2)}${c(g1, g2)}${c(b1, b2)}`;
};
const cx = width / 2;
const cy = height / 2;
const unit = Math.min(width, height);
const markSize = Math.round((unit * 0.118) / 2) * 2;
const dur = Math.max(0.05, C.duration);
const rainbow = (C.rainbowColors && C.rainbowColors.length >= 6)
  ? C.rainbowColors
  : ['#61BB46', '#FDB827', '#F5821F', '#E03A3E', '#963D97', '#009DDC'];
const sineColor = C.waveColor || mixHex(C.accent, '#ffffff', 0.72);

const renderMark = (size, fill, keyId) => (
  <svg width={size} height={size} viewBox="0 0 100 100" style={{ display: 'block' }}>
    {fill === 'rainbow' ? (
      <defs>
        <linearGradient id={keyId} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={rainbow[0]} />
          <stop offset="17%" stopColor={rainbow[0]} />
          <stop offset="17%" stopColor={rainbow[1]} />
          <stop offset="34%" stopColor={rainbow[1]} />
          <stop offset="34%" stopColor={rainbow[2]} />
          <stop offset="51%" stopColor={rainbow[2]} />
          <stop offset="51%" stopColor={rainbow[3]} />
          <stop offset="68%" stopColor={rainbow[3]} />
          <stop offset="68%" stopColor={rainbow[4]} />
          <stop offset="84%" stopColor={rainbow[4]} />
          <stop offset="84%" stopColor={rainbow[5]} />
          <stop offset="100%" stopColor={rainbow[5]} />
        </linearGradient>
      </defs>
    ) : null}
    <path d={C.markPath} fill={fill === 'rainbow' ? `url(#${keyId})` : fill} fillRule="evenodd" />
  </svg>
);

const buildWave = (t) => {
  const u = Math.max(0, Math.min(1, t / dur));

  if (C.mode === 'rainbow-wave') {
    const shift = u * width * 0.08;
    const sw = Math.max(8, unit * 0.017);
    return (
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0 }}>
        {rainbow.map((col, i) => {
          const dy = (i - 2.5) * sw * 1.15;
          const d = `M ${-80} ${cy - unit * 0.14 + dy} C ${width * 0.22 + shift} ${cy - unit * 0.44 + dy}, ${width * 0.34} ${cy + dy}, ${cx - markSize * 0.72} ${cy + dy} M ${cx + markSize * 0.72} ${cy + dy} C ${width * 0.66} ${cy + dy}, ${width * 0.78 - shift} ${cy + unit * 0.44 + dy}, ${width + 80} ${cy + unit * 0.14 + dy}`;
          return <path key={`rw-${i}`} d={d} fill="none" stroke={col} strokeWidth={sw} strokeLinecap="round" />;
        })}
      </svg>
    );
  }

  if (C.mode === 'sine-ribbon') {
    const phase = u * 2.2;
    const lines = 14;
    return (
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0 }}>
        {Array.from({ length: lines }).map((_, li) => {
          const offY = (li - lines / 2) * (unit * 0.014);
          const pts = [];
          for (let s = 0; s <= 40; s++) {
            const x = (s / 40) * width;
            const y = cy + Math.sin((s / 40) * Math.PI * 2.6 + phase + li * 0.05) * unit * 0.22 + offY;
            pts.push(`${s === 0 ? 'M' : 'L'}${x.toFixed(1)},${y.toFixed(1)}`);
          }
          return <path key={`sr-${li}`} d={pts.join(' ')} fill="none" stroke={sineColor} strokeWidth={3} strokeOpacity={0.38} />;
        })}
      </svg>
    );
  }

  if (C.mode === 'audio-waveform') {
    const count = 92;
    const step = width / count;
    return (
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0 }}>
        {Array.from({ length: count }).map((_, i) => {
          const x = (i + 0.5) * step;
          const dist = Math.abs(x - cx);
          if (dist < markSize * 0.68) return null;
          const norm = i / count;
          const env = 0.25 + 0.75 * Math.pow(Math.abs(Math.sin(norm * Math.PI * 5.2 + u * 2.8)), 1.6);
          const ripple = 0.6 + 0.4 * Math.sin(i * 1.9 + u * 12.0);
          const barH = Math.max(unit * 0.03, unit * 0.66 * env * ripple);
          return (
            <rect
              key={`wf-${i}`}
              x={x - step * 0.26}
              y={cy - barH / 2}
              width={Math.max(3, step * 0.52)}
              height={barH}
              rx={step * 0.25}
              fill={C.barColor}
              opacity={0.72 + 0.28 * env}
            />
          );
        })}
      </svg>
    );
  }

  if (C.mode === 'curved-scanlines') {
    const rows = 44;
    return (
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0 }}>
        {Array.from({ length: rows }).map((_, r) => {
          const ny = (r / (rows - 1)) * 2 - 1;
          const baseY = cy + ny * height * 0.52;
          const bend = Math.sin(ny * Math.PI) * unit * 0.08 * Math.cos(u * Math.PI * 1.2);
          const d = `M -40 ${baseY} Q ${cx} ${baseY - bend} ${width + 40} ${baseY}`;
          const lum = Math.round(135 + 100 * (1 - Math.abs(ny)));
          return (
            <path
              key={`cs-${r}`}
              d={d}
              fill="none"
              stroke={`rgb(${lum},${lum},${lum})`}
              strokeWidth={1.6}
              strokeOpacity={0.22 + 0.55 * (1 - Math.abs(ny))}
            />
          );
        })}
      </svg>
    );
  }

  if (C.mode === 'radiating-splines') {
    const cols = [rainbow[3], rainbow[2], rainbow[1], rainbow[0], rainbow[5], rainbow[4]];
    const sw = Math.max(14, Math.round(unit * 0.025)); // 27 px on 1080p
    const spin = u * 14;
    const rad = Math.max(width, height) * 0.65;
    return (
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0 }}>
        <g transform={`rotate(${spin} ${cx} ${cy})`}>
          {cols.map((col, i) => {
            const a = (i / 6) * Math.PI * 2 - Math.PI * 0.68;
            const r0 = markSize * 0.82;
            const x0 = cx + Math.cos(a) * r0;
            const y0 = cy + Math.sin(a) * r0;
            const x3 = cx + Math.cos(a + 0.12) * rad;
            const y3 = cy + Math.sin(a + 0.12) * rad;
            const c1a = a + 0.48;
            const c2a = a - 0.34;
            const d = `M ${x0} ${y0} C ${cx + Math.cos(c1a) * rad * 0.35} ${cy + Math.sin(c1a) * rad * 0.35}, ${cx + Math.cos(c2a) * rad * 0.68} ${cy + Math.sin(c2a) * rad * 0.68}, ${x3} ${y3}`;
            return <path key={`sp-${i}`} d={d} fill="none" stroke={col} strokeWidth={sw} strokeLinecap="round" />;
          })}
        </g>
      </svg>
    );
  }

  // converging-ribbons: 6 bold horizontal symmetrical ribbons zipping cleanly into the mark before cut
  const retractU = Math.max(0, Math.min(1, (t - C.retractAt) / Math.max(0.05, dur - C.retractAt)));
  const retractEase = Math.pow(retractU, 2.1); // snappy expo-in zip into the mark
  const reach = (1 - retractEase) * (width * 0.56);
  const sw = Math.max(14, Math.round(unit * 0.025)); // 27 px on 1080p
  const gap = markSize * 0.78;
  const amp = unit * 0.375 * (1 - retractEase * 0.6);
  const leftCols = [rainbow[0], rainbow[2], rainbow[4]];
  const rightCols = [rainbow[1], rainbow[3], rainbow[5]];
  const dirs = [-1, 0, 1];

  return (
    <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0 }}>
      {leftCols.map((col, i) => {
        const dir = dirs[i];
        const xStart = cx - gap;
        const xEnd = cx - gap - reach;
        const yStart = cy + dir * sw * 1.48;
        const yEnd = cy + dir * amp;
        const d = `M ${xStart} ${yStart} C ${xStart - reach * 0.34} ${yStart}, ${xStart - reach * 0.56} ${yEnd}, ${xEnd} ${yEnd}`;
        return <path key={`cl-${i}`} d={d} fill="none" stroke={col} strokeWidth={sw} strokeLinecap="round" opacity={retractU > 0.96 ? 0 : 1} />;
      })}
      {rightCols.map((col, i) => {
        const dir = dirs[i];
        const xStart = cx + gap;
        const xEnd = cx + gap + reach;
        const yStart = cy + dir * sw * 1.48;
        const yEnd = cy + dir * amp;
        const d = `M ${xStart} ${yStart} C ${xStart + reach * 0.34} ${yStart}, ${xStart + reach * 0.56} ${yEnd}, ${xEnd} ${yEnd}`;
        return <path key={`cr-${i}`} d={d} fill="none" stroke={col} strokeWidth={sw} strokeLinecap="round" opacity={retractU > 0.96 ? 0 : 1} />;
      })}
    </svg>
  );
};

const useBlur = C.mode === 'converging-ribbons' && time >= C.retractAt;

return (
  <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: C.bg }}>
    {useBlur ? (
      <div style={{ ...A, inset: 0 }}>
        <MotionBlur time={time} fps={fps || 60} samples={C.blurSamples} render={buildWave} />
      </div>
    ) : buildWave(time)}

    {/* Exact pixel-centered mark */}
    <div style={{
      ...A,
      left: cx - markSize / 2,
      top: cy - markSize / 2,
      width: markSize,
      height: markSize,
      zIndex: 10,
    }}>
      {renderMark(markSize, C.markFill, 'wh-rb')}
    </div>
  </div>
);
}
