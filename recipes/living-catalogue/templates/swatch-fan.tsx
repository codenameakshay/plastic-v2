// size: 1920x1080 or 1080x1920
// Living Catalogue — Scene 04: Staircase stack of paper colour sheets fanning out, paired with a huge serif stressed word.
// Ends by collapsing the fanned sheets back into a single primary-colour square ready to morph into Scene 05's brand mark.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, width, height, fps = 24 }) {
  const CONFIG = {
    sansFont: 'DM Sans',
    serifFont: 'Cormorant Garamond',
    palette: {
      primary: '#183B7A',
      paper: '#F4F3EF',
      deep: '#B84426',
      warm: '#E8B030',
    },
    leadText: 'mixed fresh',
    heroWord: 'pigment.',
    swatches: [
      { code: '11', name: 'slate', color: '#394D7A' },
      { code: '10', name: 'cobalt', color: null, key: 'primary' },
      { code: '09', name: 'cerulean', color: '#2F6DB5' },
      { code: '08', name: 'teal', color: '#1F7A7A' },
      { code: '07', name: 'sage', color: '#5A8767' },
      { code: '06', name: 'ochre', color: null, key: 'warm' },
      { code: '05', name: 'amber', color: '#DF8B24' },
      { code: '04', name: 'kiln', color: null, key: 'deep' },
      { code: '03', name: 'umber', color: '#7D3B26' },
      { code: '02', name: 'walnut', color: '#4B2E22' },
      { code: '01', name: 'linen', color: '#DDD5C7' },
    ],
    fanStart: 0.00,
    fanDur: 0.44,
    collapseStart: 1.06,
    collapseEnd: 1.292,
    duration: 1.292,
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

  const cycleColors = [
    `color-mix(in srgb, ${P.deep} 65%, ${P.paper})`,
    P.warm,
    P.deep,
    `color-mix(in srgb, ${P.primary} 65%, ${P.warm})`,
    P.primary,
  ];
  const cycleIdx = Math.min(cycleColors.length - 1, Math.floor(clamp((time - 0.06) / 0.42) * cycleColors.length));
  const heroColor = cycleColors[cycleIdx];

  const baseHeroSize = isTall ? Math.round(width * 0.22) : Math.round(height * 0.215);
  const heroFit = Math.round((width * (isTall ? 0.86 : 0.46)) / (Math.max(4, C.heroWord.length) * 0.48));
  const heroSize = Math.min(baseHeroSize, Math.max(54, heroFit));
  const leadSize = Math.round(heroSize * 0.21);

  const isFast = time <= 0.38 || time >= C.collapseStart - 0.04;

  const renderFrame = (t) => {
    const collapseP = easeInOutCubic(clamp((t - C.collapseStart) / Math.max(0.08, C.collapseEnd - C.collapseStart)));
    const textOp = easeOutCubic(clamp((t - 0.05) / 0.18)) * (1 - easeOutCubic(clamp((t - C.collapseStart) / 0.14)));

    // Target collapsed square matching Scene 05 mark-form start geometry!
    const targetSide = isTall ? width * 0.56 : height * 0.62;
    const targetLeft = isTall ? (width - targetSide) / 2 : width * 0.44;
    const targetTop = isTall ? height * 0.30 : height * 0.19;

    const sheetW = isTall ? width * 0.42 : width * 0.24;
    const sheetH = isTall ? height * 0.56 : height * 0.84;
    const n = C.swatches.length;

    return (
      <div style={{ position: 'relative', width, height, overflow: 'hidden', background: P.paper }}>
        {/* Top-left editorial header */}
        <div
          style={{
            position: 'absolute',
            left: isTall ? width * 0.08 : width * 0.055,
            top: isTall ? height * 0.09 : height * 0.085,
            opacity: textOp,
            transform: `translateY(${(1 - easeOutCubic(clamp(t / 0.24))) * 22}px)`,
            zIndex: 20,
          }}
        >
          <div
            style={{
              color: P.deep,
              fontFamily: `"${C.sansFont}", Inter, sans-serif`,
              fontWeight: 500,
              fontSize: leadSize,
              letterSpacing: '-0.01em',
              marginLeft: Math.round(heroSize * 0.04),
              marginBottom: Math.round(heroSize * 0.01),
            }}
          >
            {C.leadText}
          </div>
          <div
            style={{
              color: heroColor,
              fontFamily: `"${C.serifFont}", Inter, serif`,
              fontWeight: 500,
              fontSize: heroSize,
              lineHeight: 0.96,
              letterSpacing: '-0.03em',
            }}
          >
            {C.heroWord}
          </div>
        </div>

        {/* Stepped paper sheets fanning upward-right, then collapsing into primary square */}
        {C.swatches.map((sw, idx) => {
          const orderFromFront = n - 1 - idx;
          const fanP = easeOutCubic(clamp((t - C.fanStart - orderFromFront * 0.022) / C.fanDur));
          const fill = sw.key ? P[sw.key] : sw.color;

          const stepX = isTall ? width * 0.050 : width * 0.049;
          const stepY = isTall ? height * 0.030 : height * 0.045;
          const baseLeft = isTall ? width * 0.04 : width * 0.21;
          const baseTop = isTall ? height * 0.66 : height * 0.72;

          const fannedLeft = baseLeft + (n - 1 - idx) * stepX;
          const fannedTop = baseTop - (n - 1 - idx) * stepY;

          const enterLeft = fannedLeft + (1 - fanP) * width * 0.36;
          const enterTop = fannedTop + (1 - fanP) * height * 0.24;

          const curLeft = enterLeft + (targetLeft - enterLeft) * collapseP;
          const curTop = enterTop + (targetTop - enterTop) * collapseP;
          const curW = sheetW + (targetSide - sheetW) * collapseP;
          const curH = sheetH + (targetSide - sheetH) * collapseP;

          const isPrimary = sw.key === 'primary';
          const op = collapseP > 0.78 && !isPrimary ? clamp(1 - (collapseP - 0.78) / 0.16) : 1;
          const zIdx = isPrimary && collapseP > 0.45 ? 18 : idx + 2;

          return (
            <div
              key={sw.code}
              style={{
                position: 'absolute',
                left: curLeft,
                top: curTop,
                width: curW,
                height: curH,
                background: fill,
                opacity: op,
                zIndex: zIdx,
                boxShadow: collapseP < 0.7 ? '0 -3px 14px rgba(0,0,0,0.08)' : 'none',
              }}
            >
              {collapseP < 0.35 ? (
                <div
                  style={{
                    display: 'flex',
                    justifyContent: 'space-between',
                    padding: `${Math.round(height * 0.008)}px ${Math.round(width * 0.009)}px`,
                    fontFamily: `"${C.sansFont}", Inter, sans-serif`,
                    fontSize: Math.max(10, Math.round(height * 0.012)),
                    fontWeight: 500,
                    color: sw.key === 'warm' || sw.code === '01' ? P.primary : 'rgba(255,255,255,0.86)',
                    opacity: 1 - collapseP / 0.35,
                  }}
                >
                  <span>{sw.code}</span>
                  <span>{sw.name}</span>
                </div>
              ) : null}
            </div>
          );
        })}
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
