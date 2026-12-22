// size: 1920x1080 or 1080x1920
// Centered mark: real stock photo or stock video staged and graded around a pixel-exact centered mark.
// Modes: device-back, lens-iris, textured-badge, hands-device, aerial-framed, duotone-landscape, dither-sky, clouds-blue.
// Assets: photo (or video) bound as assets.media. Draws a clean stand-in when omitted.
// Edit CONFIG only. focusX / focusY (0..1) pick the point in the photo placed behind the mark; zoom scales around it.

export default function Graphic({ time, width, height, assets }) {
const CONFIG = {
  mode: 'duotone-landscape', // 'device-back' | 'lens-iris' | 'textured-badge' | 'hands-device' | 'aerial-framed' | 'duotone-landscape' | 'dither-sky' | 'clouds-blue' | 'clouds-accent'
  bg: '', // optional override; defaults to neutral/accent-derived shade per mode
  accent: '#0F52C7',
  badgeColor: '#ff2d55',
  tintColor: '#d6dc63',
  markFill: '#ffffff',
  markPath: 'M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z',
  focusX: 0.5, // 0..1 horizontal point in the photo placed behind the mark
  focusY: 0.5, // 0..1 vertical point in the photo placed behind the mark
  zoom: 1.0, // scale multiplier around (focusX, focusY); 1.0 = normal object-fit: cover
  duration: 0.4,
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
const rgba = (hex, a) => {
  const [r, g, b] = hexToRgb(hex);
  return `rgba(${r},${g},${b},${a})`;
};
const isCloudsMode = C.mode === 'clouds-blue' || C.mode === 'clouds-accent';
const rootBg = C.bg || mixHex(C.accent, '#000000', 0.25);
const cx = width / 2;
const cy = height / 2;
const unit = Math.min(width, height);
const markSize = Math.round((unit * 0.118) / 2) * 2;
const dur = Math.max(0.05, C.duration);
const u = Math.max(0, Math.min(1, time / dur));
const easeOut = 1 - Math.pow(1 - u, 3);
const media = assets && assets.media;

const fx = Math.max(0, Math.min(1, typeof C.focusX === 'number' ? C.focusX : 0.5));
const fy = Math.max(0, Math.min(1, typeof C.focusY === 'number' ? C.focusY : 0.5));
const baseZoom = Math.max(0.5, typeof C.zoom === 'number' ? C.zoom : 1.0);

// Maps normalized photo point (fx, fy) behind the container center while preserving object-fit: cover and preventing blank edges.
const photoStyle = (animScale = 1, rotateDeg = 0, filter = '') => {
  const z = baseZoom * animScale;
  const maxTx = Math.max(0, (z - 1) * fx);
  const minTx = -Math.max(0, (z - 1) * (1 - fx));
  const tx = Math.max(minTx, Math.min(maxTx, 0.5 - fx));
  const maxTy = Math.max(0, (z - 1) * fy);
  const minTy = -Math.max(0, (z - 1) * (1 - fy));
  const ty = Math.max(minTy, Math.min(maxTy, 0.5 - fy));
  const rotPart = rotateDeg ? ` rotate(${rotateDeg.toFixed(3)}deg)` : '';
  return {
    ...A,
    inset: 0,
    width: '100%',
    height: '100%',
    objectFit: 'cover',
    objectPosition: `${(fx * 100).toFixed(2)}% ${(fy * 100).toFixed(2)}%`,
    transformOrigin: `${(fx * 100).toFixed(2)}% ${(fy * 100).toFixed(2)}%`,
    transform: `translate(${(tx * 100).toFixed(3)}%, ${(ty * 100).toFixed(3)}%) scale(${z.toFixed(4)})${rotPart}`,
    ...(filter ? { filter } : {}),
  };
};

const renderMark = (size, fill) => (
  <svg width={size} height={size} viewBox="0 0 100 100" style={{ display: 'block' }}>
    <path d={C.markPath} fill={fill} fillRule="evenodd" />
  </svg>
);

// Fast crisp CSS micro-dither layer (avoids 8-bit gradient banding and renders 10x faster than feTurbulence)
const grainLayer = (opacity) => (
  <div style={{
    ...A, inset: 0, opacity, pointerEvents: 'none', mixBlendMode: 'overlay',
    backgroundImage: 'radial-gradient(rgba(255,255,255,0.55) 0.9px, transparent 0.9px), radial-gradient(rgba(0,0,0,0.45) 0.9px, transparent 0.9px)',
    backgroundSize: '4px 4px',
    backgroundPosition: '0 0, 2px 2px',
  }} />
);

return (
  <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: rootBg }}>
    {C.mode === 'device-back' ? (
      <div style={{ ...A, inset: 0, background: C.bg || '#fdfdfd' }}>
        <div style={{
          ...A,
          left: cx - unit * 0.26,
          top: cy - unit * 0.48,
          width: unit * 0.52,
          height: unit * 0.96,
          borderRadius: Math.round(unit * 0.078),
          overflow: 'hidden',
          background: 'linear-gradient(160deg, #eef4f9, #d5e2ee)',
          boxShadow: '0 24px 64px rgba(15,23,42,0.14), inset 0 0 0 2px rgba(190,206,222,0.85)',
          transform: `scale(${0.97 + 0.04 * easeOut})`,
        }}>
          {media ? (
            <div style={{ ...A, inset: 0 }}>
              <img src={media.url} style={photoStyle(1, 0, 'saturate(0.35) brightness(1.05) contrast(1.04)')} />
              <div style={{ ...A, inset: 0, background: 'linear-gradient(155deg, rgba(226,240,252,0.18), rgba(198,220,240,0.30))' }} />
            </div>
          ) : null}
        </div>
      </div>
    ) : null}

    {C.mode === 'lens-iris' ? (
      <div style={{ ...A, inset: 0, background: '#030303' }}>
        {media ? (
          <img src={media.url} style={photoStyle(1.08 + u * 0.06, u * 10, 'saturate(0.08) contrast(1.32) brightness(0.68)')} />
        ) : null}
        {/* Sculpted dark metallic aperture blades + deep radial vignette */}
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0 }}>
          <defs>
            <radialGradient id="irisVig" cx="50%" cy="50%" r="54%">
              <stop offset="0%" stopColor="#000000" stopOpacity="0.95" />
              <stop offset="18%" stopColor="#050608" stopOpacity="0.55" />
              <stop offset="52%" stopColor="#0a0c10" stopOpacity="0.28" />
              <stop offset="80%" stopColor="#020203" stopOpacity="0.92" />
              <stop offset="100%" stopColor="#000000" stopOpacity="1" />
            </radialGradient>
            <linearGradient id="bladeGrad" x1="0" y1="0" x2="1" y2="1">
              <stop offset="0%" stopColor="#26282e" stopOpacity="0.72" />
              <stop offset="100%" stopColor="#090a0d" stopOpacity="0.94" />
            </linearGradient>
          </defs>
          <g transform={`rotate(${u * 18} ${cx} ${cy})`}>
            {[0,1,2,3,4,5,6].map((i) => {
              const deg = i * (360 / 7);
              const rIn = markSize * 0.92;
              const rOut = unit * 0.62;
              return (
                <polygon
                  key={`bl-${i}`}
                  points={`${cx - rIn * 0.45},${cy - rIn} ${cx + rOut * 0.55},${cy - rOut} ${cx + rOut},${cy - rIn * 0.15} ${cx + rIn * 0.85},${cy - rIn * 0.35}`}
                  fill="url(#bladeGrad)"
                  stroke="rgba(255,255,255,0.09)"
                  strokeWidth={2}
                  transform={`rotate(${deg} ${cx} ${cy})`}
                />
              );
            })}
          </g>
          <circle cx={cx} cy={cy} r={unit * 0.56} fill="none" stroke="rgba(255,255,255,0.12)" strokeWidth={3} />
          <rect width={width} height={height} fill="url(#irisVig)" />
        </svg>
      </div>
    ) : null}

    {C.mode === 'textured-badge' ? (
      <div style={{ ...A, inset: 0, background: '#0e0e10' }}>
        {media ? (
          <img src={media.url} style={photoStyle(1.38 + u * 0.05, -16, 'saturate(0.15) brightness(0.55) contrast(1.25)')} />
        ) : (
          <div style={{ ...A, inset: 0, background: 'repeating-linear-gradient(-32deg, #15161a 0px, #15161a 6px, #0d0e11 6px, #0d0e11 14px)' }} />
        )}
        <div style={{
          ...A, inset: 0,
          background: 'linear-gradient(128deg, rgba(255,255,255,0.14) 0%, rgba(0,0,0,0.45) 48%, rgba(255,255,255,0.08) 100%)',
        }} />
        {/* Glossy accent circle behind exact centered mark */}
        <div style={{
          ...A,
          left: cx - markSize * 0.88,
          top: cy - markSize * 0.88,
          width: markSize * 1.76,
          height: markSize * 1.76,
          borderRadius: '50%',
          background: `radial-gradient(circle at 35% 30%, ${mixHex(C.badgeColor, '#ffffff', 0.82)}, ${C.badgeColor} 70%, ${mixHex(C.badgeColor, '#000000', 0.83)} 100%)`,
          boxShadow: `0 18px 48px ${rgba(C.badgeColor, 0.42)}`,
        }} />
      </div>
    ) : null}

    {C.mode === 'hands-device' ? (
      <div style={{ ...A, inset: 0, background: C.bg || '#f5f4f7' }}>
        {media ? (
          <img src={media.url} style={photoStyle(1.0 + 0.03 * easeOut, 0, 'contrast(1.04) saturate(1.06)')} />
        ) : (
          <div style={{
            ...A,
            left: cx - unit * 0.34,
            top: cy - unit * 0.23,
            width: unit * 0.68,
            height: unit * 0.46,
            borderRadius: Math.round(unit * 0.028),
            background: `linear-gradient(155deg, ${mixHex(C.tintColor, '#ffffff', 0.86)} 0%, ${C.tintColor} 58%, ${mixHex(C.tintColor, '#000000', 0.90)} 100%)`,
            boxShadow: '0 20px 48px rgba(15,23,42,0.16), inset 0 2px 2px rgba(255,255,255,0.45)',
            transform: `translateY(${(1 - easeOut) * unit * 0.03}px) scale(${0.98 + 0.02 * easeOut})`,
          }} />
        )}
      </div>
    ) : null}

    {C.mode === 'aerial-framed' ? (
      <div style={{ ...A, inset: 0, background: 'radial-gradient(circle at 50% 50%, #3b4b28 0%, #232b19 65%, #161b10 100%)' }}>
        {media ? (
          <img src={media.url} style={photoStyle(1.14 - u * 0.08, 0, 'saturate(1.08) contrast(1.08) brightness(0.84)')} />
        ) : null}
        {/* Architectural pale stone side framing rails */}
        <div style={{ ...A, left: width * 0.09, top: 0, bottom: 0, width: width * 0.036, background: 'rgba(232,232,226,0.88)' }} />
        <div style={{ ...A, right: width * 0.09, top: 0, bottom: 0, width: width * 0.036, background: 'rgba(232,232,226,0.88)' }} />
        <div style={{ ...A, inset: 0, background: 'radial-gradient(circle at 50% 50%, rgba(0,0,0,0.08) 0%, rgba(0,0,0,0.34) 100%)' }} />
      </div>
    ) : null}

    {C.mode === 'duotone-landscape' ? (
      <div style={{ ...A, inset: 0, background: `linear-gradient(180deg, ${mixHex(C.accent, '#000000', 0.22)} 0%, ${mixHex(C.accent, '#000000', 0.55)} 55%, ${mixHex(C.accent, '#000000', 0.24)} 100%)` }}>
        {media ? (
          <div style={{ ...A, inset: 0 }}>
            <img src={media.url} style={photoStyle(1.02 + u * 0.06, 0, 'grayscale(1) contrast(1.38) brightness(0.95)')} />
            {/* Brand-accent duotone color mapping via blend modes */}
            <div style={{ ...A, inset: 0, background: C.accent, mixBlendMode: 'color', opacity: 0.96 }} />
            <div style={{ ...A, inset: 0, background: `linear-gradient(180deg, ${rgba(mixHex(C.accent, '#000000', 0.34), 0.42)}, ${rgba(C.accent, 0.28)})`, mixBlendMode: 'multiply' }} />
            <div style={{ ...A, inset: 0, background: mixHex(C.accent, '#ffffff', 0.50), mixBlendMode: 'screen', opacity: 0.14 }} />
          </div>
        ) : null}
        {grainLayer(0.24)}
      </div>
    ) : null}

    {C.mode === 'dither-sky' ? (
      <div style={{ ...A, inset: 0 }}>
        <div style={{
          ...A, inset: -40,
          background: `linear-gradient(180deg, ${mixHex(C.accent, '#000000', 0.16)} 0%, ${mixHex(C.accent, '#000000', 0.54)} 28%, ${C.accent} 58%, ${mixHex(C.accent, '#ffffff', 0.55)} 80%, ${mixHex(C.accent, '#ffffff', 0.08)} 96%, #ffffff 100%)`,
          transform: `translateY(${(u - 0.5) * 32}px)`,
        }} />
        {/* Fine dither grain to prevent 8-bit banding and give crisp print/sky texture */}
        {grainLayer(0.28)}
      </div>
    ) : null}

    {isCloudsMode ? (
      <div style={{ ...A, inset: 0, background: `radial-gradient(ellipse at 50% 42%, rgba(255,255,255,0.42) 0%, ${C.accent} 68%, ${mixHex(C.accent, '#000000', 0.72)} 100%)` }}>
        {media ? (
          <div style={{ ...A, inset: 0 }}>
            <img src={media.url} style={photoStyle(1.04 + u * 0.06, 0, 'grayscale(1) contrast(1.32) brightness(0.94)')} />
            <div style={{ ...A, inset: 0, background: C.accent, mixBlendMode: 'color', opacity: 0.92 }} />
            <div style={{ ...A, inset: 0, background: rgba(mixHex(C.accent, '#000000', 0.80), 0.22), mixBlendMode: 'multiply' }} />
          </div>
        ) : null}
        {grainLayer(0.14)}
      </div>
    ) : null}

    {/* Exact pixel-centered mark */}
    <div style={{
      ...A,
      left: cx - markSize / 2,
      top: cy - markSize / 2,
      width: markSize,
      height: markSize,
      zIndex: 10,
      filter: (C.mode === 'duotone-landscape' || isCloudsMode || C.mode === 'aerial-framed')
        ? 'drop-shadow(0 0 14px rgba(0,0,0,0.42))'
        : 'none',
    }}>
      {renderMark(markSize, C.markFill)}
    </div>
  </div>
);
}
