// size: 1920x1080 or 1080x1920
// Shape cuts: mid-film visual breather. Holds a rich macro texture (e.g. bubbles/cells),
// fades the previous line out, and smoothly darkens the periphery until one single centered
// shape remains glowing in the dark before snapping back into the fast cuts.
// Assets: photo or video bound as assets.media. Edit CONFIG only.

export default function Graphic({ time, frame, fps, width, height, assets }) {
const CONFIG = {
  shape: 'circle', // 'circle' | 'triangle' | 'line'
  focusX: 0.50,
  focusY: 0.50,
  radius: 0.24, // radius of the single central bubble/feature as fraction of source height
  targetCx: 0.50,
  targetCy: 0.435,
  targetRadius: 0.24, // narrows slightly tighter to isolate one hero shape
  ground: '#060608',
  grade: 'grayscale(1) brightness(0.60) contrast(1.46)',
  grain: 0.22,
  exitText: 'frame by frame.', // previous arc line that fades out gently during first 0.5s
  exitTextColor: '#ECEAE2',
  exitTextFadeEnd: 0.48,
  irisStart: 0.28,
  irisEnd: 1.62,
  fontFamily: '"EB Garamond", serif',
  duration: 2.04,
};

const C = CONFIG;
const A = { position: 'absolute' };
const isPortrait = height > width;
const unit = Math.min(width, height);
const dur = Math.max(0.2, C.duration);
const u = Math.max(0, Math.min(1, time / dur));
const fIdx = typeof frame === 'number' ? frame : Math.round(time * (fps || 25));

const cx = width * C.targetCx;
const cy = height * (isPortrait ? 0.46 : C.targetCy);
const targetR = unit * (isPortrait ? C.targetRadius * 1.12 : C.targetRadius);
const outerArcR = unit * (isPortrait ? 0.34 : 0.305);

// Smooth cubic in-out iris darkening from full texture to single isolated center shape
const irisU = Math.max(0, Math.min(1, (time - C.irisStart) / Math.max(0.1, C.irisEnd - C.irisStart)));
const irisEase = irisU < 0.5 ? 4 * irisU * irisU * irisU : 1 - Math.pow(-2 * irisU + 2, 3) / 2;

// Gentle documentary push-in anchored on the center shape
const zoomScale = 1.0 + 0.14 * (1 - Math.pow(1 - u, 2));

const media = assets && assets.media;
const safeW = Math.max(1, (media && media.width) || 1920);
const safeH = Math.max(1, (media && media.height) || 1080);
const safeR = Math.max(0.05, Math.min(0.95, C.radius || 0.24));
const scale = targetR / (safeR * safeH);
const renderW = safeW * scale;
const renderH = safeH * scale;
const left = cx - C.focusX * renderW;
const top = cy - C.focusY * renderH;

// Darkening radial iris stops contract as irisEase -> 1
const clearStopPx = targetR * (2.3 - 1.55 * irisEase);
const darkStopPx = targetR * (3.8 - 2.55 * irisEase);
const outerAlpha = 0.32 + 0.66 * irisEase;

// Exit text fade (exact same fixed arc geometry as shape-cut.tsx so text never jumps on cut)
const textAlpha = C.exitText
  ? Math.max(0, Math.min(1, 1 - time / Math.max(0.08, C.exitTextFadeEnd)))
  : 0;
const refFontSize = unit * (isPortrait ? 0.095 : 0.085);
const exitLen = (C.exitText || '').length;
const maxChars = isPortrait ? 18 : 24;
const fitFactor = exitLen > maxChars ? Math.max(0.72, maxChars / exitLen) : 1;
const gapBelowCircle = height * 0.04;
const arcBaselineY = cy + outerArcR + gapBelowCircle + refFontSize * 0.78;
const arcR = outerArcR * (isPortrait ? 2.8 : 3.0);
const arcCy = arcBaselineY - arcR;
const arcSpanX = Math.min(arcR * 0.88, width * 0.45);
const arcDy = Math.sqrt(Math.max(1, arcR * arcR - arcSpanX * arcSpanX));
const arcPathD = `M ${(cx - arcSpanX).toFixed(2)} ${(arcCy + arcDy).toFixed(2)} A ${arcR.toFixed(2)} ${arcR.toFixed(2)} 0 0 0 ${(cx + arcSpanX).toFixed(2)} ${(arcCy + arcDy).toFixed(2)}`;
const arcLen = 2 * arcR * Math.asin(Math.min(0.99, arcSpanX / Math.max(1, arcR)));
const arcMaxFs = exitLen > 0 ? (arcLen * 0.86) / (exitLen * 0.48) : refFontSize;
const rawFontSize = refFontSize * fitFactor;
const fontSize = Math.round((C.shape === 'circle' ? Math.min(rawFontSize, arcMaxFs) : rawFontSize) * 10) / 10;

const grainX = ((fIdx * 43) % 23) - 11;
const grainY = ((fIdx * 59) % 23) - 11;

return (
  <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: C.ground }}>
    {media ? (
      <div style={{
        ...A,
        left,
        top,
        width: renderW,
        height: renderH,
        transformOrigin: `${(C.focusX * 100).toFixed(3)}% ${(C.focusY * 100).toFixed(3)}%`,
        transform: `scale(${zoomScale.toFixed(4)})`,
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
      /* Procedural monochrome bubble cluster stand-in */
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0 }}>
        <g transform={`translate(${cx} ${cy}) scale(${zoomScale.toFixed(4)}) translate(${-cx} ${-cy})`}>
          {[
            [0, 0, targetR * 0.85, 0.9],
            [-targetR * 1.45, -targetR * 0.5, targetR * 0.68, 0.55],
            [targetR * 1.5, -targetR * 0.3, targetR * 0.72, 0.55],
            [-targetR * 1.1, targetR * 1.1, targetR * 0.62, 0.5],
            [targetR * 1.15, targetR * 1.05, targetR * 0.75, 0.5],
            [0, -targetR * 1.55, targetR * 0.58, 0.45],
            [-targetR * 2.4, targetR * 0.4, targetR * 0.8, 0.4],
            [targetR * 2.45, -targetR * 0.9, targetR * 0.76, 0.4],
          ].map(([dx, dy, br, op], i) => C.shape === 'triangle' ? (
            <polygon
              key={`b-${i}`}
              points={`${cx + dx},${cy + dy - br * 1.12} ${cx + dx - br * 0.97},${cy + dy + br * 0.56} ${cx + dx + br * 0.97},${cy + dy + br * 0.56}`}
              fill="rgba(220,224,230,0.08)"
              stroke="rgba(235,238,242,0.72)"
              style={{ strokeWidth: Math.max(3, unit * 0.008), opacity: op }}
            />
          ) : (
            <circle
              key={`b-${i}`}
              cx={cx + dx}
              cy={cy + dy}
              r={br}
              fill="rgba(220,224,230,0.08)"
              stroke="rgba(235,238,242,0.72)"
              style={{ strokeWidth: Math.max(3, unit * 0.008), opacity: op }}
            />
          ))}
        </g>
      </svg>
    )}

    {/* Contracting soft iris darkening periphery until one central shape remains */}
    {C.shape === 'line' ? (
      <div style={{
        ...A,
        inset: 0,
        pointerEvents: 'none',
        background: `linear-gradient(180deg, rgba(6,6,8,${outerAlpha.toFixed(3)}) 0%, rgba(6,6,8,${outerAlpha.toFixed(3)}) ${(46 - 24 * (1 - irisEase)).toFixed(1)}%, rgba(6,6,8,0) 46%, rgba(6,6,8,0) 54%, rgba(6,6,8,${outerAlpha.toFixed(3)}) ${(54 + 24 * (1 - irisEase)).toFixed(1)}%, rgba(6,6,8,${outerAlpha.toFixed(3)}) 100%)`,
      }} />
    ) : (
      <div style={{
        ...A,
        inset: 0,
        pointerEvents: 'none',
        background: `radial-gradient(circle at ${cx.toFixed(1)}px ${cy.toFixed(1)}px, rgba(6,6,8,0) ${clearStopPx.toFixed(1)}px, rgba(6,6,8,${(outerAlpha * 0.72).toFixed(3)}) ${((clearStopPx + darkStopPx) * 0.5).toFixed(1)}px, rgba(6,6,8,${outerAlpha.toFixed(3)}) ${darkStopPx.toFixed(1)}px)`,
      }} />
    )}

    {/* Film grain */}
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

    {/* Fading previous arc text */}
    {textAlpha > 0.01 ? (
      C.shape === 'circle' ? (
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0, opacity: textAlpha }}>
          <defs>
            <path id="breatherExitArc" d={arcPathD} />
          </defs>
          <text
            fill={C.exitTextColor}
            style={{
              fontFamily: C.fontFamily,
              fontSize,
              fontWeight: 500,
              letterSpacing: '-0.01em',
              textAnchor: 'middle',
              filter: 'drop-shadow(0 2px 12px rgba(0,0,0,0.6))',
            }}
          >
            <textPath href="#breatherExitArc" startOffset="50%">
              {C.exitText}
            </textPath>
          </text>
        </svg>
      ) : (
        <div style={{
          ...A,
          left: width * 0.08,
          right: width * 0.08,
          top: cy + outerArcR * (C.shape === 'triangle' ? 0.56 : 0.25) + gapBelowCircle + refFontSize * 0.78 - fontSize * 0.6,
          textAlign: 'center',
          fontFamily: C.fontFamily,
          fontSize,
          fontWeight: 500,
          letterSpacing: '-0.01em',
          lineHeight: 1.1,
          color: C.exitTextColor,
          opacity: textAlpha,
          textShadow: '0 2px 12px rgba(0,0,0,0.6)',
        }}>
          {C.exitText}
        </div>
      )
    ) : null}
  </div>
);
}
