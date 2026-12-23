// size: 1920x1080 or 1080x1920
// Shape cuts: slow quiet opening on near-black with a backlit rim of the hero shape.
// Supports CONFIG.shape = 'circle' | 'triangle' | 'line'. Edit CONFIG only.

export default function Graphic({ time, frame, fps, width, height }) {
const CONFIG = {
  shape: 'circle', // 'circle' | 'triangle' | 'line'
  bg: '#050507',
  accent: '#2F6BFF', // subtle warm/cool rim tint derives neutrally; accent reserved for final wordmark dot
  rimColor: '#F3EAE4',
  rimHalo: '#C8B8B0',
  sparkColor: '#D66B5A',
  targetCx: 0.50,
  targetCy: 0.435, // matches shape-cut.tsx center
  targetRadius: 0.305, // fraction of min(W, H) in 16:9
  showStar: true,
  grain: 0.20,
  duration: 1.24,
};

const C = CONFIG;
const A = { position: 'absolute' };
const isPortrait = height > width;
const unit = Math.min(width, height);
const dur = Math.max(0.1, C.duration);
const u = Math.max(0, Math.min(1, time / dur));
const ease = 1 - Math.pow(1 - u, 2.4);
const fIdx = typeof frame === 'number' ? frame : Math.round(time * (fps || 25));

const cx = width * C.targetCx;
const cy = height * (isPortrait ? 0.44 : (C.targetCy - 0.03));
const r = unit * (isPortrait ? C.targetRadius * 1.15 : C.targetRadius * 1.12);

// Subtle breathing rise so opening is alive, never static
const breathY = (1 - ease) * unit * 0.012;
const shimmer = 0.92 + 0.08 * Math.sin(u * Math.PI * 2.2);
const grainX = ((fIdx * 37) % 19) - 9;
const grainY = ((fIdx * 53) % 19) - 9;

// Equilateral triangle, the same one that shape-cut.tsx locks its pictures to
const triR = unit * C.targetRadius * (isPortrait ? 1.12 : 1) * 1.12;
const triCy = height * (isPortrait ? 0.46 : C.targetCy);
const triTop = { x: cx, y: triCy - triR };
const triBL = { x: cx - triR * 0.866, y: triCy + triR * 0.5 };
const triBR = { x: cx + triR * 0.866, y: triCy + triR * 0.5 };

return (
  <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: C.bg }}>
    <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0 }}>
      <defs>
        <radialGradient id="topGlow" cx="50%" cy="50%" r="50%">
          <stop offset="0%" stopColor="#FFFFFF" stopOpacity={1.0 * shimmer} />
          <stop offset="28%" stopColor={C.rimColor} stopOpacity={0.86 * shimmer} />
          <stop offset="60%" stopColor={C.rimHalo} stopOpacity={0.34 * shimmer} />
          <stop offset="100%" stopColor={C.bg} stopOpacity={0} />
        </radialGradient>
        <radialGradient id="wideBloom" cx="50%" cy="50%" r="50%">
          <stop offset="0%" stopColor="#FFFBF7" stopOpacity={0.82 * shimmer} />
          <stop offset="32%" stopColor={C.rimColor} stopOpacity={0.42 * shimmer} />
          <stop offset="68%" stopColor={C.rimHalo} stopOpacity={0.14 * shimmer} />
          <stop offset="100%" stopColor={C.bg} stopOpacity={0} />
        </radialGradient>
        <linearGradient id="lineGlow" x1="0%" y1="0%" x2="100%" y2="0%">
          <stop offset="0%" stopColor={C.rimColor} stopOpacity={0} />
          <stop offset="28%" stopColor={C.rimHalo} stopOpacity={0.42 * shimmer} />
          <stop offset="50%" stopColor={C.rimColor} stopOpacity={0.98 * shimmer} />
          <stop offset="72%" stopColor={C.rimHalo} stopOpacity={0.42 * shimmer} />
          <stop offset="100%" stopColor={C.rimColor} stopOpacity={0} />
        </linearGradient>
        <filter id="softGlow" filterUnits="userSpaceOnUse" x={-200} y={-200} width={width + 400} height={height + 400}>
          <feGaussianBlur stdDeviation={Math.max(6, unit * 0.022)} />
        </filter>
        <filter id="tightGlow" filterUnits="userSpaceOnUse" x={-200} y={-200} width={width + 400} height={height + 400}>
          <feGaussianBlur stdDeviation={Math.max(2.5, unit * 0.006)} />
        </filter>
      </defs>

      {C.shape === 'circle' ? (
        <g transform={`translate(0 ${breathY.toFixed(2)})`}>
          {/* Soft atmospheric solar bloom perched at the top pole of the circle, spilling into upper frame */}
          <ellipse cx={cx} cy={cy - r * 1.02} rx={r * 1.18} ry={r * 0.72} fill="url(#wideBloom)" filter="url(#softGlow)" />
          <ellipse cx={cx} cy={cy - r * 1.00} rx={r * 0.62} ry={r * 0.34} fill="url(#topGlow)" filter="url(#softGlow)" />
          {/* Warm crimson-coral prominence wisps along the upper eclipse limb */}
          <path
            d={`M ${(cx - r * 0.66).toFixed(1)} ${(cy - r * 0.75).toFixed(1)} A ${r.toFixed(1)} ${r.toFixed(1)} 0 0 1 ${(cx + r * 0.66).toFixed(1)} ${(cy - r * 0.75).toFixed(1)}`}
            fill="none"
            stroke={C.sparkColor}
            style={{ strokeWidth: Math.max(3, unit * 0.006), strokeLinecap: 'round', opacity: 0.52 * shimmer }}
            filter="url(#tightGlow)"
          />
          {/* Razor-bright sunlit crest */}
          <path
            d={`M ${(cx - r * 0.42).toFixed(1)} ${(cy - r * 0.90).toFixed(1)} A ${r.toFixed(1)} ${r.toFixed(1)} 0 0 1 ${(cx + r * 0.42).toFixed(1)} ${(cy - r * 0.90).toFixed(1)}`}
            fill="none"
            stroke="#FFFBF7"
            style={{ strokeWidth: Math.max(6, unit * 0.018), strokeLinecap: 'round', opacity: 0.98 * shimmer }}
            filter="url(#tightGlow)"
          />
          {/* Matte dark foreground disc occluding the corona (no vector outline) */}
          <circle cx={cx} cy={cy + unit * 0.005} r={r * 0.992} fill={C.bg} />
        </g>
      ) : null}

      {C.shape === 'triangle' ? (
        <g transform={`translate(0 ${breathY.toFixed(2)})`}>
          <ellipse cx={triTop.x} cy={triTop.y + unit * 0.01} rx={r * 0.65} ry={r * 0.34} fill="url(#wideBloom)" />
          <ellipse cx={triTop.x} cy={triTop.y} rx={r * 0.30} ry={r * 0.16} fill="url(#topGlow)" filter="url(#softGlow)" />
          <polyline
            points={`${(triTop.x - r * 0.34).toFixed(1)},${(triTop.y + r * 0.59).toFixed(1)} ${triTop.x.toFixed(1)},${triTop.y.toFixed(1)} ${(triTop.x + r * 0.34).toFixed(1)},${(triTop.y + r * 0.59).toFixed(1)}`}
            fill="none"
            stroke={C.rimColor}
            style={{ strokeWidth: Math.max(3, unit * 0.009), strokeLinecap: 'round', strokeLinejoin: 'round', opacity: 0.9 * shimmer }}
            filter="url(#tightGlow)"
          />
          <polygon
            points={`${triTop.x.toFixed(1)},${(triTop.y + unit * 0.006).toFixed(1)} ${triBL.x.toFixed(1)},${triBL.y.toFixed(1)} ${triBR.x.toFixed(1)},${triBR.y.toFixed(1)}`}
            fill={C.bg}
            stroke={C.rimHalo}
            style={{ strokeWidth: 1.2, strokeOpacity: 0.12 }}
          />
        </g>
      ) : null}

      {C.shape === 'line' ? (
        <g transform={`translate(0 ${breathY.toFixed(2)})`}>
          <ellipse cx={cx} cy={cy} rx={width * 0.38} ry={unit * 0.12} fill="url(#wideBloom)" />
          <rect
            x={width * 0.12}
            y={cy - Math.max(2, unit * 0.004)}
            width={width * 0.76}
            height={Math.max(4, unit * 0.008)}
            fill="url(#lineGlow)"
            filter="url(#tightGlow)"
          />
          <rect
            x={width * 0.18}
            y={cy - 1.2}
            width={width * 0.64}
            height={2.4}
            fill="url(#lineGlow)"
          />
        </g>
      ) : null}

      {C.showStar ? (
        <circle
          cx={width * 0.875}
          cy={height * 0.485}
          r={Math.max(1.8, unit * 0.0028)}
          fill="#EAE8E4"
          style={{ opacity: 0.65 + 0.25 * Math.sin(u * Math.PI * 3) }}
        />
      ) : null}
    </svg>

    {/* Subtle animated 35mm film grain */}
    {C.grain > 0 ? (
      <div style={{
        ...A,
        inset: -24,
        opacity: C.grain,
        mixBlendMode: 'overlay',
        pointerEvents: 'none',
        transform: `translate(${grainX}px, ${grainY}px)`,
        backgroundImage: 'radial-gradient(rgba(255,255,255,0.65) 0.8px, transparent 0.8px), radial-gradient(rgba(0,0,0,0.55) 0.8px, transparent 0.8px)',
        backgroundSize: '5px 5px',
        backgroundPosition: '0 0, 2.5px 2.5px',
      }} />
    ) : null}
  </div>
);
}
