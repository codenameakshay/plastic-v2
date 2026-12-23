// size: 1920x1080 or 1080x1920
// Living Catalogue — Scene 06: Tiny centered CONFIG.mark emits a sweeping triangular beam of warm daylight
// (flipping ground to primary), then flips back to paper casting a deep shadow beam with '&' inside the mark,
// before wiping cleanly upward into sunlight.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, width, height, fps = 24 }) {
  const CONFIG = {
    font: 'DM Sans',
    palette: {
      primary: '#183B7A',
      paper: '#F4F3EF',
      deep: '#B84426',
      warm: '#E8B030',
    },
    mark: {
      viewBox: '0 0 100 100',
      path: 'M 31.3 92.0 A 46 46 0 1 1 68.7 92.0 L 59.8 71.9 A 24 24 0 1 0 40.2 71.9 Z',
    },
    bridgeSymbol: '&',
    leftBeforeBeam: [
      { text: 'Daylight', at: 0.14 },
      { text: 'wakes', at: 0.62 },
    ],
    lightWords: [
      { text: 'the', at: 0.90 },
      { text: 'grain', at: 1.00 },
    ],
    rightWord: 'dusk settles.',
    rightWordAt: 1.98,
    beamFlipAt: 1.00,
    shadowFlipAt: 1.94,
    wipeStart: 2.86,
    wipeEnd: 3.00,
    duration: 3.00,
  };

  const C = CONFIG;
  const P = C.palette;
  const isTall = height > width;
  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const easeInCubic = (x) => {
    const t = clamp(x);
    return t * t * t;
  };

  // Exact geometry match to Scene 05 (mark-form.tsx) final shrunk mark!
  const tinySide = isTall ? width * 0.095 : width * 0.044;
  const fontSize = isTall ? Math.round(width * 0.052) : Math.round(height * 0.040);

  const isFast = Math.abs(time - C.beamFlipAt) < 0.25 || time >= C.wipeStart - 0.04;

  const renderFrame = (t) => {
    const isLight = t >= C.beamFlipAt && t < C.shadowFlipAt;
    const isShadow = t >= C.shadowFlipAt;

    const bg = isLight ? P.primary : P.paper;
    const textCol = isLight ? P.paper : P.primary;
    const markCol = isLight ? P.paper : isShadow ? P.deep : P.primary;
    const beamCol = isLight ? P.warm : P.primary;

    const beamGrow = isLight
      ? easeOutCubic(clamp((t - C.beamFlipAt) / 0.38))
      : isShadow
        ? 1
        : 0;

    const cx = width / 2;
    const cy = height / 2;
    // Beam emerges cleanly from the bottom opening/gap of the mark!
    const baseY = cy + tinySide * 0.34;
    const leftSpread = isShadow ? width * 0.20 : width * (0.14 + 0.24 * beamGrow);
    const rightSpread = isShadow ? width * 0.44 : width * (0.04 + 0.34 * beamGrow);

    const wipeP = easeInCubic(clamp((t - C.wipeStart) / Math.max(0.06, C.wipeEnd - C.wipeStart)));
    const sceneY = -height * wipeP;

    const lightDayBg = `color-mix(in srgb, ${P.paper} 55%, #f6f5f2)`;

    return (
      <div style={{ position: 'relative', width, height, overflow: 'hidden', background: lightDayBg }}>
        <div
          style={{
            position: 'absolute',
            inset: 0,
            background: bg,
            transform: `translateY(${sceneY}px)`,
          }}
        >
          {/* Triangular beam of warm sunlight / cool shadow pouring from the mark */}
          {beamGrow > 0 ? (
            <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: 'absolute', inset: 0 }}>
              <polygon
                points={`${cx - tinySide * 0.22},${baseY} ${cx + tinySide * 0.22},${baseY} ${cx + rightSpread},${height + 4} ${cx - leftSpread},${height + 4}`}
                fill={beamCol}
              />
            </svg>
          ) : null}

          {/* Centered tiny CONFIG.mark (exact position & size match from Scene 05!) */}
          <div
            style={{
              position: 'absolute',
              left: cx - tinySide / 2,
              top: cy - tinySide / 2,
              width: tinySide,
              height: tinySide,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              zIndex: 6,
            }}
          >
            <svg width={tinySide} height={tinySide} viewBox={C.mark.viewBox} style={{ position: 'absolute', inset: 0 }}>
              <path d={C.mark.path} fill={markCol} fillRule="evenodd" />
            </svg>
            {isShadow ? (
              <span
                style={{
                  position: 'relative',
                  color: P.primary,
                  fontFamily: `"${C.font}", Inter, sans-serif`,
                  fontWeight: 700,
                  fontSize: Math.round(tinySide * 0.34),
                  lineHeight: 1,
                }}
              >
                {C.bridgeSymbol != null ? C.bridgeSymbol : '&'}
              </span>
            ) : null}
          </div>

          {/* Left phrase */}
          <div
            style={{
              position: 'absolute',
              left: isTall ? width * 0.05 : 'auto',
              right: width - (cx - tinySide * 0.5 - width * (isTall ? 0.035 : 0.045)),
              top: isTall ? cy - fontSize * 1.15 : cy - fontSize * 0.62,
              display: 'flex',
              flexWrap: isTall ? 'wrap' : 'nowrap',
              alignItems: 'center',
              justifyContent: 'flex-end',
              gap: `${Math.round(fontSize * 0.14)}px ${Math.round(fontSize * 0.26)}px`,
              whiteSpace: isTall ? 'normal' : 'nowrap',
              zIndex: 8,
            }}
          >
            {C.leftBeforeBeam.map((w, i) => {
              const p = easeOutCubic(clamp((t - w.at) / 0.22));
              if (p <= 0) return null;
              return (
                <span
                  key={`l${i}`}
                  style={{
                    color: textCol,
                    fontFamily: `"${C.font}", Inter, sans-serif`,
                    fontWeight: 500,
                    fontSize,
                    opacity: p,
                    transform: `translateY(${(1 - p) * 10}px)`,
                  }}
                >
                  {w.text}
                </span>
              );
            })}
            {C.lightWords.map((w, i) => {
              const p = easeOutCubic(clamp((t - w.at) / 0.20));
              if (p <= 0) return null;
              return (
                <span
                  key={`b${i}`}
                  style={{
                    color: textCol,
                    fontFamily: `"${C.font}", Inter, sans-serif`,
                    fontWeight: 500,
                    fontSize,
                    opacity: p,
                    transform: `translateY(${(1 - p) * 10}px)`,
                  }}
                >
                  {w.text}
                </span>
              );
            })}
          </div>

          {/* Right phrase */}
          {isShadow ? (
            <div
              style={{
                position: 'absolute',
                left: cx + tinySide * 0.5 + width * (isTall ? 0.04 : 0.045),
                right: isTall ? width * 0.05 : 'auto',
                top: isTall ? cy - fontSize * 0.95 : cy - fontSize * 0.62,
                color: textCol,
                fontFamily: `"${C.font}", Inter, sans-serif`,
                fontWeight: 500,
                fontSize,
                opacity: easeOutCubic(clamp((t - C.rightWordAt) / 0.22)),
                transform: `translateY(${(1 - easeOutCubic(clamp((t - C.rightWordAt) / 0.22))) * 10}px)`,
                zIndex: 8,
              }}
            >
              {C.rightWord}
            </div>
          ) : null}
        </div>
      </div>
    );
  };

  return (
    <div style={{ position: 'relative', width, height, overflow: 'hidden', background: P.paper }}>
      <MotionBlur
        time={time}
        fps={fps || 24}
        shutter={isFast ? 180 : 0}
        samples={isFast ? 14 : 1}
        render={renderFrame}
      />
    </div>
  );
}
