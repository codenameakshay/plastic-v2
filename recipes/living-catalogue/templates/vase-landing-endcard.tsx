// size: 1920x1080 or 1080x1920
// Living Catalogue — Scenes 10 & 11: Match-cut hero ceramic vessel floats down and lands softly onto
// a bright sunlit living room's coffee table (same daylight grade as Scene 08 + drifting window light)
// as the camera pulls back, then a CONFIG.mark iris mask closes smoothly around the room and solidifies
// into the brand mark beside the serif wordmark and tagline.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, width, height, assets = {}, fps = 24 }) {
  const CONFIG = {
    sansFont: 'DM Sans',
    serifFont: 'Cormorant Garamond',
    palette: {
      primary: '#183B7A',
      paper: '#F4F3EF',
      deep: '#B84426',
      warm: '#E8B030',
    },
    // Brand mark geometry (0..100 viewBox): irisPath closes around the room, path renders the final mark!
    mark: {
      viewBox: '0 0 100 100',
      path: 'M 31.3 92.0 A 46 46 0 1 1 68.7 92.0 L 59.8 71.9 A 24 24 0 1 0 40.2 71.9 Z',
      // Outer notched circle silhouette for the closing iris aperture
      irisPath: 'M 31.3 92.0 A 46 46 0 1 1 68.7 92.0 L 50 70 Z',
    },
    brandName: 'MARROW',
    tagline: 'Furnish with history',
    // Identical daylight colour grade shared across all three interior rooms!
    roomGrade: 'contrast(1.03) saturate(1.04) brightness(1.02)',
    // Open surface on the wooden coffee table in the landing room photo (exact top-plank contact point)
    tableXFrac: 0.445,
    tableYFrac: 0.824,
    // Room-matched daylight grade so the landed clay vessel sits naturally in the daylight room light
    heroFilter: 'sepia(0.84) saturate(2.75) hue-rotate(-24deg) brightness(0.97) contrast(1.05)',
    landAt: 2.38,
    markCloseStart: 3.55,
    markCloseEnd: 4.02,
    wordRevealStart: 3.86,
    wordRevealDur: 0.44,
    taglineAt: 5.45,
    duration: 7.875,
  };

  const C = CONFIG;
  const P = C.palette;
  const isTall = height > width;
  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const easeInOutCubic = (x) => {
    const t = clamp(x);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };
  const easeInCubic = (x) => {
    const t = clamp(x);
    return t * t * t;
  };

  // End-card lockup sizing (auto-fits 3-letter and 14-letter brand names without clipping!)
  const brandChars = Math.max(3, C.brandName.length);
  const baseWordSize = isTall ? Math.round(width * 0.125) : Math.round(height * 0.112);
  const fitWordSize = Math.round((width * (isTall ? 0.64 : 0.70)) / (brandChars * 0.76));
  const wordSize = Math.min(baseWordSize, Math.max(34, fitWordSize));
  const markSize = Math.round(wordSize * 0.80);
  const lockGap = Math.round(wordSize * 0.20);
  const estWordW = Math.round(brandChars * wordSize * 0.76);
  const totalLockW = markSize + lockGap + estWordW;
  const markTargetX = width / 2 - totalLockW / 2;
  const markTargetY = height / 2 - markSize / 2 - Math.round(wordSize * 0.06);
  const tagSize = Math.max(18, Math.round(wordSize * 0.25));

  const isFast = time <= 0.18 || (time >= C.markCloseStart - 0.04 && time <= C.markCloseEnd + 0.06);

  const renderFrame = (t) => {
    const enterWhip = easeOutCubic(clamp(t / 0.20));
    const landP = easeInOutCubic(clamp(t / Math.max(0.4, C.landAt)));
    const camScale = 1.60 - 0.60 * easeOutCubic(clamp(t / (C.landAt + 0.25)));
    const camY = (1 - easeOutCubic(clamp(t / (C.landAt + 0.25)))) * height * 0.12;

    // Believable room-scale vessel (<= 14% H, matching sofa cushion height) landing firmly ON the coffee table!
    const bounce = t > C.landAt && t < C.landAt + 0.32
      ? -Math.sin(((t - C.landAt) / 0.32) * Math.PI) * height * 0.008 * (1 - (t - C.landAt) / 0.32)
      : 0;
    const vaseSize = isTall ? Math.round(width * 0.22) : Math.round(height * 0.132);
    const vaseX = width * C.tableXFrac + (1 - landP) * width * 0.07;
    const startVaseY = height * 0.44;
    const endVaseY = height * C.tableYFrac;
    const vaseY = startVaseY + (endVaseY - startVaseY) * landP + bounce;
    const vaseRot = (1 - landP) * -32 * Math.cos(landP * 2.4) + (1 - enterWhip) * 8;
    const vaseScale = 1.85 - 0.85 * landP;
    const shadowOp = easeInCubic(landP);

    // Drifting warm sunlight shaft matching Scene 08
    const sunShift = -width * 0.12 + clamp(t / C.markCloseStart) * width * 0.28;

    // Brand-mark closing iris progress (0 = open full-screen room; 1 = shrunk to exact brand mark size!)
    const closeP = easeInOutCubic(clamp((t - C.markCloseStart) / Math.max(0.15, C.markCloseEnd - C.markCloseStart)));
    const openSize = Math.max(width, height) * 1.95;
    const expP = Math.pow(closeP, 0.56);
    const curSize = openSize * Math.pow(markSize / openSize, expP);
    const vaseFocusX = width * C.tableXFrac;
    const vaseFocusY = height * (C.tableYFrac - 0.066);
    const markCenterX = vaseFocusX + (markTargetX + markSize / 2 - vaseFocusX) * easeInOutCubic(clamp((closeP - 0.35) / 0.65));
    const markCenterY = vaseFocusY + (markTargetY + markSize / 2 - vaseFocusY) * easeInOutCubic(clamp((closeP - 0.35) / 0.65));
    const markX = markCenterX - curSize / 2;
    const markY = markCenterY - curSize / 2;

    const solidifyP = easeOutCubic(clamp((closeP - 0.72) / 0.28));
    const wordP = easeOutCubic(clamp((t - C.wordRevealStart) / Math.max(0.12, C.wordRevealDur)));
    const tagP = easeOutCubic(clamp((t - C.taglineAt) / 0.36));

    const roomAsset = assets.room;
    const heroAsset = assets.heroObj;

    return (
      <div style={{ position: 'relative', width, height, overflow: 'hidden', background: P.primary }}>
        {/* Real sunlit living room + hero vessel */}
        {solidifyP < 0.99 ? (
          <div
            style={{
              position: 'absolute',
              inset: 0,
              transform: `translateY(${camY}px) scale(${camScale})`,
              transformOrigin: `${C.tableXFrac * 100}% ${C.tableYFrac * 100}%`,
            }}
          >
            {roomAsset && roomAsset.url ? (
              <img
                src={roomAsset.url}
                style={{
                  position: 'absolute',
                  inset: 0,
                  width: '100%',
                  height: '100%',
                  objectFit: 'cover',
                  filter: C.roomGrade,
                }}
              />
            ) : (
              <div style={{ position: 'absolute', inset: 0, background: P.paper }} />
            )}

            {/* Subtle drifting sunlight beam matching Scene 08 */}
            <div
              style={{
                position: 'absolute',
                inset: '-15%',
                background:
                  'linear-gradient(112deg, rgba(255,250,236,0) 26%, rgba(255,250,234,0.28) 46%, rgba(255,252,240,0.38) 54%, rgba(255,250,234,0) 72%)',
                mixBlendMode: 'soft-light',
                transform: `translateX(${sunShift}px)`,
                pointerEvents: 'none',
              }}
            />

            {/* Grounded two-part contact shadow on the wooden coffee table (tight AO base crease + right-falling daylight shadow) */}
            {shadowOp > 0.01 ? (
              <>
                <div
                  style={{
                    position: 'absolute',
                    left: vaseX - vaseSize * 0.16,
                    top: endVaseY - Math.round(vaseSize * 0.045),
                    width: vaseSize * 0.86,
                    height: Math.max(8, Math.round(vaseSize * 0.105)),
                    borderRadius: '50%',
                    background: 'rgba(26,18,12,0.40)',
                    filter: `blur(${Math.max(4, Math.round(vaseSize * 0.045))}px)`,
                    opacity: shadowOp,
                    transform: 'skewX(28deg)',
                  }}
                />
                <div
                  style={{
                    position: 'absolute',
                    left: vaseX - vaseSize * 0.30,
                    top: endVaseY - Math.round(vaseSize * 0.035),
                    width: vaseSize * 0.60,
                    height: Math.max(6, Math.round(vaseSize * 0.068)),
                    borderRadius: '50%',
                    background: 'rgba(18,12,8,0.74)',
                    filter: `blur(${Math.max(2, Math.round(vaseSize * 0.022))}px)`,
                    opacity: shadowOp,
                  }}
                />
              </>
            ) : null}

            {/* Hero cut-out ceramic vessel floating down & landing firmly on the oak coffee table */}
            <div
              style={{
                position: 'absolute',
                left: vaseX - vaseSize / 2,
                top: vaseY - vaseSize,
                width: vaseSize,
                height: vaseSize,
                display: 'flex',
                alignItems: 'flex-end',
                justifyContent: 'center',
                transform: `rotate(${vaseRot}deg) scale(${vaseScale})`,
                transformOrigin: '50% 100%',
              }}
            >
              {heroAsset && heroAsset.url ? (
                <img
                  src={heroAsset.url}
                  style={{
                    maxWidth: vaseSize,
                    maxHeight: vaseSize,
                    objectFit: 'contain',
                    filter: `${C.heroFilter} drop-shadow(4px 4px 7px rgba(20,16,12,0.22))`,
                  }}
                />
              ) : (
                <div style={{ width: vaseSize * 0.7, height: vaseSize * 0.82, borderRadius: 24, background: P.deep }} />
              )}
            </div>
          </div>
        ) : null}

        {/* Closing primary-colour iris mask in the exact CONFIG.mark silhouette */}
        {closeP > 0 ? (
          <svg
            width={width}
            height={height}
            viewBox={`0 0 ${width} ${height}`}
            style={{ position: 'absolute', inset: 0, zIndex: 8 }}
          >
            <defs>
              <mask id="marrowIrisMask">
                <rect x={0} y={0} width={width} height={height} fill="#ffffff" />
                <g transform={`translate(${markX}, ${markY}) scale(${curSize / 100})`}>
                  <path d={C.mark.irisPath || C.mark.path} fill="#000000" fillRule="evenodd" />
                </g>
              </mask>
            </defs>
            <rect x={0} y={0} width={width} height={height} fill={P.primary} mask="url(#marrowIrisMask)" />
          </svg>
        ) : null}

        {/* Solidified chalk-paper CONFIG.mark brand symbol */}
        {solidifyP > 0.01 ? (
          <svg
            width={curSize}
            height={curSize}
            viewBox={C.mark.viewBox}
            style={{
              position: 'absolute',
              left: markX,
              top: markY,
              opacity: solidifyP,
              zIndex: 12,
            }}
          >
            <path d={C.mark.path} fill={P.paper} fillRule="evenodd" />
          </svg>
        ) : null}

        {/* Serif brand wordmark revealing smoothly beside the mark */}
        {wordP > 0.01 ? (
          <div
            style={{
              position: 'absolute',
              left: markTargetX + markSize + lockGap,
              top: markTargetY + markSize / 2 - wordSize * 0.56,
              height: wordSize * 1.12,
              display: 'flex',
              alignItems: 'center',
              zIndex: 12,
            }}
          >
            {C.brandName.split('').map((ch, idx) => {
              const cp = easeOutCubic(clamp((wordP - idx * (0.45 / brandChars)) / 0.55));
              return (
                <span
                  key={idx}
                  style={{
                    color: P.paper,
                    fontFamily: `"${C.serifFont}", Inter, serif`,
                    fontWeight: 500,
                    fontSize: wordSize,
                    letterSpacing: '0.06em',
                    lineHeight: 1,
                    opacity: cp,
                    transform: `translateX(${(1 - cp) * -14}px)`,
                    display: 'inline-block',
                    whiteSpace: 'pre',
                  }}
                >
                  {ch}
                </span>
              );
            })}
          </div>
        ) : null}

        {/* Warm geometric sans tagline centered beneath lockup */}
        {tagP > 0.01 ? (
          <div
            style={{
              position: 'absolute',
              left: 0,
              right: 0,
              padding: '0 6%',
              boxSizing: 'border-box',
              top: markTargetY + markSize + Math.round(wordSize * 0.34),
              textAlign: 'center',
              color: P.paper,
              fontFamily: `"${C.sansFont}", Inter, sans-serif`,
              fontWeight: 400,
              fontSize: tagSize,
              letterSpacing: '0.03em',
              opacity: tagP * 0.92,
              transform: `translateY(${(1 - tagP) * 10}px)`,
              zIndex: 12,
            }}
          >
            {C.tagline}
          </div>
        ) : null}
      </div>
    );
  };

  return (
    <div style={{ position: 'relative', width, height, overflow: 'hidden', background: P.primary }}>
      <MotionBlur
        time={time}
        fps={fps || 24}
        shutter={isFast ? 180 : 0}
        samples={isFast ? 16 : 1}
        render={renderFrame}
      />
    </div>
  );
}
