// size: 1920x1080 or 1080x1920
// Living Catalogue — Scene 07: Sunlit plaster tabletop with drifting dappled leaf shadows.
// Five oversized shadow-grounded cut-out objects stand in a composed row under a headline with a hand-drawn underline,
// lift into soft daylight, leap cleanly into an open 3D branded paperboard shipping box whose flaps fold shut behind
// a passing leaf, and finish with the closed 3D paperboard box turning gently in sunlight.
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
    brandName: 'MARROW',
    // '{brand}' is replaced automatically with brandName in title case so swapping CONFIG.brandName updates everything!
    headlineLine1: [
      { text: '{brand}', at: 0.30 },
      { text: 'signs every', at: 0.78 },
      { text: 'repair', at: 1.38 },
    ],
    highlightWord: 'inside',
    highlightAt: 1.72,
    underlineAt: 1.94,
    // 5 cut-out objects resting on the sunlit stone tabletop
    objects: [
      { asset: 'obj1', xFrac: 0.13, hFrac: 0.34, z: 3 },
      { asset: 'obj2', xFrac: 0.30, hFrac: 0.65, z: 4 },
      { asset: 'obj3', xFrac: 0.50, hFrac: 0.62, z: 5 },
      { asset: 'obj4', xFrac: 0.70, hFrac: 0.67, z: 4 },
      { asset: 'obj5', xFrac: 0.87, hFrac: 0.32, z: 3 },
    ],
    liftStart: 3.10,
    boxEnterAt: 4.46,
    packStart: 4.62,
    packEnd: 5.26,
    closeStart: 5.06,
    leafSwipeStart: 5.12,
    leafSwipeEnd: 5.54,
    spinExitStart: 6.30,
    duration: 6.708,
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
  const easeInOutCubic = (x) => {
    const t = clamp(x);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };

  const brandTitle =
    C.brandName.length <= 3
      ? C.brandName.toUpperCase()
      : C.brandName.charAt(0).toUpperCase() + C.brandName.slice(1).toLowerCase();

  const wallLight = `color-mix(in srgb, ${P.paper} 55%, #ffffff)`;
  const wallMid = `color-mix(in srgb, ${P.paper} 78%, #d6d3cb)`;
  const tableTopCol = `color-mix(in srgb, ${P.paper} 42%, #8e8980)`;
  const tableEdgeCol = `color-mix(in srgb, ${P.paper} 28%, #6d6962)`;
  const boxFrontCol = `color-mix(in srgb, ${P.paper} 65%, #fbfaf7)`;
  const boxSideCol = `color-mix(in srgb, ${P.paper} 80%, #c8c4bc)`;
  const boxTopCol = `color-mix(in srgb, ${P.paper} 46%, #ffffff)`;

  const headFontSize = isTall ? Math.round(width * 0.050) : Math.round(height * 0.044);
  const boxW = isTall ? Math.round(width * 0.54) : Math.round(width * 0.255);
  const boxH = Math.round(boxW * 0.56);
  const boxD = Math.round(boxW * 0.68);

  const brandChars = Math.max(3, C.brandName.length);
  const boxBrandSize = Math.min(Math.round(boxH * 0.34), Math.max(16, Math.round((boxW * 0.80) / (brandChars * 0.64))));

  const isFast =
    (time >= C.packStart - 0.05 && time <= C.leafSwipeEnd + 0.05) ||
    time >= C.spinExitStart - 0.05;

  const renderFrame = (t) => {
    const enterP = easeOutCubic(clamp(t / 0.42));
    const liftP = easeInOutCubic(clamp((t - C.liftStart) / 1.30));
    const boxInP = easeOutCubic(clamp((t - C.boxEnterAt) / 0.46));
    const closeAt = typeof C.closeStart === 'number' ? C.closeStart : 5.06;
    const closeP = easeInOutCubic(clamp((t - closeAt) / 0.40));
    const floatAfterClose = clamp((t - (closeAt + 0.40)) / 0.85);
    const exitSpinP = easeInCubic(clamp((t - C.spinExitStart) / Math.max(0.12, C.duration - C.spinExitStart)));

    const tableY = height * 0.84 + height * 0.24 * liftP + (1 - enterP) * height * 0.18;
    const headlineOp =
      easeOutCubic(clamp((t - 0.24) / 0.28)) *
      (1 - easeOutCubic(clamp((t - (C.liftStart - 0.15)) / 0.30)));

    const leafDriftX = Math.sin(t * 0.55) * width * 0.024 + t * width * 0.009;
    const leafDriftY = Math.cos(t * 0.48) * height * 0.014;

    const boxCenterY =
      height * (isTall ? 0.56 : 0.60) +
      (1 - boxInP) * height * 0.58 -
      Math.sin(floatAfterClose * Math.PI * 0.5) * height * 0.05;
    const rotX = -14 - 11 * closeP - 10 * exitSpinP;
    const rotY = -16 - 18 * closeP + 12 * Math.sin(floatAfterClose * 1.5) + 42 * exitSpinP;
    const rotZ = -1.5 + 3.0 * Math.sin(floatAfterClose * 1.6) - 10 * exitSpinP;

    const flapBackAngle = 34 * (1 - closeP) - 90 * closeP;
    const flapFrontAngle = -38 * (1 - closeP) + 90 * closeP;
    const flapSideAngle = -34 * (1 - closeP) + 90 * closeP;

    const swipeP = clamp((t - C.leafSwipeStart) / Math.max(0.08, C.leafSwipeEnd - C.leafSwipeStart));
    const showLeafSwipe = swipeP > 0 && swipeP < 1;

    return (
      <div
        style={{
          position: 'relative',
          width,
          height,
          overflow: 'hidden',
          background: `radial-gradient(ellipse at 26% 18%, ${wallLight} 0%, ${wallMid} 100%)`,
        }}
      >
        {/* Drifting dappled foliage shadows across sunlit plaster wall */}
        <svg
          width={width}
          height={height}
          viewBox="0 0 1920 1080"
          preserveAspectRatio="xMidYMid slice"
          style={{
            position: 'absolute',
            inset: 0,
            opacity: 0.20,
            mixBlendMode: 'multiply',
            filter: `blur(${Math.round(height * 0.015)}px)`,
            transform: `translate(${leafDriftX}px, ${leafDriftY}px) scale(1.06)`,
          }}
        >
          <g fill="#585e64">
            <path d="M -40 120 Q 180 180 390 290" fill="none" stroke="#585e64" style={{ strokeWidth: 12 }} />
            <ellipse cx={80} cy={100} rx={58} ry={22} transform="rotate(-24 80 100)" />
            <ellipse cx={160} cy={145} rx={64} ry={24} transform="rotate(38 160 145)" />
            <ellipse cx={230} cy={175} rx={52} ry={20} transform="rotate(-18 230 175)" />
            <ellipse cx={290} cy={235} rx={60} ry={22} transform="rotate(42 290 235)" />
            <ellipse cx={360} cy={260} rx={48} ry={18} transform="rotate(-10 360 260)" />
            <ellipse cx={120} cy={230} rx={56} ry={21} transform="rotate(16 120 230)" />
            <path d="M 1960 60 Q 1680 220 1320 440" fill="none" stroke="#585e64" style={{ strokeWidth: 14 }} />
            <ellipse cx={1820} cy={110} rx={74} ry={26} transform="rotate(-38 1820 110)" />
            <ellipse cx={1700} cy={165} rx={68} ry={24} transform="rotate(24 1700 165)" />
            <ellipse cx={1620} cy={240} rx={72} ry={26} transform="rotate(-44 1620 240)" />
            <ellipse cx={1510} cy={275} rx={64} ry={23} transform="rotate(18 1510 275)" />
            <ellipse cx={1440} cy={355} rx={66} ry={24} transform="rotate(-36 1440 355)" />
            <ellipse cx={1360} cy={410} rx={54} ry={20} transform="rotate(12 1360 410)" />
            <ellipse cx={1760} cy={320} rx={70} ry={25} transform="rotate(-26 1760 320)" />
            <ellipse cx={1640} cy={420} rx={64} ry={22} transform="rotate(-32 1640 420)" />
            <ellipse cx={1520} cy={520} rx={58} ry={21} transform="rotate(-18 1520 520)" />
          </g>
        </svg>

        {/* Warm daylight falloff */}
        <div
          style={{
            position: 'absolute',
            inset: 0,
            background: 'linear-gradient(125deg, rgba(255,252,244,0.34) 0%, rgba(255,252,244,0) 58%, rgba(45,42,38,0.07) 100%)',
          }}
        />

        {/* Honed stone tabletop surface */}
        <div
          style={{
            position: 'absolute',
            left: 0,
            top: tableY,
            width,
            height: height * 0.28,
            background: `linear-gradient(180deg, ${tableTopCol} 0%, ${tableEdgeCol} 100%)`,
            borderTop: '2px solid rgba(255,255,255,0.28)',
            zIndex: 2,
          }}
        />

        {/* Centered top editorial headline with hand-drawn deep-accent underline */}
        {headlineOp > 0.01 ? (
          <div
            style={{
              position: 'absolute',
              left: 0,
              right: 0,
              top: isTall ? height * 0.13 : height * 0.065,
              display: 'flex',
              flexDirection: 'column',
              alignItems: 'center',
              opacity: headlineOp,
              zIndex: 12,
            }}
          >
            <div style={{ display: 'flex', gap: Math.round(headFontSize * 0.30), flexWrap: 'wrap', justifyContent: 'center', padding: '0 8%' }}>
              {C.headlineLine1.map((w, i) => {
                const p = easeOutCubic(clamp((t - w.at) / 0.24));
                const label = w.text.replace('{brand}', brandTitle);
                return (
                  <span
                    key={i}
                    style={{
                      color: P.primary,
                      fontFamily: `"${C.sansFont}", Inter, sans-serif`,
                      fontWeight: 500,
                      fontSize: headFontSize,
                      opacity: p,
                      transform: `translateY(${(1 - p) * 12}px)`,
                    }}
                  >
                    {label}
                  </span>
                );
              })}
            </div>
            <div style={{ position: 'relative', marginTop: Math.round(headFontSize * 0.06) }}>
              <span
                style={{
                  color: P.primary,
                  fontFamily: `"${C.sansFont}", Inter, sans-serif`,
                  fontWeight: 500,
                  fontSize: headFontSize,
                  opacity: easeOutCubic(clamp((t - C.highlightAt) / 0.22)),
                }}
              >
                {C.highlightWord}
              </span>
              {t >= C.underlineAt ? (
                <svg
                  width={Math.round(headFontSize * C.highlightWord.length * 0.64)}
                  height={Math.round(headFontSize * 0.36)}
                  viewBox="0 0 180 28"
                  style={{
                    position: 'absolute',
                    left: -Math.round(headFontSize * 0.12),
                    bottom: -Math.round(headFontSize * 0.18),
                    overflow: 'visible',
                  }}
                >
                  <path
                    d="M 4 16 C 48 10, 128 9, 174 15"
                    fill="none"
                    stroke={P.deep}
                    strokeDasharray={190}
                    strokeDashoffset={190 * (1 - easeOutCubic(clamp((t - C.underlineAt) / 0.32)))}
                    style={{ strokeWidth: 4.8, strokeLinecap: 'round' }}
                  />
                </svg>
              ) : null}
            </div>
          </div>
        ) : null}

        {/* Back layer of 3D paperboard box */}
        {boxInP > 0 ? (
          <div
            style={{
              position: 'absolute',
              left: width / 2,
              top: boxCenterY,
              perspective: `${Math.round(width * 0.9)}px`,
              zIndex: 4,
            }}
          >
            <div
              style={{
                position: 'absolute',
                left: -boxW * 0.56,
                top: boxH * 0.66,
                width: boxW * 1.12,
                height: boxH * 0.24,
                borderRadius: '50%',
                background: 'rgba(26,30,36,0.20)',
                filter: `blur(${Math.round(boxH * 0.12)}px)`,
                opacity: boxInP * (1 - exitSpinP * 0.5),
              }}
            />
            <div
              style={{
                position: 'relative',
                transformStyle: 'preserve-3d',
                transform: `rotateX(${rotX}deg) rotateY(${rotY}deg) rotateZ(${rotZ}deg)`,
              }}
            >
              {/* Back wall (primary-colour interior visible when open) */}
              <div
                style={{
                  position: 'absolute',
                  left: -boxW / 2,
                  top: -boxH / 2,
                  width: boxW,
                  height: boxH,
                  background: `linear-gradient(180deg, ${P.primary} 0%, color-mix(in srgb, ${P.primary} 65%, #000000) 100%)`,
                  transform: `translateZ(${-boxD / 2}px)`,
                }}
              />
              {/* Back hinged top flap */}
              <div
                style={{
                  position: 'absolute',
                  left: -boxW / 2,
                  top: -boxH / 2 - boxD / 2,
                  width: boxW,
                  height: boxD / 2,
                  background: closeP > 0.65 ? boxTopCol : `color-mix(in srgb, ${P.primary} 86%, #0b162e)`,
                  border: '1px solid rgba(0,0,0,0.08)',
                  transformOrigin: '50% 100%',
                  transform: `translateZ(${-boxD / 2}px) rotateX(${flapBackAngle}deg)`,
                }}
              />
              {/* Left side wall */}
              <div
                style={{
                  position: 'absolute',
                  left: -boxD / 2,
                  top: -boxH / 2,
                  width: boxD,
                  height: boxH,
                  background: `linear-gradient(180deg, ${boxSideCol} 0%, color-mix(in srgb, ${boxSideCol} 84%, #6a665f) 100%)`,
                  transform: `translateX(${-boxW / 2}px) rotateY(-90deg)`,
                }}
              />
              {/* Left hinged flap */}
              <div
                style={{
                  position: 'absolute',
                  left: -boxD / 2,
                  top: -boxH / 2 - boxW * 0.42,
                  width: boxD,
                  height: boxW * 0.42,
                  background: closeP > 0.6 ? boxTopCol : P.primary,
                  transformOrigin: '50% 100%',
                  transform: `translateX(${-boxW / 2}px) rotateY(-90deg) rotateX(${flapSideAngle}deg)`,
                }}
              />
              {/* Right side wall */}
              <div
                style={{
                  position: 'absolute',
                  left: -boxD / 2,
                  top: -boxH / 2,
                  width: boxD,
                  height: boxH,
                  background: `linear-gradient(180deg, color-mix(in srgb, ${boxSideCol} 86%, #7d7970) 0%, color-mix(in srgb, ${boxSideCol} 70%, #59554d) 100%)`,
                  border: '1px solid rgba(0,0,0,0.08)',
                  transform: `translateX(${boxW / 2}px) rotateY(90deg)`,
                }}
              />
              {/* Right hinged flap */}
              <div
                style={{
                  position: 'absolute',
                  left: -boxD / 2,
                  top: -boxH / 2 - boxW * 0.42,
                  width: boxD,
                  height: boxW * 0.42,
                  background: closeP > 0.6 ? boxTopCol : P.primary,
                  transformOrigin: '50% 100%',
                  transform: `translateX(${boxW / 2}px) rotateY(90deg) rotateX(${flapSideAngle}deg)`,
                }}
              />
            </div>
          </div>
        ) : null}

        {/* Five oversized cut-out objects lined up -> gently breathing -> lifting -> leaping into paperboard box */}
        {C.objects.map((obj, i) => {
          const objPackStart = C.packStart + i * 0.075;
          const packP = clamp((t - objPackStart) / 0.36);
          if (packP >= 0.99) return null;

          const startX = width * (isTall ? 0.14 + i * 0.18 : obj.xFrac);
          const objH = height * (isTall ? obj.hFrac * 0.62 : obj.hFrac);
          const objW = objH * 0.80;
          const baseBottomY = tableY + height * 0.04;

          const restSway = Math.sin(t * 1.9 + i * 1.3) * 1.8 * (1 - liftP);
          const liftOffset = -height * (0.16 + (i % 2) * 0.09) * liftP;
          const liftRot = restSway + (i % 2 === 0 ? -1 : 1) * (12 + i * 2.5) * liftP;
          const hoverBob = Math.sin(t * 2.4 + i * 1.3) * 7 * liftP;

          const diveE = easeInCubic(packP);
          const arcY = -Math.sin(packP * Math.PI) * height * 0.14;
          const curX = startX + (width / 2 - startX) * diveE;
          const curBottomY =
            baseBottomY + liftOffset + hoverBob + (boxCenterY - boxH * 0.06 - (baseBottomY + liftOffset)) * diveE + arcY;
          const curScale = (1 - 0.56 * diveE) * (0.94 + 0.06 * enterP);
          const curRot = liftRot + (i % 2 === 0 ? 24 : -26) * diveE;
          const curOp = packP > 0.72 ? clamp(1 - (packP - 0.72) / 0.24) : 1;

          const shadowOp = (1 - liftP) * enterP * 0.34;
          const assetEntry = assets[obj.asset];

          return (
            <div key={i} style={{ position: 'absolute', inset: 0, pointerEvents: 'none', zIndex: 6 }}>
              {shadowOp > 0.01 ? (
                <div
                  style={{
                    position: 'absolute',
                    left: startX - objW * 0.28,
                    top: baseBottomY - objH * 0.06,
                    width: objW * 0.85,
                    height: Math.max(14, objH * 0.08),
                    borderRadius: '50%',
                    background: 'rgba(28,26,22,0.45)',
                    filter: `blur(${Math.round(height * 0.010)}px)`,
                    opacity: shadowOp,
                    transform: 'skewX(34deg)',
                  }}
                />
              ) : null}

              <div
                style={{
                  position: 'absolute',
                  left: curX - objW / 2,
                  top: curBottomY - objH,
                  width: objW,
                  height: objH,
                  display: 'flex',
                  alignItems: 'flex-end',
                  justifyContent: 'center',
                  opacity: curOp,
                  transform: `rotate(${curRot}deg) scale(${curScale})`,
                  transformOrigin: '50% 80%',
                }}
              >
                {assetEntry && assetEntry.url ? (
                  <img
                    src={assetEntry.url}
                    style={{
                      maxWidth: objW,
                      maxHeight: objH,
                      objectFit: 'contain',
                      filter: `contrast(1.04) brightness(1.03) drop-shadow(${Math.round(height * 0.012)}px ${Math.round(height * 0.014)}px ${Math.round(height * 0.020)}px rgba(0,0,0,0.22))`,
                    }}
                  />
                ) : (
                  <div style={{ width: objW * 0.55, height: objH * 0.78, borderRadius: 14, background: i % 2 === 0 ? P.primary : P.deep }} />
                )}
              </div>
            </div>
          );
        })}

        {/* Front layer of 3D paperboard box */}
        {boxInP > 0 ? (
          <div
            style={{
              position: 'absolute',
              left: width / 2,
              top: boxCenterY,
              perspective: `${Math.round(width * 0.9)}px`,
              zIndex: 8,
            }}
          >
            <div
              style={{
                position: 'relative',
                transformStyle: 'preserve-3d',
                transform: `rotateX(${rotX}deg) rotateY(${rotY}deg) rotateZ(${rotZ}deg)`,
              }}
            >
              <div
                style={{
                  position: 'absolute',
                  left: -boxW / 2,
                  top: -boxH / 2,
                  width: boxW,
                  height: boxH,
                  background: `linear-gradient(155deg, ${boxFrontCol} 0%, ${boxSideCol} 100%)`,
                  border: '1px solid rgba(0,0,0,0.06)',
                  display: 'flex',
                  alignItems: 'flex-end',
                  justifyContent: 'center',
                  paddingBottom: Math.round(boxH * 0.10),
                  boxSizing: 'border-box',
                  transform: `translateZ(${boxD / 2}px)`,
                }}
              >
                <span
                  style={{
                    color: P.primary,
                    fontFamily: `"${C.serifFont}", Inter, serif`,
                    fontWeight: 500,
                    fontSize: boxBrandSize,
                    letterSpacing: '0.07em',
                    lineHeight: 1,
                    whiteSpace: 'nowrap',
                  }}
                >
                  {C.brandName}
                </span>
              </div>

              <div
                style={{
                  position: 'absolute',
                  left: -boxW / 2,
                  top: -boxH / 2 - boxD / 2,
                  width: boxW,
                  height: boxD / 2,
                  background: closeP > 0.5 ? `linear-gradient(180deg, ${boxTopCol} 0%, ${boxFrontCol} 100%)` : boxFrontCol,
                  border: '1px solid rgba(0,0,0,0.07)',
                  transformOrigin: '50% 100%',
                  transform: `translateZ(${boxD / 2}px) rotateX(${flapFrontAngle}deg)`,
                }}
              />

              {closeP > 0.65 ? (
                <div
                  style={{
                    position: 'absolute',
                    left: -boxW / 2,
                    top: -boxD / 2,
                    width: boxW,
                    height: boxD,
                    background: `linear-gradient(135deg, #ffffff 0%, ${boxTopCol} 100%)`,
                    border: '1px solid rgba(0,0,0,0.09)',
                    opacity: clamp((closeP - 0.65) / 0.25),
                    transform: `translateY(${-boxH / 2}px) rotateX(90deg)`,
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'center',
                  }}
                >
                  <div style={{ width: '100%', height: 2.5, background: 'rgba(55,50,44,0.28)' }} />
                </div>
              ) : null}
            </div>
          </div>
        ) : null}

        {/* Out-of-focus foreground deep leaf sweeping across lens during flap close */}
        {showLeafSwipe ? (
          <div
            style={{
              position: 'absolute',
              inset: 0,
              pointerEvents: 'none',
              zIndex: 15,
              transform: `translate(${width * (-0.55 + 1.55 * swipeP)}px, ${height * (0.25 - 0.35 * swipeP)}px) rotate(${-34 + 28 * swipeP}deg)`,
              filter: `blur(${Math.round(height * 0.022)}px)`,
              opacity: Math.sin(swipeP * Math.PI) * 0.85,
            }}
          >
            <svg width={width * 0.72} height={height * 0.92} viewBox="0 0 600 800" style={{ display: 'block' }}>
              <path d="M 80 780 C 120 420, 260 180, 480 40 C 420 260, 340 520, 220 780 Z" fill={P.primary} />
              <path d="M 260 760 C 310 520, 430 340, 580 220 C 520 410, 450 600, 350 760 Z" fill={`color-mix(in srgb, ${P.primary} 76%, #2a3e60)`} />
            </svg>
          </div>
        ) : null}
      </div>
    );
  };

  return (
    <div style={{ position: 'relative', width, height, overflow: 'hidden', background: wallLight }}>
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
