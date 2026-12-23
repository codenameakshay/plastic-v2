// size: 1920x1080 or 1080x1920
// Centered mark: radial & concentric graphic worlds built around a pixel-exact centered mark.
// Modes: arch-grid, rainbow-arcs, dial-ticks, rainbow-rosette, wire-spiral, progress-rings, concentric-contours, badge-ring.
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height }) {
const CONFIG = {
  mode: 'progress-rings', // 'arch-grid' | 'rainbow-arcs' | 'dial-ticks' | 'rainbow-rosette' | 'wire-spiral' | 'progress-rings' | 'concentric-contours' | 'badge-ring'
  bg: '#070609',
  accent: '#0F52C7',
  markFill: '#ffffff',
  markPath: 'M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z',
  ringColors: ['#ff1e56', '#7dff2b', '#00e5ff'],
  rosetteColors: ['#ff9f1c', '#ffd166', '#8ac926', '#2ec4b6', '#3a86ff', '#8338ec', '#ff4d8d', '#ff595e'],
  rainbowColors: ['#e53935', '#f58220', '#f0c419', '#5cb85c', '#1e88e5', '#8e44ad'],
  contourColor: '#b7c982',
  duration: 0.3,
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
const dialOuterCol = mixHex(C.accent, '#ffffff', 0.45);
const dialTickCol = mixHex(C.accent, '#ffffff', 0.72);
const wireCol = mixHex(C.accent, '#ffffff', 0.48);
const ring0 = (C.ringColors && C.ringColors[0]) || C.accent;
const tickMajorCol = mixHex(ring0, '#000000', 0.36);
const tickMinorCol = mixHex(ring0, '#000000', 0.20);
const rainbowCols = (C.rainbowColors && C.rainbowColors.length)
  ? C.rainbowColors
  : ['#e53935', '#f58220', '#f0c419', '#5cb85c', '#1e88e5', '#8e44ad'];
const cx = width / 2;
const cy = height / 2;
const unit = Math.min(width, height);
const markSize = Math.round((unit * 0.118) / 2) * 2;
const dur = Math.max(0.05, C.duration);
const u = Math.max(0, Math.min(1, time / dur));
const easeOut = 1 - Math.pow(1 - u, 3);

const renderMark = (size, fill) => (
  <svg width={size} height={size} viewBox="0 0 100 100" style={{ display: 'block' }}>
    <path d={C.markPath} fill={fill} fillRule="evenodd" />
  </svg>
);

return (
  <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: C.bg }}>
    <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0 }}>
      {C.mode === 'arch-grid' ? (
        <g stroke="#d8d8df" strokeWidth={1.5} fill="none" opacity={0.9}>
          <line x1={0} y1={cy - markSize * 0.5} x2={width} y2={cy - markSize * 0.5} />
          <line x1={0} y1={cy + markSize * 0.5} x2={width} y2={cy + markSize * 0.5} />
          <line x1={cx - markSize * 0.5} y1={0} x2={cx - markSize * 0.5} y2={height} />
          <line x1={cx + markSize * 0.5} y1={0} x2={cx + markSize * 0.5} y2={height} />
          <line x1={0} y1={cy} x2={width} y2={cy} strokeDasharray="6 6" />
          <line x1={cx} y1={0} x2={cx} y2={height} strokeDasharray="6 6" />
          {[0.9, 1.55, 2.35].map((m, i) => (
            <circle key={`ag-${i}`} cx={cx} cy={cy} r={markSize * m * (0.94 + 0.06 * easeOut)} />
          ))}
        </g>
      ) : null}

      {C.mode === 'rainbow-arcs' ? (
        <g transform={`rotate(${-14 + u * 24} ${cx} ${cy})`} fill="none" strokeLinecap="round">
          {[0,1,2,3,4,5,6,7,8,9,10,11,12,13].map((i) => {
            const r = markSize * 1.05 + i * (unit * 0.026);
            const circ = 2 * Math.PI * r;
            return (
              <circle
                key={`ra-${i}`} cx={cx} cy={cy} r={r}
                stroke={rainbowCols[i % rainbowCols.length]}
                strokeWidth={Math.max(4, unit * 0.007)}
                strokeDasharray={`${circ * 0.66} ${circ}`}
                transform={`rotate(${42 + i * 2} ${cx} ${cy})`}
                opacity={0.92}
              />
            );
          })}
        </g>
      ) : null}

      {C.mode === 'dial-ticks' ? (
        <g transform={`rotate(${u * 18} ${cx} ${cy})`}>
          <circle cx={cx} cy={cy} r={unit * 0.27} fill="none" stroke={dialOuterCol} strokeWidth={2.5} />
          <circle cx={cx} cy={cy} r={unit * 0.215} fill="none" stroke={dialOuterCol} strokeWidth={2} />
          {Array.from({ length: 60 }).map((_, i) => {
            const ang = (i / 60) * Math.PI * 2;
            const major = i % 5 === 0;
            const r1 = unit * (major ? 0.215 : 0.232);
            const r2 = unit * 0.266;
            return (
              <line
                key={`dt-${i}`}
                x1={cx + Math.cos(ang) * r1} y1={cy + Math.sin(ang) * r1}
                x2={cx + Math.cos(ang) * r2} y2={cy + Math.sin(ang) * r2}
                stroke={dialTickCol}
                strokeWidth={major ? 3.2 : 1.8}
              />
            );
          })}
        </g>
      ) : null}

      {C.mode === 'rainbow-rosette' ? (
        <g transform={`translate(${cx} ${cy}) scale(${0.94 + 0.06 * easeOut}) rotate(${-14 + u * 28}) translate(${-cx} ${-cy})`}>
          {C.rosetteColors.map((col, i) => {
            const deg = i * (360 / C.rosetteColors.length);
            const pw = unit * 0.148;
            const ph = unit * 0.255;
            return (
              <rect
                key={`rr-${i}`}
                x={cx - pw / 2}
                y={cy - ph - markSize * 0.48}
                width={pw}
                height={ph}
                rx={pw / 2}
                fill={col}
                opacity={0.86}
                transform={`rotate(${deg} ${cx} ${cy})`}
              />
            );
          })}
        </g>
      ) : null}

      {C.mode === 'wire-spiral' ? (
        <g fill="none" stroke={wireCol} strokeWidth={2} opacity={0.78}>
          {Array.from({ length: 18 }).map((_, i) => {
            const s = markSize * 1.15 + i * unit * 0.055;
            const rot = i * 4.2 + u * 16;
            return (
              <rect
                key={`ws-${i}`}
                x={cx - s / 2} y={cy - s / 2} width={s} height={s}
                rx={s * 0.26}
                transform={`rotate(${rot} ${cx} ${cy})`}
              />
            );
          })}
        </g>
      ) : null}

      {C.mode === 'progress-rings' ? (
        <g>
          {/* Outer subtle dial ticks */}
          {Array.from({ length: 72 }).map((_, i) => {
            const ang = (i / 72) * Math.PI * 2;
            const r1 = unit * 0.345;
            const r2 = unit * (i % 6 === 0 ? 0.382 : 0.365);
            return (
              <line
                key={`pt-${i}`}
                x1={cx + Math.cos(ang) * r1} y1={cy + Math.sin(ang) * r1}
                x2={cx + Math.cos(ang) * r2} y2={cy + Math.sin(ang) * r2}
                stroke={i % 6 === 0 ? tickMajorCol : tickMinorCol}
                strokeWidth={2.5}
              />
            );
          })}
          {[0, 1, 2].map((idx) => {
            const r = unit * (0.305 - idx * 0.068);
            const sw = unit * 0.052;
            const circ = 2 * Math.PI * r;
            const baseFrac = [0.76, 0.64, 0.56][idx];
            const frac = Math.min(0.95, baseFrac + 0.18 * easeOut);
            const col = C.ringColors[idx % C.ringColors.length];
            return (
              <g key={`pr-${idx}`}>
                <circle cx={cx} cy={cy} r={r} fill="none" stroke={col} strokeOpacity={0.18} strokeWidth={sw} />
                <circle
                  cx={cx} cy={cy} r={r} fill="none"
                  stroke={col} strokeWidth={sw} strokeLinecap="round"
                  strokeDasharray={`${circ * frac} ${circ}`}
                  transform={`rotate(${-90 + idx * 14 + u * 24} ${cx} ${cy})`}
                />
              </g>
            );
          })}
        </g>
      ) : null}

      {C.mode === 'concentric-contours' ? (
        <g fill="none" stroke={C.contourColor} strokeWidth={2.4}>
          {Array.from({ length: 28 }).map((_, i) => {
            const phase = (i + u * 1.4);
            const s = markSize * 1.15 + phase * unit * 0.056;
            const rx = Math.min(s * 0.28, unit * 0.14);
            return (
              <rect
                key={`cc-${i}`}
                x={cx - s / 2} y={cy - s / 2} width={s} height={s} rx={rx}
                opacity={0.75}
              />
            );
          })}
        </g>
      ) : null}

      {C.mode === 'badge-ring' ? (
        <g>
          {Array.from({ length: 8 }).map((_, i) => {
            const ang = (i / 8) * Math.PI * 2 - Math.PI / 2 + u * 0.42;
            const orbitR = unit * 0.305;
            const bx = cx + Math.cos(ang) * orbitR;
            const by = cy + Math.sin(ang) * orbitR;
            const bs = unit * 0.105;
            const shapeRot = (i * 45) + u * 35;
            const mini = bs * 0.44;
            return (
              <g key={`br-${i}`} transform={`translate(${bx}, ${by})`}>
                {i % 4 === 0 ? (
                  <circle cx={0} cy={0} r={bs * 0.54} fill={C.accent} />
                ) : i % 4 === 1 ? (
                  <rect x={-bs * 0.5} y={-bs * 0.5} width={bs} height={bs} rx={bs * 0.26} fill={C.accent} transform={`rotate(${shapeRot})`} />
                ) : i % 4 === 2 ? (
                  <polygon
                    points={`0,${-bs * 0.58} ${bs * 0.55},${bs * 0.44} ${-bs * 0.55},${bs * 0.44}`}
                    fill={C.accent} stroke={C.accent} strokeWidth={bs * 0.18} strokeLinejoin="round"
                    transform={`rotate(${shapeRot * 0.6})`}
                  />
                ) : (
                  <g transform={`rotate(${shapeRot})`}>
                    <rect x={-bs * 0.46} y={-bs * 0.46} width={bs * 0.92} height={bs * 0.92} rx={bs * 0.2} fill={C.accent} />
                    <rect x={-bs * 0.46} y={-bs * 0.46} width={bs * 0.92} height={bs * 0.92} rx={bs * 0.2} fill={C.accent} transform="rotate(45)" />
                  </g>
                )}
                <g transform={`translate(${-mini / 2}, ${-mini / 2}) scale(${mini / 100})`}>
                  <path d={C.markPath} fill="#0a0b10" fillRule="evenodd" />
                </g>
              </g>
            );
          })}
        </g>
      ) : null}
    </svg>

    {/* Exact pixel-centered mark */}
    <div style={{
      ...A,
      left: cx - markSize / 2,
      top: cy - markSize / 2,
      width: markSize,
      height: markSize,
      zIndex: 10,
    }}>
      {renderMark(markSize, C.markFill)}
    </div>
  </div>
);
}
