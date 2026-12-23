// size: 1920x1080 or 1080x1920
// Living Catalogue — Scene 05: The collapsed primary square morphs into the CONFIG.mark brand shape
// framing two oversized sculptural forms that turn and break past its edge, then shrinks smoothly into
// the tiny centered brand mark that carries directly into Scene 06.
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
    // Brand mark geometry (0..100 viewBox) shared across scenes; default: Marrow split joinery ring.
    mark: {
      viewBox: '0 0 100 100',
      path: 'M 31.3 92.0 A 46 46 0 1 1 68.7 92.0 L 59.8 71.9 A 24 24 0 1 0 40.2 71.9 Z',
    },
    leadText: 'joinery made',
    heroWord: 'WHOLE',
    morphDur: 0.30,
    swapAt: 0.96,
    shrinkStart: 1.48,
    shrinkEnd: 1.75,
    duration: 1.75,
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

  const baseHeroSize = isTall ? Math.round(width * 0.21) : Math.round(height * 0.215);
  const fitHero = Math.round((width * (isTall ? 0.86 : 0.48)) / (Math.max(4, C.heroWord.length) * 0.62));
  const heroSize = Math.min(baseHeroSize, Math.max(52, fitHero));
  const leadSize = Math.round(heroSize * 0.18);

  const isFast = Math.abs(time - C.swapAt) < 0.12 || time >= C.shrinkStart - 0.04;

  const renderFrame = (t) => {
    const morphP = easeOutCubic(clamp(t / Math.max(0.08, C.morphDur)));
    const shrinkP = easeInOutCubic(clamp((t - C.shrinkStart) / Math.max(0.08, C.shrinkEnd - C.shrinkStart)));

    // Exact match to Scene 04's collapsed square at t=0, shrinking to tiny centered mark matching Scene 06!
    const fullSide = isTall ? width * 0.56 : height * 0.62;
    const fullLeft = isTall ? (width - fullSide) / 2 : width * 0.44;
    const fullTop = isTall ? height * 0.30 : height * 0.19;

    // Tiny centered mark target matching Scene 06 frame 0!
    const tinySide = isTall ? width * 0.095 : width * 0.044;
    const tinyLeft = width / 2 - tinySide / 2;
    const tinyTop = height / 2 - tinySide / 2;

    const curSide = fullSide + (tinySide - fullSide) * shrinkP;
    const curLeft = fullLeft + (tinyLeft - fullLeft) * shrinkP;
    const curTop = fullTop + (tinyTop - fullTop) * shrinkP;

    // Sculptural objects: 30%+ larger, breaking boldly past the mark frame and turning smoothly!
    const useSecond = t >= C.swapAt;
    const enter1 = easeOutCubic(clamp((t - 0.04) / 0.36));
    const swapP = easeOutCubic(clamp((t - C.swapAt) / 0.26));
    const objFadeOut = 1 - easeOutCubic(clamp((t - C.shrinkStart) / 0.14));

    const driftX = useSecond
      ? (1 - swapP) * 44 + Math.sin(t * 2.5) * 10
      : (1 - enter1) * -75 + Math.sin(t * 2.2) * 12;
    const driftY = Math.cos(t * 2.4) * 10;
    const objRot = useSecond
      ? (1 - swapP) * -18 + 6 + Math.sin(t * 2.4) * 5
      : (1 - enter1) * 14 - 4 + (t / C.swapAt) * 11;
    const objScale = (useSecond ? 1.12 + 0.18 * swapP : 1.18 + 0.16 * enter1) * (1 - 0.55 * shrinkP);

    const textIn = easeOutCubic(clamp((t - 0.18) / 0.26));
    const heroIn = easeOutCubic(clamp((t - 0.46) / 0.28));
    const textFadeOut = 1 - easeOutCubic(clamp((t - C.shrinkStart) / 0.14));

    const formAsset = useSecond ? (assets.form2 || assets.form1) : assets.form1;
    const objBoxW = fullSide * 1.48;
    const objBoxH = fullSide * 1.48;

    return (
      <div style={{ position: 'relative', width, height, overflow: 'hidden', background: P.paper }}>
        {/* Morphing square -> CONFIG.mark brand shape */}
        <div
          style={{
            position: 'absolute',
            left: curLeft,
            top: curTop,
            width: curSide,
            height: curSide,
            zIndex: 2,
          }}
        >
          {/* Dissolving initial square edge during first 0.22s morph */}
          {morphP < 0.99 ? (
            <div
              style={{
                position: 'absolute',
                inset: 0,
                background: P.primary,
                borderRadius: `${morphP * 50}%`,
                opacity: clamp(1 - (morphP - 0.25) / 0.55),
              }}
            />
          ) : null}
          {/* CONFIG.mark brand silhouette */}
          <svg
            width={curSide}
            height={curSide}
            viewBox={C.mark.viewBox}
            style={{
              position: 'absolute',
              inset: 0,
              opacity: easeOutCubic(clamp(morphP * 1.35)),
              transform: `scale(${0.88 + 0.12 * morphP})`,
            }}
          >
            <path d={C.mark.path} fill={P.primary} fillRule="evenodd" />
          </svg>
        </div>

        {/* Editorial text bottom-left (overlapping subtly behind the sculptural form for depth!) */}
        <div
          style={{
            position: 'absolute',
            left: isTall ? width * 0.08 : width * 0.095,
            bottom: isTall ? height * 0.11 : height * 0.15,
            opacity: textFadeOut,
            zIndex: 4,
          }}
        >
          <div
            style={{
              color: P.deep,
              fontFamily: `"${C.sansFont}", Inter, sans-serif`,
              fontWeight: 500,
              fontSize: leadSize,
              opacity: textIn,
              transform: `translateY(${(1 - textIn) * 16}px)`,
              marginBottom: Math.round(heroSize * 0.04),
            }}
          >
            {C.leadText}
          </div>
          <div
            style={{
              color: P.primary,
              fontFamily: `"${C.serifFont}", Inter, serif`,
              fontWeight: 500,
              fontSize: heroSize,
              lineHeight: 0.86,
              letterSpacing: '-0.02em',
              opacity: heroIn,
              transform: `translateY(${(1 - heroIn) * 24}px)`,
            }}
          >
            {C.heroWord}
          </div>
        </div>

        {/* Oversized sculptural vessel breaking boldly past the top, right, and bottom of the brand mark */}
        {objFadeOut > 0.01 ? (
          <div
            style={{
              position: 'absolute',
              left: curLeft + curSide * 0.62 - objBoxW / 2,
              top: curTop + curSide * 0.44 - objBoxH / 2,
              width: objBoxW,
              height: objBoxH,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              opacity: objFadeOut,
              transform: `translate(${driftX}px, ${driftY}px) rotate(${objRot}deg) scale(${objScale})`,
              zIndex: 6,
            }}
          >
            {formAsset && formAsset.url ? (
              <img
                src={formAsset.url}
                style={{
                  maxWidth: objBoxW * 0.96,
                  maxHeight: objBoxH * 0.96,
                  objectFit: 'contain',
                  filter: `contrast(1.06) brightness(1.05) drop-shadow(${Math.round(height * 0.016)}px ${Math.round(height * 0.024)}px ${Math.round(height * 0.030)}px rgba(0,0,0,0.26))`,
                }}
              />
            ) : (
              <svg width={objBoxW * 0.55} height={objBoxH * 0.72} viewBox="0 0 120 180" style={{ display: 'block' }}>
                <path
                  d="M 42 12 C 38 42, 16 62, 22 92 C 28 122, 18 148, 34 168 L 86 168 C 96 144, 102 114, 90 88 C 78 62, 92 38, 78 12 Z"
                  fill={P.paper}
                />
              </svg>
            )}
          </div>
        ) : null}

        {/* Editorial registration markers */}
        {shrinkP < 0.25 && morphP > 0.6 ? (
          <svg
            width={width}
            height={height}
            viewBox={`0 0 ${width} ${height}`}
            style={{ position: 'absolute', inset: 0, zIndex: 8, opacity: (1 - shrinkP / 0.25) * 0.78 }}
          >
            <text
              x={curLeft - width * 0.025}
              y={curTop + curSide * 0.42 + Math.sin(t * 3) * 6}
              fill={P.deep}
              style={{ fontFamily: `"${C.sansFont}", Inter, sans-serif`, fontSize: Math.round(height * 0.018), textAnchor: 'middle' }}
            >
              ( · )
            </text>
            <text
              x={curLeft + curSide * 0.94}
              y={curTop - height * 0.02}
              fill={P.primary}
              style={{ fontFamily: `"${C.sansFont}", Inter, sans-serif`, fontSize: Math.round(height * 0.018), textAnchor: 'middle' }}
            >
              + · · ·
            </text>
          </svg>
        ) : null}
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
