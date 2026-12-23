// size: 1920x1080 or 1080x1920
// Living Catalogue — Scene 01: Inline-object kinetic sentence on full-bleed primary colour.
// Bright, simple cut-out objects and the brand mark (from CONFIG.mark) sit between words at full line height,
// popping in on voice cadence with lively motion, then sweeping smoothly left with MotionBlur into Scene 02.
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
    // Brand mark geometry (0..100 viewBox) shared across all scenes; default: Marrow split joinery ring.
    mark: {
      viewBox: '0 0 100 100',
      path: 'M 31.3 92.0 A 46 46 0 1 1 68.7 92.0 L 59.8 71.9 A 24 24 0 1 0 40.2 71.9 Z',
    },
    // Tokens appear sequentially in reading flow; type: 'word' | 'mark' | 'burst' | 'leaf' | 'obj'
    // Three bright, simple cut-out objects sit at full line height so each reads clearly at a glance.
    tokens: [
      { type: 'mark', at: 0.03 },
      { type: 'word', text: 'Oak', at: 0.07 },
      { type: 'word', text: 'tables', at: 0.40 },
      { type: 'obj', asset: 'obj1', at: 0.66, scale: 1.18 },
      { type: 'word', text: 'outlive', at: 0.88 },
      { type: 'word', text: 'one', at: 1.35 },
      { type: 'word', text: 'kitchen,', at: 1.56 },
      { type: 'obj', asset: 'obj2', at: 1.96, scale: 1.16 },
      { type: 'word', text: 'and', at: 2.30 },
      { type: 'word', text: 'a', at: 2.50 },
      { type: 'word', text: 'mended', at: 2.60 },
      { type: 'burst', at: 2.84 },
      { type: 'word', text: 'chair', at: 2.98 },
      { type: 'word', text: 'stays', at: 3.30 },
      { type: 'word', text: 'true.', at: 3.70 },
      { type: 'obj', asset: 'obj3', at: 3.86, scale: 1.14 },
    ],
    // Line breaks for 16:9 (3 balanced compact lines) and 9:16 (5 readable lines inside safe margins)
    lineBreaksWide: [5, 11],
    lineBreaksTall: [3, 7, 10, 13],
    exitStart: 4.18,
    exitEnd: 4.583,
    duration: 4.583,
  };

  const C = CONFIG;
  const P = C.palette;
  const isTall = height > width;
  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const easeOutBack = (x) => {
    const t = clamp(x);
    const c1 = 1.45;
    const c3 = c1 + 1;
    return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2);
  };
  const easeInCubic = (x) => {
    const t = clamp(x);
    return t * t * t;
  };
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x), 3);

  const breaks = isTall ? C.lineBreaksTall : C.lineBreaksWide;
  const lines = [];
  let startIdx = 0;
  for (let i = 0; i <= breaks.length; i++) {
    const endIdx = i < breaks.length ? breaks[i] : C.tokens.length;
    if (startIdx < C.tokens.length) {
      lines.push(C.tokens.slice(startIdx, endIdx));
    }
    startIdx = endIdx;
  }

  // Adaptive font size so long words never clip horizontally while keeping bold display scale
  const maxCharsInLine = lines.reduce((mx, ln) => {
    const chars = ln.reduce((s, tk) => s + (tk.type === 'word' ? tk.text.length + 0.9 : 2.6), 0);
    return Math.max(mx, chars);
  }, 14);
  const baseFontSize = isTall ? Math.round(width * 0.102) : Math.round(height * 0.112);
  const fitFontSize = Math.round((width * 0.90) / (maxCharsInLine * 0.50));
  const fontSize = Math.min(baseFontSize, Math.max(36, fitFontSize));
  const lineH = Math.round(fontSize * 1.18);
  const gapPx = Math.round(fontSize * 0.28);

  const renderInlineGlyph = (tk, idx, localT) => {
    const p = clamp((localT - tk.at) / 0.24);
    if (p <= 0) return null;
    const sc = easeOutBack(p);
    const op = easeOutCubic(clamp((localT - tk.at) / 0.14));
    const yOff = (1 - easeOutCubic(p)) * fontSize * 0.22;
    const bob = Math.sin((localT - tk.at) * 2.5 + idx) * (fontSize * 0.04) * easeOutCubic(clamp((localT - tk.at - 0.18) / 0.36));

    if (tk.type === 'word') {
      return (
        <span
          key={idx}
          style={{
            display: 'inline-block',
            color: P.paper,
            fontFamily: `"${C.font}", Inter, sans-serif`,
            fontWeight: 500,
            fontSize,
            lineHeight: 1.14,
            letterSpacing: '-0.02em',
            opacity: op,
            transform: `translateY(${yOff}px) scale(${0.86 + 0.14 * sc})`,
            transformOrigin: 'center bottom',
            whiteSpace: 'nowrap',
          }}
        >
          {tk.text}
        </span>
      );
    }

    if (tk.type === 'mark') {
      const sz = Math.round(lineH * 0.88);
      const rot = Math.sin((localT - tk.at) * 2.0) * 6;
      return (
        <span
          key={idx}
          style={{
            display: 'inline-flex',
            alignItems: 'center',
            justifyContent: 'center',
            width: sz,
            height: lineH,
            opacity: op,
            transform: `translateY(${yOff + bob}px) scale(${sc}) rotate(${rot}deg)`,
          }}
        >
          <svg width={sz} height={sz} viewBox={C.mark.viewBox} style={{ display: 'block' }}>
            <path d={C.mark.path} fill={P.warm} fillRule="evenodd" />
          </svg>
        </span>
      );
    }

    if (tk.type === 'burst') {
      const sz = Math.round(lineH * 0.78);
      const rot = (localT - tk.at) * 28;
      return (
        <span
          key={idx}
          style={{
            display: 'inline-flex',
            alignItems: 'center',
            justifyContent: 'center',
            width: sz,
            height: lineH,
            opacity: op,
            transform: `translateY(${yOff}px) scale(${sc}) rotate(${rot}deg)`,
          }}
        >
          <svg width={sz} height={sz} viewBox="0 0 60 60" style={{ display: 'block' }}>
            {[0, 30, 60, 90, 120, 150].map((deg) => (
              <rect
                key={deg}
                x={25}
                y={6}
                width={10}
                height={48}
                rx={5}
                fill={P.warm}
                transform={`rotate(${deg} 30 30)`}
              />
            ))}
          </svg>
        </span>
      );
    }

    if (tk.type === 'leaf') {
      const sz = Math.round(lineH * 0.78);
      return (
        <span
          key={idx}
          style={{
            display: 'inline-flex',
            alignItems: 'center',
            justifyContent: 'center',
            width: sz,
            height: lineH,
            opacity: op,
            transform: `translateY(${yOff + bob}px) scale(${sc}) rotate(${Math.sin(localT * 3) * 6}deg)`,
          }}
        >
          <svg width={sz} height={sz} viewBox="0 0 54 54" style={{ display: 'block' }}>
            <path d="M 8 34 C 14 14, 36 10, 48 16 C 44 34, 26 44, 8 34 Z" fill={P.warm} />
          </svg>
        </span>
      );
    }

    // Bright, simple cut-out object standing at full line height (reads unmistakably on bold colour field!)
    const assetEntry = tk.asset ? assets[tk.asset] : null;
    const objH = Math.round(lineH * (tk.scale || 1.15));
    const objW = Math.round(objH * 1.06);
    const tilt = (idx % 2 === 0 ? -1 : 1) * 4 + Math.sin(localT * 2.4 + idx) * 5;
    return (
      <span
        key={idx}
        style={{
          display: 'inline-flex',
          alignItems: 'center',
          justifyContent: 'center',
          width: objW,
          height: lineH,
          overflow: 'visible',
          opacity: op,
          transform: `translateY(${yOff + bob}px) scale(${sc}) rotate(${tilt}deg)`,
        }}
      >
        {assetEntry && assetEntry.url ? (
          <img
            src={assetEntry.url}
            style={{
              maxWidth: objW,
              maxHeight: objH,
              objectFit: 'contain',
              filter: `brightness(1.12) contrast(1.06) saturate(1.08) drop-shadow(${Math.round(objH * 0.05)}px ${Math.round(objH * 0.08)}px ${Math.round(objH * 0.11)}px rgba(0,0,0,0.34))`,
            }}
          />
        ) : (
          <svg width={objH * 0.85} height={objH * 0.85} viewBox="0 0 64 64" style={{ display: 'block' }}>
            <rect x={12} y={20} width={40} height={24} rx={8} fill={P.paper} />
            <rect x={18} y={44} width={6} height={12} rx={2} fill={P.warm} />
            <rect x={40} y={44} width={6} height={12} rx={2} fill={P.warm} />
          </svg>
        )}
      </span>
    );
  };

  const isExiting = time >= C.exitStart - 0.04;

  const renderContent = (t) => {
    const exitP = easeInCubic(clamp((t - C.exitStart) / Math.max(0.08, C.exitEnd - C.exitStart)));
    const pushZoom = 1 + 0.055 * easeOutCubic(clamp(t / C.exitStart));
    const tx = -width * 1.12 * exitP;
    const visibleLines = lines.filter((ln) => ln.some((tk) => t >= tk.at)).length;
    const totalLines = lines.length;
    const verticalCenterBias = (totalLines - Math.max(1, visibleLines)) * fontSize * 0.34;
    const paperEdgeW = exitP > 0.72 ? width * 0.14 * ((exitP - 0.72) / 0.28) : 0;

    return (
      <div style={{ position: 'relative', width, height, overflow: 'hidden', background: P.primary }}>
        <div
          style={{
            position: 'absolute',
            inset: 0,
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            justifyContent: 'center',
            gap: Math.round(fontSize * 0.30),
            padding: `0 ${Math.round(width * 0.05)}px`,
            transform: `translate(${tx}px, ${verticalCenterBias}px) scale(${pushZoom})`,
          }}
        >
          {lines.map((ln, li) => {
            const anyShown = ln.some((tk) => t >= tk.at);
            if (!anyShown) return <div key={li} style={{ height: lineH }} />;
            return (
              <div
                key={li}
                style={{
                  display: 'flex',
                  flexDirection: 'row',
                  alignItems: 'center',
                  justifyContent: 'center',
                  gap: gapPx,
                  flexWrap: 'nowrap',
                }}
              >
                {ln.map((tk, ti) => renderInlineGlyph(tk, li * 20 + ti, t))}
              </div>
            );
          })}
        </div>
        {paperEdgeW > 0 ? (
          <div
            style={{
              position: 'absolute',
              top: 0,
              right: 0,
              width: paperEdgeW,
              height,
              background: P.paper,
            }}
          />
        ) : null}
      </div>
    );
  };

  return (
    <div style={{ position: 'relative', width, height, overflow: 'hidden', background: P.primary }}>
      <MotionBlur
        time={time}
        fps={fps || 24}
        shutter={isExiting ? 180 : 0}
        samples={isExiting ? 16 : 1}
        render={renderContent}
      />
    </div>
  );
}
