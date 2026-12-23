// size: 1920x1080 or 1080x1920
// Living Catalogue — Scene 09: Two interactive-style product catalogue pages with curved colour fields,
// bold uppercase geometric sans headlines, CONFIG.mark inline badge, swatch dots, CTA pill, and oversized
// cut-out hero objects that break past the curved arc edge while floating and turning gently.
// Feathered curved wipe transitions Page 1 -> Page 2 with zero stair-step banding; vertical whip-down exits into Scene 10.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, width, height, assets = {}, fps = 24 }) {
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
    page1: {
      lines: ['KILN LAMP', 'REWIRED STONE', 'READY TO GLOW'],
      designer: 'Mended by Henrik Holm',
      cta: 'ADD TO CART',
      asset: 'prod1',
      swatches: ['primary', 'deep', 'warm', 'paper'],
      activeSwatch: 1,
      pageDot: 1,
      heroBoost: 1.38,
      tiltDeg: -4.0,
    },
    page2: {
      lines: ['ALDER VESSEL', 'KILN-FIRED CLAY', 'BUILT TO KEEP'],
      designer: 'Restored by Nadia Okafor',
      cta: 'ADD TO CART',
      asset: 'prod2',
      swatches: ['deep', 'paper', 'warm', 'primary'],
      activeSwatch: 1,
      pageDot: 2,
      imgFilter: 'sepia(0.85) saturate(3.2) hue-rotate(-24deg) brightness(1.06) contrast(1.10)',
      heroBoost: 1.66,
      tiltDeg: 6.5,
    },
    clickSwatchAt: 2.08,
    wipeStart: 2.78,
    wipeEnd: 3.16,
    whipOutStart: 4.50,
    whipOutEnd: 4.708,
    duration: 4.708,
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
  const easeOutBack = (x) => {
    const t = clamp(x);
    const c1 = 1.25;
    const c3 = c1 + 1;
    return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2);
  };

  const renderPage = (pg, inverted, localT, clickP) => {
    const bg = inverted ? P.primary : P.paper;
    const arcBg = inverted ? P.paper : P.warm;
    const titleCol = inverted ? '#FFFFFF' : P.primary;
    const subCol = inverted ? P.warm : P.deep;
    const btnBg = inverted ? P.warm : P.deep;
    const btnInk = inverted ? P.primary : '#FFFFFF';
    const dotInk = inverted ? '#FFFFFF' : P.primary;

    const maxLineChars = pg.lines.reduce(
      (m, s, idx) => Math.max(m, s.length + (idx === 0 ? 3 : 0) + (idx === pg.lines.length - 1 ? 2 : 0)),
      12
    );
    const baseHead = isTall ? Math.round(width * 0.092) : Math.round(height * 0.080);
    const fitHead = Math.round((width * (isTall ? 0.86 : 0.48)) / (maxLineChars * 0.62));
    const headSize = Math.min(baseHead, Math.max(34, fitHead));
    const subSize = Math.max(16, Math.round(headSize * 0.25));
    const btnSize = Math.max(16, Math.round(headSize * 0.23));

    const arcEnter = easeOutCubic(clamp(localT / 0.44));
    const objEnter = easeOutBack(clamp((localT - 0.12) / 0.48));
    const objFloat = Math.sin(localT * 2.2) * 10;
    const objRot = (pg.tiltDeg || 0) * 0.5 + Math.sin(localT * 1.8) * 3.2;

    // Corner arc stays cleanly in bottom-right so left typography stays crisp while hero objects boldly cross its edge!
    const arcR = (isTall ? width * 0.64 : height * 0.66) * (0.35 + 0.65 * arcEnter);

    const assetEntry = assets[pg.asset];
    const prodBoost = pg.heroBoost || 1.25;
    const prodW = (isTall ? width * 0.72 : width * 0.42) * prodBoost;
    const prodH = (isTall ? height * 0.44 : height * 0.80) * prodBoost;

    const activeIdx = !inverted && clickP > 0.5 ? 0 : pg.activeSwatch;

    return (
      <div style={{ position: 'relative', width, height, overflow: 'hidden', background: bg }}>
        {/* Giant curved corner colour field */}
        <div
          style={{
            position: 'absolute',
            right: isTall ? -arcR * 0.46 : -arcR * 0.62,
            bottom: isTall ? -arcR * 0.56 : -arcR * 0.60,
            width: arcR * 2,
            height: arcR * 2,
            borderRadius: '50%',
            background: arcBg,
            zIndex: 2,
          }}
        />

        {/* Editorial product header & controls */}
        <div
          style={{
            position: 'absolute',
            left: isTall ? width * 0.08 : width * 0.055,
            top: isTall ? height * 0.08 : height * 0.11,
            width: isTall ? width * 0.84 : width * 0.52,
            zIndex: 6,
          }}
        >
          {pg.lines.map((ln, li) => {
            const lp = easeOutCubic(clamp((localT - 0.08 - li * 0.16) / 0.26));
            return (
              <div
                key={li}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: Math.round(headSize * 0.24),
                  opacity: lp,
                  transform: `translateY(${(1 - lp) * 20}px)`,
                  marginBottom: Math.round(headSize * 0.05),
                }}
              >
                {li === 0 ? (
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: Math.round(headSize * 0.14) }}>
                    <svg width={Math.round(headSize * 0.64)} height={Math.round(headSize * 0.64)} viewBox={C.mark.viewBox} style={{ display: 'block' }}>
                      <path d={C.mark.path} fill={inverted ? P.warm : P.deep} fillRule="evenodd" />
                    </svg>
                    <svg width={Math.round(headSize * 0.52)} height={Math.round(headSize * 0.52)} viewBox="0 0 40 40" style={{ display: 'block' }}>
                      <circle cx={20} cy={20} r={16} fill={inverted ? P.paper : P.primary} />
                    </svg>
                  </span>
                ) : null}
                <span
                  style={{
                    color: titleCol,
                    fontFamily: `"${C.font}", Inter, sans-serif`,
                    fontWeight: 700,
                    fontSize: headSize,
                    lineHeight: 1.04,
                    letterSpacing: '-0.02em',
                    whiteSpace: 'nowrap',
                  }}
                >
                  {ln}
                </span>
                {li === pg.lines.length - 1 ? (
                  <svg width={Math.round(headSize * 1.05)} height={Math.round(headSize * 0.65)} viewBox="0 0 72 44" style={{ display: 'block', marginLeft: 4 }}>
                    <line x1={4} y1={22} x2={60} y2={22} stroke={subCol} style={{ strokeWidth: 3.5, strokeLinecap: 'round' }} />
                    <polyline points="46,10 60,22 46,34" fill="none" stroke={subCol} style={{ strokeWidth: 3.5, strokeLinecap: 'round', strokeLinejoin: 'round' }} />
                  </svg>
                ) : null}
              </div>
            );
          })}

          {/* Craftsperson repair credit */}
          <div
            style={{
              marginTop: Math.round(headSize * 0.24),
              color: subCol,
              fontFamily: `"${C.font}", Inter, sans-serif`,
              fontWeight: 500,
              fontSize: subSize,
              opacity: easeOutCubic(clamp((localT - 0.50) / 0.24)),
            }}
          >
            {pg.designer}
          </div>

          {/* Interactive colour swatch dots */}
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              gap: Math.round(headSize * 0.24),
              marginTop: Math.round(headSize * 0.34),
              opacity: easeOutCubic(clamp((localT - 0.62) / 0.24)),
            }}
          >
            {pg.swatches.map((sw, si) => {
              const isAct = si === activeIdx;
              const pulse = !inverted && si === 0 && clickP > 0 && clickP < 1 ? 1 + 0.25 * Math.sin(clickP * Math.PI) : 1;
              return (
                <div
                  key={si}
                  style={{
                    width: Math.round(headSize * 0.28),
                    height: Math.round(headSize * 0.28),
                    borderRadius: '50%',
                    background: P[sw] || sw,
                    border: isAct ? `3px solid ${titleCol}` : `1.5px solid rgba(0,0,0,0.22)`,
                    boxSizing: 'border-box',
                    transform: `scale(${pulse})`,
                  }}
                />
              );
            })}
          </div>

          {/* ADD TO CART pill + circular plus icon */}
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              gap: Math.round(headSize * 0.18),
              marginTop: Math.round(headSize * 0.36),
              opacity: easeOutCubic(clamp((localT - 0.76) / 0.24)),
              transform: `translateY(${(1 - easeOutCubic(clamp((localT - 0.76) / 0.24))) * 14}px)`,
            }}
          >
            <div
              style={{
                background: btnBg,
                color: btnInk,
                fontFamily: `"${C.font}", Inter, sans-serif`,
                fontWeight: 700,
                fontSize: btnSize,
                letterSpacing: '0.06em',
                padding: `${Math.round(btnSize * 0.55)}px ${Math.round(btnSize * 1.35)}px`,
                borderRadius: 999,
              }}
            >
              {pg.cta}
            </div>
            <div
              style={{
                width: Math.round(btnSize * 2.15),
                height: Math.round(btnSize * 2.15),
                borderRadius: '50%',
                background: btnBg,
                color: btnInk,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                fontFamily: `"${C.font}", Inter, sans-serif`,
                fontWeight: 700,
                fontSize: Math.round(btnSize * 1.2),
              }}
            >
              +
            </div>
          </div>
        </div>

        {/* Oversized hero cut-out product breaking boldly across the curved colour arc edge! */}
        <div
          style={{
            position: 'absolute',
            right: isTall ? (width - prodW) / 2 : (inverted ? width * 0.11 : width * 0.09),
            bottom: isTall ? height * 0.06 : (inverted ? height * 0.12 : -height * 0.01),
            width: prodW,
            height: prodH,
            display: 'flex',
            alignItems: 'flex-end',
            justifyContent: 'center',
            zIndex: 5,
            transform: `translateY(${(1 - objEnter) * height * 0.26 + objFloat}px) rotate(${objRot}deg) scale(${0.86 + 0.14 * easeOutCubic(clamp((localT - 0.12) / 0.44))})`,
            opacity: easeOutCubic(clamp((localT - 0.08) / 0.24)),
          }}
        >
          {assetEntry && assetEntry.url ? (
            <img
              src={assetEntry.url}
              style={{
                maxWidth: prodW,
                maxHeight: prodH,
                objectFit: 'contain',
                filter: `${pg.imgFilter || 'contrast(1.05) brightness(1.04)'} drop-shadow(${Math.round(height * 0.018)}px ${Math.round(height * 0.024)}px ${Math.round(height * 0.034)}px rgba(0,0,0,0.30))`,
              }}
            />
          ) : (
            <div style={{ width: prodW * 0.6, height: prodH * 0.72, borderRadius: 36, background: titleCol, opacity: 0.8 }} />
          )}
        </div>

        {/* Bottom carousel pager */}
        <div
          style={{
            position: 'absolute',
            left: isTall ? 0 : width * 0.055,
            right: isTall ? 0 : 'auto',
            bottom: isTall ? height * 0.035 : height * 0.05,
            display: 'flex',
            alignItems: 'center',
            justifyContent: isTall ? 'center' : 'flex-start',
            gap: 14,
            color: dotInk,
            fontFamily: `"${C.font}", Inter, sans-serif`,
            fontSize: Math.max(14, Math.round(height * 0.018)),
            zIndex: 8,
            opacity: easeOutCubic(clamp((localT - 0.35) / 0.24)),
          }}
        >
          <span style={{ opacity: 0.55 }}>&lsaquo;</span>
          {[1, 2, 3].map((d) => (
            <span
              key={d}
              style={{
                width: d === pg.pageDot ? 10 : 7,
                height: d === pg.pageDot ? 10 : 7,
                borderRadius: '50%',
                background: d === pg.pageDot ? dotInk : 'transparent',
                border: `1.5px solid ${dotInk}`,
                display: 'inline-block',
              }}
            />
          ))}
          <span style={{ opacity: 0.55 }}>&rsaquo;</span>
        </div>
      </div>
    );
  };

  const isWiping = time >= C.wipeStart - 0.04 && time <= C.wipeEnd + 0.04;
  const isWhipping = time >= C.whipOutStart - 0.04;

  const renderFrame = (t) => {
    const wipeRaw = clamp((t - C.wipeStart) / Math.max(0.10, C.wipeEnd - C.wipeStart));
    const wipeP = easeInOutCubic(wipeRaw);
    const whipP = easeInCubic(clamp((t - C.whipOutStart) / Math.max(0.06, C.whipOutEnd - C.whipOutStart)));
    const clickP = clamp((t - C.clickSwatchAt) / 0.30);

    const roomPeekBg = `color-mix(in srgb, ${P.paper} 55%, #f4f2ec)`;

    if (wipeP >= 1) {
      return (
        <div style={{ position: 'relative', width, height, overflow: 'hidden', background: roomPeekBg }}>
          <div style={{ position: 'absolute', inset: 0, transform: `translateY(${height * 1.12 * whipP}px)` }}>
            {renderPage(C.page2, true, t - C.wipeEnd + 0.16, 0)}
          </div>
        </div>
      );
    }

    // Feathered radial mask wipe (zero stair-stepping across curved page change!)
    const maxR = Math.hypot(width, height) * 1.22;
    const featherPx = Math.round(height * 0.18 * Math.sin(wipeP * Math.PI));
    const innerR = Math.round(maxR * wipeP);
    const outerR = innerR + featherPx;
    const maskVal = `radial-gradient(circle at ${Math.round(width * 1.05)}px ${Math.round(height * 0.55)}px, #000 ${innerR}px, transparent ${outerR}px)`;

    return (
      <div style={{ position: 'relative', width, height, overflow: 'hidden', background: P.paper }}>
        <div style={{ position: 'absolute', inset: 0 }}>
          {renderPage(C.page1, false, t, clickP)}
        </div>
        {wipeP > 0 ? (
          <div
            style={{
              position: 'absolute',
              inset: 0,
              WebkitMaskImage: maskVal,
              maskImage: maskVal,
              zIndex: 20,
            }}
          >
            {renderPage(C.page2, true, Math.max(0, t - C.wipeStart), 0)}
          </div>
        ) : null}
      </div>
    );
  };

  return (
    <div style={{ position: 'relative', width, height, overflow: 'hidden', background: P.paper }}>
      <MotionBlur
        time={time}
        fps={fps || 24}
        shutter={isWiping ? 120 : isWhipping ? 180 : 0}
        samples={isWiping ? 28 : isWhipping ? 18 : 1}
        render={renderFrame}
      />
    </div>
  );
}
