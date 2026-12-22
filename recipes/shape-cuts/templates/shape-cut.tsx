// size: 1920x1080 or 1080x1920
// Shape cuts: aligns any stock photo or video so its round/triangular/linear subject matches
// the exact locked center (targetCx, targetCy) and targetRadius within 1% of the frame.
// Renders soft vignette, animated film grain, and editorial serif text hugging beneath the shape.
// Assets: photo or video bound as assets.media. Draws a clean stand-in when omitted.
// Edit CONFIG only.

export default function Graphic({ time, frame, fps, width, height, assets }) {
const CONFIG = {
  shape: 'circle', // 'circle' | 'triangle' | 'line'
  // Source subject measurements (0..1 in source photo/video coordinates):
  focusX: 0.50, // horizontal center of the subject in source media (0..1)
  focusY: 0.50, // vertical center of the subject in source media (0..1)
  radius: 0.30, // subject radius as a fraction of source media height (0..1)
  // Locked target geometry on canvas:
  targetCx: 0.50,
  targetCy: 0.435, // 16:9 default; portrait uses 0.46 automatically
  targetRadius: 0.305, // fraction of min(W, H) in 16:9
  // Visual finish:
  ground: '#121214', // sampled backdrop color behind the photo (fills softly if scaled photo has narrow margins)
  grade: 'contrast(1.06) saturate(1.04)', // optional CSS filter
  vignette: 0.44, // 0..1 soft dark radial corner vignette
  grain: 0.16, // 0..1 animated film grain
  motion: 'push', // 'push' | 'pull' | 'drift-cw' | 'drift-ccw' | 'still'
  motionAmount: 0.022, // subtle scale drift (kept small so radius stays within 1% tolerance)
  // Editorial serif text hugging cleanly outside & beneath the shape:
  text: 'Edits take hours.', // empty string '' for text-free opening cuts
  textColor: '#ECEAE2', // '#1B1917' on light grounds, '#ECEAE2' on dark grounds
  textScale: 1.0, // 1.0 for phrases, ~1.20 for short beat-swap words
  textShadow: '', // optional override; auto-subtle for contrast
  fontFamily: '"EB Garamond", serif',
  accent: '#2F6BFF', // used only for stand-in when media is omitted
  duration: 0.52,
};

const C = CONFIG;
const A = { position: 'absolute' };
const isPortrait = height > width;
const unit = Math.min(width, height);
const dur = Math.max(0.04, C.duration);
const u = Math.max(0, Math.min(1, time / dur));
const easeOut = 1 - Math.pow(1 - u, 2.4);
const fIdx = typeof frame === 'number' ? frame : Math.round(time * (fps || 25));

const cx = width * C.targetCx;
const cy = height * (isPortrait ? 0.46 : C.targetCy);
const targetR = unit * (isPortrait ? C.targetRadius * 1.12 : C.targetRadius);

// Alignment helper: computes exact CSS box so (focusX, focusY, radius) in source media
// lands pixel-accurately on (cx, cy, targetR) on canvas without stretching.
const alignSubjectToTarget = (imgW, imgH, fx, fy, srcRadiusH, tCx, tCy, tR) => {
  const safeW = Math.max(1, imgW || 1920);
  const safeH = Math.max(1, imgH || 1080);
  const safeR = Math.max(0.05, Math.min(0.95, srcRadiusH || 0.30));
  const scale = tR / (safeR * safeH);
  const renderW = safeW * scale;
  const renderH = safeH * scale;
  const left = tCx - fx * renderW;
  const top = tCy - fy * renderH;
  const coversAllEdges = left <= 2 && top <= 2 && left + renderW >= width - 2 && top + renderH >= height - 2;
  return { left, top, renderW, renderH, scale, coversAllEdges };
};

const media = assets && assets.media;
const geom = media
  ? alignSubjectToTarget(media.width, media.height, C.focusX, C.focusY, C.radius, cx, cy, targetR)
  : null;

// Subtle continuous motion anchored strictly on (focusX, focusY) so subject center never drifts
const amt = Math.max(0, Math.min(0.04, C.motionAmount));
let animScale = 1;
let animRot = 0;
if (C.motion === 'push') animScale = 1 + amt * easeOut;
else if (C.motion === 'pull') animScale = 1 + amt * (1 - easeOut);
else if (C.motion === 'drift-cw') { animScale = 1 + amt * 0.6 * easeOut; animRot = 1.6 * easeOut; }
else if (C.motion === 'drift-ccw') { animScale = 1 + amt * 0.6 * easeOut; animRot = -1.6 * easeOut; }

// Soft edge feather mask when a scaled-down photo does not reach all four canvas edges
// 49% semi-axes guarantee opacity hits 0 strictly inside all four borders (zero rectangular seams)
const needsFeather = geom && !geom.coversAllEdges;
const featherMask = needsFeather
  ? 'radial-gradient(ellipse 49% 49% at 50% 50%, #000000 54%, rgba(0,0,0,0.72) 74%, rgba(0,0,0,0) 99%)'
  : undefined;

// Fixed gentle circular arc fully outside the circle (~4% of frame height below bottom edge),
// locked in the exact same vertical position across every shot regardless of textScale or length.
const refFontSize = unit * (isPortrait ? 0.095 : 0.085);
const baseFontSize = refFontSize * (C.textScale || 1.0);
const textLen = (C.text || '').length;
const maxChars = isPortrait ? 18 : 24;
const fitFactor = textLen > maxChars ? Math.max(0.72, maxChars / textLen) : 1;
const gapBelowCircle = height * 0.04;
const arcBaselineY = cy + targetR + gapBelowCircle + refFontSize * 0.78;
const arcR = targetR * (isPortrait ? 2.8 : 3.0);
const arcCy = arcBaselineY - arcR;
const arcSpanX = Math.min(arcR * 0.88, width * 0.45);
const arcDy = Math.sqrt(Math.max(1, arcR * arcR - arcSpanX * arcSpanX));
const arcStartX = cx - arcSpanX;
const arcStartY = arcCy + arcDy;
const arcEndX = cx + arcSpanX;
const arcEndY = arcCy + arcDy;
const arcPathD = `M ${arcStartX.toFixed(2)} ${arcStartY.toFixed(2)} A ${arcR.toFixed(2)} ${arcR.toFixed(2)} 0 0 0 ${arcEndX.toFixed(2)} ${arcEndY.toFixed(2)}`;
const arcLen = 2 * arcR * Math.asin(Math.min(0.99, arcSpanX / Math.max(1, arcR)));
const arcMaxFs = textLen > 0 ? (arcLen * 0.86) / (textLen * 0.48) : baseFontSize;
const rawFontSize = baseFontSize * fitFactor;
const fontSize = Math.round((C.shape === 'circle' ? Math.min(rawFontSize, arcMaxFs) : rawFontSize) * 10) / 10;

// Straight baseline y for triangle and line modes (same fixed clearance outside the shape)
const straightTextY = C.shape === 'triangle'
  ? cy + targetR * 0.56 + gapBelowCircle + refFontSize * 0.78
  : cy + targetR * 0.25 + gapBelowCircle + refFontSize * 0.78;

// Auto subtle contrast shadow
const isLightInk = C.textColor && (C.textColor.toLowerCase().startsWith('#e') || C.textColor.toLowerCase().startsWith('#f') || C.textColor.toLowerCase().startsWith('#d'));
const computedShadow = C.textShadow || (isLightInk ? '0 3px 16px rgba(0,0,0,0.68)' : '0 1px 10px rgba(255,250,242,0.52)');

const grainX = ((fIdx * 41) % 21) - 10;
const grainY = ((fIdx * 67) % 21) - 10;

return (
  <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: C.ground }}>
    {media && geom ? (
      <div style={{
        ...A,
        left: geom.left,
        top: geom.top,
        width: geom.renderW,
        height: geom.renderH,
        transformOrigin: `${(C.focusX * 100).toFixed(3)}% ${(C.focusY * 100).toFixed(3)}%`,
        transform: `scale(${animScale.toFixed(4)}) rotate(${animRot.toFixed(3)}deg)`,
        WebkitMaskImage: featherMask,
        maskImage: featherMask,
      }}>
        <img
          src={media.url}
          style={{
            display: 'block',
            width: '100%',
            height: '100%',
            objectFit: 'fill',
            filter: C.grade || 'none',
          }}
        />
      </div>
    ) : (
      /* Clean editorial stand-in when assets.media is omitted during template check */
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0 }}>
        <defs>
          <radialGradient id="standInGrad" cx="42%" cy="38%" r="60%">
            <stop offset="0%" stopColor={`color-mix(in srgb, ${C.accent} 45%, #f5efe6)`} />
            <stop offset="68%" stopColor={C.accent} />
            <stop offset="100%" stopColor={`color-mix(in srgb, ${C.accent} 40%, #0d0e10)`} />
          </radialGradient>
        </defs>
        {C.shape === 'circle' ? (
          <circle cx={cx} cy={cy} r={targetR * animScale} fill="url(#standInGrad)" />
        ) : null}
        {C.shape === 'triangle' ? (
          <polygon
            points={`${cx},${cy - targetR * 1.12 * animScale} ${cx - targetR * 0.97 * animScale},${cy + targetR * 0.56 * animScale} ${cx + targetR * 0.97 * animScale},${cy + targetR * 0.56 * animScale}`}
            fill="url(#standInGrad)"
          />
        ) : null}
        {C.shape === 'line' ? (
          <rect
            x={cx - targetR * 1.45 * animScale}
            y={cy - targetR * 0.16}
            width={targetR * 2.9 * animScale}
            height={targetR * 0.32}
            rx={targetR * 0.16}
            fill="url(#standInGrad)"
          />
        ) : null}
      </svg>
    )}

    {/* Soft editorial radial vignette matching corner darkening */}
    {C.vignette > 0 ? (
      <div style={{
        ...A,
        inset: 0,
        pointerEvents: 'none',
        background: `radial-gradient(ellipse 74% 72% at ${(C.targetCx * 100).toFixed(1)}% ${((isPortrait ? 0.46 : C.targetCy) * 100).toFixed(1)}%, rgba(0,0,0,0) 42%, rgba(0,0,0,${(C.vignette * 0.42).toFixed(3)}) 78%, rgba(0,0,0,${(C.vignette * 0.88).toFixed(3)}) 100%)`,
      }} />
    ) : null}

    {/* Organic animated 35mm film grain */}
    {C.grain > 0 ? (
      <div style={{
        ...A,
        inset: -24,
        opacity: C.grain,
        mixBlendMode: 'overlay',
        pointerEvents: 'none',
        transform: `translate(${grainX}px, ${grainY}px)`,
        backgroundImage: 'radial-gradient(rgba(255,255,255,0.6) 0.85px, transparent 0.85px), radial-gradient(rgba(0,0,0,0.5) 0.85px, transparent 0.85px)',
        backgroundSize: '4.5px 4.5px',
        backgroundPosition: '0 0, 2.25px 2.25px',
      }} />
    ) : null}

    {/* Editorial serif caption sitting on arc (circle) or straight baseline (triangle / line) */}
    {C.text ? (
      C.shape === 'circle' ? (
        <svg
          width={width}
          height={height}
          viewBox={`0 0 ${width} ${height}`}
          style={{ ...A, inset: 0, overflow: 'visible', pointerEvents: 'none' }}
        >
          <defs>
            <path id="shapeTextArc" d={arcPathD} />
          </defs>
          <text
            fill={C.textColor}
            style={{
              fontFamily: C.fontFamily,
              fontSize,
              fontWeight: 500,
              letterSpacing: '-0.01em',
              textAnchor: 'middle',
              filter: `drop-shadow(${computedShadow})`,
            }}
          >
            <textPath href="#shapeTextArc" startOffset="50%">
              {C.text}
            </textPath>
          </text>
        </svg>
      ) : (
        <div style={{
          ...A,
          left: width * 0.08,
          right: width * 0.08,
          top: straightTextY - fontSize * 0.6,
          textAlign: 'center',
          fontFamily: C.fontFamily,
          fontSize,
          fontWeight: 500,
          letterSpacing: '-0.01em',
          color: C.textColor,
          textShadow: computedShadow,
          lineHeight: 1.1,
        }}>
          {C.text}
        </div>
      )
    ) : null}
  </div>
);
}
