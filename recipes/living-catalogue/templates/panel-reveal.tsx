// size: 1920x1080 or 1080x1920
// Living Catalogue — Scene 03: Four colour panels opening like shutters, with oversized cut-out objects
// dropping, turning, floating, and deliberately crossing the panel boundaries for tactile depth.
// Adapts to 4 vertical columns at 16:9 and a 2x2 architectural window grid at 9:16.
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
    // Every panel's words fit the object shown in that panel (lamp -> rewiring, brass jug -> old brass,
    // wooden table -> oiling walnut, wooden chair -> built to stay). xBreakFrac lets objects cross panel seams!
    panels: [
      { bgKey: 'deep', textKey: 'paper', label: 'rewiring', openAt: 0.00, objAt: 0.14, asset: 'p1', objScale: 1.24, xBreakFrac: 0.16, baseTilt: -6, spinRate: 4.2, filter: 'saturate(1.12) contrast(1.06)' },
      { bgKey: 'paper', textKey: 'primary', label: 'old brass', openAt: 0.22, objAt: 0.86, asset: 'p2', objScale: 1.28, xBreakFrac: 0.18, baseTilt: 7, spinRate: -4.8, filter: 'contrast(1.08) brightness(1.06) saturate(1.10)' },
      { bgKey: 'primary', textKey: 'paper', label: 'oiling walnut', openAt: 0.44, objAt: 1.66, asset: 'p3', objScale: 1.36, xBreakFrac: -0.10, baseTilt: -6, spinRate: 4.5, filter: 'contrast(1.06) brightness(1.04)' },
      { bgKey: 'warm', textKey: 'primary', label: 'built to stay.', openAt: 0.66, objAt: 2.42, asset: 'p4', objScale: 1.40, xBreakFrac: 0.18, baseTilt: 8, spinRate: -5.5, filter: 'contrast(1.08) brightness(1.06)' },
    ],
    exitStart: 3.16,
    exitEnd: 3.542,
    duration: 3.542,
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
  const easeOutBack = (x) => {
    const t = clamp(x);
    const c1 = 1.38;
    const c3 = c1 + 1;
    return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2);
  };

  const isFast = time <= 0.75 || time >= C.exitStart - 0.04;
  const labelSize = isTall ? Math.round(width * 0.048) : Math.round(height * 0.032);
  const fitPanelLabel = (lbl, panelW) => {
    const len = String(lbl || '').length;
    if (len <= 16) return labelSize;
    return Math.max(18, Math.min(labelSize, Math.floor((panelW * 0.88) / (len * 0.54))));
  };

  const renderFrame = (t) => {
    const exitP = easeInCubic(clamp((t - C.exitStart) / Math.max(0.08, C.exitEnd - C.exitStart)));
    const groupShiftX = -width * 1.08 * exitP;

    if (isTall) {
      const cw = width / 2;
      const ch = height / 2;
      return (
        <div style={{ position: 'relative', width, height, overflow: 'hidden', background: P.paper }}>
          <div style={{ position: 'absolute', inset: 0, transform: `translateX(${groupShiftX}px)` }}>
            {/* Colour panels layer */}
            {C.panels.map((pan, i) => {
              const col = i % 2;
              const row = Math.floor(i / 2);
              const openP = easeOutCubic(clamp((t - pan.openAt) / 0.36));
              return (
                <div
                  key={`bg${i}`}
                  style={{
                    position: 'absolute',
                    left: col * cw,
                    top: row * ch,
                    width: cw + 1,
                    height: ch + 1,
                    background: P[pan.bgKey],
                    transform: `translateY(${(1 - openP) * 90}px)`,
                    opacity: clamp(openP * 2),
                    zIndex: 1,
                  }}
                >
                  <div
                    style={{
                      position: 'absolute',
                      top: ch * 0.12,
                      left: 0,
                      right: 0,
                      padding: '0 16px',
                      boxSizing: 'border-box',
                      textAlign: 'center',
                      color: P[pan.textKey],
                      fontFamily: `"${C.font}", Inter, sans-serif`,
                      fontWeight: 500,
                      fontSize: fitPanelLabel(pan.label, cw),
                      opacity: easeOutCubic(clamp((t - pan.objAt + 0.12) / 0.25)),
                      transform: `translateY(${(1 - easeOutCubic(clamp((t - pan.objAt + 0.12) / 0.25))) * 16}px)`,
                    }}
                  >
                    {pan.label}
                  </div>
                </div>
              );
            })}
            {/* Floating oversized objects rendered ABOVE all panels so they break edges cleanly! */}
            {C.panels.map((pan, i) => {
              const col = i % 2;
              const row = Math.floor(i / 2);
              const objP = clamp((t - pan.objAt) / 0.44);
              if (objP <= 0) return null;
              const dropE = easeOutBack(objP);
              const age = Math.max(0, t - pan.objAt);
              const floatY = Math.sin(age * 2.6 + i) * 10 * easeOutCubic(objP);
              const tilt = (1 - easeOutCubic(objP)) * (pan.baseTilt * 2.2) + pan.baseTilt * 0.35 + Math.sin(age * 2.1 + i) * Math.abs(pan.spinRate);
              const assetEntry = assets[pan.asset];
              const maxObjW = cw * 0.94 * (pan.objScale || 1.2);
              const maxObjH = ch * 0.62 * (pan.objScale || 1.2);
              const cx = col * cw + cw * (0.50 + (pan.xBreakFrac || 0) * 0.45);
              const cy = row * ch + ch * 0.60;

              return (
                <div
                  key={`obj${i}`}
                  style={{
                    position: 'absolute',
                    left: cx - maxObjW / 2,
                    top: cy - maxObjH / 2,
                    width: maxObjW,
                    height: maxObjH,
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'center',
                    transform: `translateY(${(1 - dropE) * -ch * 0.42 + floatY}px) rotate(${tilt}deg) scale(${0.75 + 0.25 * easeOutCubic(objP)})`,
                    opacity: easeOutCubic(clamp(objP * 2.2)),
                    zIndex: 10 + i,
                    pointerEvents: 'none',
                  }}
                >
                  {assetEntry && assetEntry.url ? (
                    <img
                      src={assetEntry.url}
                      style={{
                        maxWidth: maxObjW,
                        maxHeight: maxObjH,
                        objectFit: 'contain',
                        filter: `${pan.filter || ''} drop-shadow(12px 20px 22px rgba(0,0,0,0.30))`,
                      }}
                    />
                  ) : (
                    <div style={{ width: maxObjW * 0.55, height: maxObjH * 0.55, borderRadius: 18, background: P[pan.textKey], opacity: 0.7 }} />
                  )}
                </div>
              );
            })}
          </div>
        </div>
      );
    }

    // 16:9: 4 vertical panels opening accordion-style from right to left
    const open0 = easeOutCubic(clamp((t - C.panels[0].openAt) / 0.34));
    const open1 = easeOutCubic(clamp((t - C.panels[1].openAt) / 0.38));
    const open2 = easeOutCubic(clamp((t - C.panels[2].openAt) / 0.38));
    const open3 = easeOutCubic(clamp((t - C.panels[3].openAt) / 0.38));
    const weights = [0.4 + 0.6 * open0, open1, open2, open3];
    const sumW = weights.reduce((a, b) => a + b, 0.001);
    const widths = weights.map((w) => (w / sumW) * width);
    const lefts = [0, widths[0], widths[0] + widths[1], widths[0] + widths[1] + widths[2]];

    return (
      <div style={{ position: 'relative', width, height, overflow: 'hidden', background: P.paper }}>
        <div style={{ position: 'absolute', inset: 0, transform: `translateX(${groupShiftX}px)` }}>
          {/* Base colour panels + labels */}
          {C.panels.map((pan, i) => {
            const pw = widths[i];
            const pl = lefts[i];
            if (pw < 1) return null;
            const labelP = easeOutCubic(clamp((t - (pan.objAt - 0.14)) / 0.28));
            return (
              <div
                key={`bg${i}`}
                style={{
                  position: 'absolute',
                  left: pl,
                  top: 0,
                  width: pw + 2,
                  height,
                  background: P[pan.bgKey],
                  zIndex: i + 1,
                }}
              >
                <div
                  style={{
                    position: 'absolute',
                    top: height * 0.22,
                    left: 0,
                    width: pw,
                    padding: '0 12px',
                    boxSizing: 'border-box',
                    textAlign: 'center',
                    color: P[pan.textKey],
                    fontFamily: `"${C.font}", Inter, sans-serif`,
                    fontWeight: 500,
                    fontSize: fitPanelLabel(pan.label, width / 4),
                    letterSpacing: '-0.01em',
                    opacity: labelP,
                    transform: `translateY(${(1 - labelP) * 16}px)`,
                    whiteSpace: 'nowrap',
                  }}
                >
                  {pan.label}
                </div>
              </div>
            );
          })}

          {/* Oversized cut-out objects rendered in foreground layer so they boldly cross adjacent panel seams! */}
          {C.panels.map((pan, i) => {
            const pw = widths[i];
            const pl = lefts[i];
            const objP = clamp((t - pan.objAt) / 0.46);
            if (pw < 1 || objP <= 0) return null;
            const dropE = easeOutBack(objP);
            const age = Math.max(0, t - pan.objAt);
            const settleY = Math.sin(age * 2.4 + i * 1.4) * 12 * easeOutCubic(objP);
            const rot = (1 - easeOutCubic(objP)) * (pan.baseTilt * 2.2) + pan.baseTilt * 0.4 + Math.sin(age * 1.9 + i) * (pan.spinRate || 4.5);
            const breathe = 1 + 0.025 * Math.sin(age * 2.2 + i);
            const assetEntry = assets[pan.asset];
            const boxW = (width / 4) * 1.12 * (pan.objScale || 1.25);
            const boxH = height * 0.48 * (pan.objScale || 1.25);
            const centerX = pl + pw * (0.50 + (pan.xBreakFrac || 0));

            return (
              <div
                key={`obj${i}`}
                style={{
                  position: 'absolute',
                  left: centerX - boxW / 2,
                  top: height * 0.40,
                  width: boxW,
                  height: boxH,
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'center',
                  transform: `translateY(${(1 - dropE) * -height * 0.36 + settleY}px) rotate(${rot}deg) scale(${(0.76 + 0.24 * easeOutCubic(objP)) * breathe})`,
                  opacity: easeOutCubic(clamp(objP * 2.4)),
                  zIndex: 12 + i,
                  pointerEvents: 'none',
                }}
              >
                {assetEntry && assetEntry.url ? (
                  <img
                    src={assetEntry.url}
                    style={{
                      maxWidth: boxW,
                      maxHeight: boxH,
                      objectFit: 'contain',
                      filter: `${pan.filter || ''} drop-shadow(${Math.round(height * 0.016)}px ${Math.round(height * 0.024)}px ${Math.round(height * 0.028)}px rgba(0,0,0,0.30))`,
                    }}
                  />
                ) : (
                  <div style={{ width: boxW * 0.55, height: boxH * 0.55, borderRadius: 20, background: P[pan.textKey], opacity: 0.75 }} />
                )}
              </div>
            );
          })}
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
