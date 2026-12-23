// size: 1920x1080 or 1080x1920
// Centered mark: mark + typography or UI chrome around a pixel-exact centered mark.
// Modes: word-right, word-flank, stacked-clamp, script-left, prompt-bar, nav-pills, ui-strip, keyboard-row, keyboard-dock, tagline-card.
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height }) {
const CONFIG = {
  mode: 'word-right', // 'word-right' | 'word-flank' | 'stacked-clamp' | 'script-left' | 'prompt-bar' | 'nav-pills' | 'ui-strip' | 'keyboard-row' | 'keyboard-dock' | 'tagline-card'
  bg: '#faf7f6',
  bg2: '', // optional gradient end color (top-left to bottom-right, or vertical sky for keyboard-dock)
  accent: '#0F52C7',
  ink: '#111111',
  muted: '#6e6e73',
  markFill: '#111111', // hex color or 'rainbow'
  markBadge: '', // optional circular/squircle badge behind mark (e.g. '#0F52C7')
  markBadgeShape: 'circle', // 'circle' | 'rounded'
  markBadgeBorder: '',
  markPath: 'M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z',
  text: 'Cut',
  textLeft: 'Edit',
  textRight: 'Export',
  subLines: ['A native video editor for macOS.', 'Built so agents can drive it.'],
  pills: ['Clips', 'Timeline', 'Shaders'],
  sideList: ['Agents', 'Chat', 'CLI'],
  keysLeft: ['⇧', '⌥'],
  keysRight: ['⌘', '⌫'],
  dockKeys: ['⌘', 'K', '+', '/'],
  font: 'Plus Jakarta Sans',
  scriptFont: 'Caveat',
  fontWeight: 600,
  letterSpacing: '-0.02em',
  uppercase: false,
  dotGrid: false,
  rainbowColors: ['#61BB46', '#FDB827', '#F5821F', '#E03A3E', '#963D97', '#009DDC'],
  duration: 0.3,
};

const C = CONFIG;
const A = { position: 'absolute' };
const hexToRgb = (hex) => {
  const h = String(hex || '#000000').replace('#', '');
  const f = h.length === 3 ? h.split('').map((c) => c + c).join('') : h.slice(0, 6);
  const n = parseInt(f, 16) || 0;
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
};
const mixHex = (hexA, hexB, weightA) => {
  const [r1, g1, b1] = hexToRgb(hexA);
  const [r2, g2, b2] = hexToRgb(hexB);
  const w = Math.max(0, Math.min(1, weightA));
  const c = (a, b) => Math.round(a * w + b * (1 - w)).toString(16).padStart(2, '0');
  return `#${c(r1, r2)}${c(g1, g2)}${c(b1, b2)}`;
};
const rgba = (hex, a) => {
  const [r, g, b] = hexToRgb(hex);
  return `rgba(${r},${g},${b},${a})`;
};
const fitFont = (str, baseSize, maxW, charRatio = 0.58, minSize = 20) => {
  const est = Math.max(1, String(str || '').length) * baseSize * charRatio;
  return est > maxW ? Math.max(minSize, Math.round(baseSize * (maxW / est))) : baseSize;
};
const cx = width / 2;
const cy = height / 2;
const unit = Math.min(width, height);
const markSize = Math.round((unit * 0.118) / 2) * 2; // 128 px on 1920x1080
const dur = Math.max(0.04, C.duration);
const u = Math.max(0, Math.min(1, time / dur));
const easeOut = 1 - Math.pow(1 - u, 3);
const rb = (C.rainbowColors && C.rainbowColors.length >= 6)
  ? C.rainbowColors
  : ['#61BB46', '#FDB827', '#F5821F', '#E03A3E', '#963D97', '#009DDC'];

const renderMark = (size, fill, keyId) => (
  <svg width={size} height={size} viewBox="0 0 100 100" style={{ display: 'block' }}>
    {fill === 'rainbow' ? (
      <defs>
        <linearGradient id={keyId} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0%" stopColor={rb[0]} />
          <stop offset="17%" stopColor={rb[0]} />
          <stop offset="17%" stopColor={rb[1]} />
          <stop offset="34%" stopColor={rb[1]} />
          <stop offset="34%" stopColor={rb[2]} />
          <stop offset="51%" stopColor={rb[2]} />
          <stop offset="51%" stopColor={rb[3]} />
          <stop offset="68%" stopColor={rb[3]} />
          <stop offset="68%" stopColor={rb[4]} />
          <stop offset="84%" stopColor={rb[4]} />
          <stop offset="84%" stopColor={rb[5]} />
          <stop offset="100%" stopColor={rb[5]} />
        </linearGradient>
      </defs>
    ) : null}
    <path d={C.markPath} fill={fill === 'rainbow' ? `url(#${keyId})` : fill} fillRule="evenodd" />
  </svg>
);

const bgStyle = C.mode === 'keyboard-dock'
  ? `linear-gradient(180deg, ${mixHex(C.accent, '#000000', 0.16)} 0%, ${mixHex(C.accent, '#000000', 0.56)} 30%, ${C.accent} 62%, ${mixHex(C.accent, '#ffffff', 0.52)} 82%, ${mixHex(C.accent, '#ffffff', 0.05)} 100%)`
  : (C.bg2 ? `linear-gradient(135deg, ${C.bg} 0%, ${C.bg2} 100%)` : C.bg);

// Center-locked mark wrapper (exact pixel center guaranteed)
const badgePad = C.markBadge ? Math.round((markSize * 0.22) / 2) * 2 : 0;
const badgeSize = markSize + badgePad;
const centeredMark = (
  <div style={{
    ...A,
    boxSizing: 'border-box',
    left: cx - badgeSize / 2,
    top: cy - badgeSize / 2,
    width: badgeSize,
    height: badgeSize,
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    background: C.markBadge || 'transparent',
    borderRadius: C.markBadge ? (C.markBadgeShape === 'circle' ? '50%' : Math.round(badgeSize * 0.22)) : 0,
    border: C.markBadgeBorder ? `3px solid ${C.markBadgeBorder}` : 'none',
    boxShadow: C.markBadge && C.mode === 'ui-strip' ? `0 10px 30px ${rgba(C.accent, 0.28)}` : 'none',
    zIndex: 10,
  }}>
    {renderMark(markSize, C.markFill, 'ml-rb')}
  </div>
);

const driftX = (1 - easeOut) * unit * 0.018;
const textSize = Math.round(unit * 0.068);
const wordRightFs = fitFont(C.text, textSize, Math.max(120, width - (cx + markSize * 0.56) - width * 0.04), C.uppercase ? 0.68 : 0.58, 22);
const scriptLeftFs = fitFont(C.text, Math.round(unit * 0.125), Math.max(120, cx - markSize * 0.68 - width * 0.04), 0.52, 28);
const flankLeftFs = fitFont(C.textLeft, Math.round(unit * 0.056), Math.max(100, cx - markSize * 0.65 - width * 0.04), 0.58, 20);
const flankRightFs = fitFont(C.textRight, Math.round(unit * 0.056), Math.max(100, width - (cx + markSize * 0.65) - width * 0.04), 0.58, 20);
const stackedFs = fitFont(C.text, Math.round(unit * 0.30), width * 0.90, 0.62, 42);
const navRightFs = fitFont(C.text, Math.round(unit * 0.048), Math.max(100, width - (cx + markSize * 0.72) - unit * 0.18), 0.60, 22);
const uiStripFs = fitFont(C.text, Math.round(unit * 0.042), Math.max(100, cx - badgeSize * 0.78 - width * 0.04), 0.60, 20);
const taglineFs = fitFont(C.text, Math.round(unit * 0.084), Math.max(120, width - (cx + markSize * 0.60) - width * 0.04), 0.60, 26);
const promptW = Math.min(markSize * 5.2, Math.max(markSize * 2.8, Math.round(width - (cx - markSize * 0.72) - width * 0.04)));
const promptFs = fitFont(C.text, Math.round(unit * 0.03), Math.max(100, promptW - markSize * 2.95), 0.56, 16);
const dockMaxKey = (cx - badgeSize * 0.76 - width * 0.04) / Math.max(1, (C.dockKeys || []).length + 0.65);
const dockKeySize = Math.round(Math.min(badgeSize * 0.86, Math.max(44, dockMaxKey)));
const dockGap = Math.round(dockKeySize * 0.16);
const dockSlide = (1 - easeOut) * 14;

return (
  <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: bgStyle, fontFamily: `${C.font}, Inter, sans-serif` }}>
    {C.dotGrid ? (
      <div style={{
        ...A, inset: 0, opacity: 0.26,
        backgroundImage: 'radial-gradient(rgba(255,255,255,0.58) 1.5px, transparent 1.5px)',
        backgroundSize: `${Math.round(unit * 0.018)}px ${Math.round(unit * 0.018)}px`,
        transform: `scale(${1 + u * 0.03})`,
      }} />
    ) : null}

    {C.mode === 'keyboard-dock' ? (
      <div style={{
        ...A, inset: 0, opacity: 0.24, pointerEvents: 'none', mixBlendMode: 'overlay',
        backgroundImage: 'radial-gradient(rgba(255,255,255,0.55) 0.9px, transparent 0.9px), radial-gradient(rgba(0,0,0,0.45) 0.9px, transparent 0.9px)',
        backgroundSize: '4px 4px',
        backgroundPosition: '0 0, 2px 2px',
      }} />
    ) : null}

    {C.mode === 'word-right' ? (
      <div style={{
        ...A,
        left: cx + markSize * 0.56 + driftX,
        top: cy - wordRightFs * 0.62,
        height: wordRightFs * 1.24,
        display: 'flex',
        alignItems: 'center',
        color: C.ink,
        fontSize: wordRightFs,
        fontWeight: C.fontWeight,
        letterSpacing: C.letterSpacing,
        textTransform: C.uppercase ? 'uppercase' : 'none',
        whiteSpace: 'nowrap',
      }}>{C.text}</div>
    ) : null}

    {C.mode === 'script-left' ? (
      <div style={{
        ...A,
        right: width - (cx - markSize * 0.68) + driftX,
        top: cy - unit * 0.075,
        height: unit * 0.15,
        display: 'flex',
        alignItems: 'center',
        color: C.ink,
        fontFamily: `${C.scriptFont}, Inter, sans-serif`,
        fontSize: scriptLeftFs,
        fontWeight: 600,
        fontStyle: 'italic',
        whiteSpace: 'nowrap',
      }}>{C.text}</div>
    ) : null}

    {C.mode === 'word-flank' ? (
      <div style={{ ...A, inset: 0 }}>
        <div style={{
          ...A,
          right: width - (cx - markSize * 0.65) + driftX,
          top: cy - unit * 0.04,
          height: unit * 0.08,
          display: 'flex', alignItems: 'center',
          color: C.muted,
          fontSize: flankLeftFs,
          fontWeight: 500,
          letterSpacing: '-0.02em',
          whiteSpace: 'nowrap',
        }}>{C.textLeft}</div>
        <div style={{
          ...A,
          left: cx + markSize * 0.65 + driftX,
          top: cy - unit * 0.04,
          height: unit * 0.08,
          display: 'flex', alignItems: 'center',
          color: C.ink,
          fontSize: flankRightFs,
          fontWeight: 700,
          letterSpacing: '-0.02em',
          whiteSpace: 'nowrap',
        }}>{C.textRight}</div>
      </div>
    ) : null}

    {C.mode === 'stacked-clamp' ? (
      <div style={{ ...A, inset: 0 }}>
        <div style={{
          ...A, left: 0, right: 0,
          bottom: height - (cy - markSize * 0.66) + (1 - easeOut) * unit * 0.04,
          textAlign: 'center',
          color: C.ink,
          fontSize: stackedFs,
          fontWeight: 800,
          lineHeight: 0.88,
          letterSpacing: '-0.045em',
          whiteSpace: 'nowrap',
        }}>{C.text}</div>
        <div style={{
          ...A, left: 0, right: 0,
          top: cy + markSize * 0.66 + (1 - easeOut) * unit * 0.04,
          textAlign: 'center',
          color: C.ink,
          fontSize: stackedFs,
          fontWeight: 800,
          lineHeight: 0.88,
          letterSpacing: '-0.045em',
          whiteSpace: 'nowrap',
        }}>{C.text}</div>
      </div>
    ) : null}

    {C.mode === 'keyboard-row' ? (
      <div style={{ ...A, inset: 0 }}>
        {C.keysLeft.map((k, i) => {
          const offset = (C.keysLeft.length - i) * markSize * (1.35 + (1 - easeOut) * 0.12);
          return (
            <div key={`kl-${i}`} style={{
              ...A, left: cx - offset - markSize / 2, top: cy - markSize / 2,
              width: markSize, height: markSize,
              display: 'flex', alignItems: 'center', justifyContent: 'center',
              color: C.muted, fontSize: Math.round(markSize * 0.62), fontWeight: 400,
            }}>{k}</div>
          );
        })}
        {C.keysRight.map((k, i) => {
          const offset = (i + 1) * markSize * (1.35 + (1 - easeOut) * 0.12);
          return (
            <div key={`kr-${i}`} style={{
              ...A, left: cx + offset - markSize / 2, top: cy - markSize / 2,
              width: markSize, height: markSize,
              display: 'flex', alignItems: 'center', justifyContent: 'center',
              color: C.muted, fontSize: Math.round(markSize * 0.62), fontWeight: 400,
            }}>{k}</div>
          );
        })}
      </div>
    ) : null}

    {C.mode === 'prompt-bar' ? (
      <div style={{
        ...A,
        boxSizing: 'border-box',
        left: cx - markSize * 0.72,
        top: cy - markSize * 0.82,
        width: promptW,
        height: markSize * 1.64,
        borderRadius: markSize * 0.82,
        background: '#ffffff',
        border: `2px solid ${rgba(C.accent, 0.22)}`,
        boxShadow: `0 12px 36px ${rgba(C.accent, 0.10)}`,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'space-between',
        paddingLeft: markSize * 1.48,
        paddingRight: markSize * 0.28,
        transform: `translateX(${(1 - easeOut) * 18}px)`,
      }}>
        <span style={{ color: '#6b7280', fontSize: promptFs, fontWeight: 500, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis', marginRight: 12 }}>{C.text}</span>
        <div style={{
          width: markSize * 1.08, height: markSize * 1.08, flexShrink: 0, borderRadius: '50%',
          background: C.accent, color: '#ffffff',
          display: 'flex', alignItems: 'center', justifyContent: 'center',
          fontSize: Math.round(markSize * 0.5), fontWeight: 700,
        }}>↑</div>
      </div>
    ) : null}

    {C.mode === 'nav-pills' ? (
      <div style={{ ...A, inset: 0 }}>
        <div style={{
          ...A,
          right: width - (cx - markSize * 0.85),
          top: cy - markSize * 0.45,
          height: markSize * 0.9,
          display: 'flex', alignItems: 'center', gap: Math.round(unit * 0.016),
          transform: `translateX(${-(1 - easeOut) * 18}px)`,
        }}>
          <span style={{ padding: `${Math.round(unit * 0.014)}px ${Math.round(unit * 0.024)}px`, borderRadius: 12, background: '#eceff4', color: '#475569', fontSize: Math.round(unit * 0.022), fontWeight: 600, whiteSpace: 'nowrap' }}>{C.pills[0] || ''}</span>
          <span style={{ padding: `${Math.round(unit * 0.014)}px ${Math.round(unit * 0.024)}px`, borderRadius: 12, background: C.accent, color: '#ffffff', fontSize: Math.round(unit * 0.022), fontWeight: 600, whiteSpace: 'nowrap' }}>{C.pills[1] || ''}</span>
        </div>
        <div style={{
          ...A,
          left: cx + markSize * 0.72,
          top: cy - markSize * 0.45,
          height: markSize * 0.9,
          display: 'flex', alignItems: 'center', gap: Math.round(unit * 0.022),
          transform: `translateX(${(1 - easeOut) * 18}px)`,
        }}>
          <span style={{ color: C.ink, fontSize: navRightFs, fontWeight: 800, letterSpacing: '-0.03em', whiteSpace: 'nowrap' }}>{C.text}</span>
          <span style={{ padding: `${Math.round(unit * 0.014)}px ${Math.round(unit * 0.024)}px`, borderRadius: 12, background: '#eceff4', color: '#475569', fontSize: Math.round(unit * 0.022), fontWeight: 600, whiteSpace: 'nowrap' }}>{C.pills[2] || ''}</span>
        </div>
      </div>
    ) : null}

    {C.mode === 'ui-strip' ? (
      <div style={{ ...A, inset: 0 }}>
        <div style={{
          ...A, left: cx - markSize * 2.3, top: cy - markSize * 1.1,
          width: markSize * 4.6, height: markSize * 2.2,
          borderRadius: 24,
          border: '1px solid rgba(15,23,42,0.07)',
          background: 'rgba(255,255,255,0.65)',
        }} />
        <div style={{
          ...A,
          right: width - (cx - badgeSize * 0.78),
          top: cy - unit * 0.035,
          height: unit * 0.07,
          display: 'flex', alignItems: 'center',
          color: C.ink,
          fontSize: uiStripFs,
          fontWeight: 800,
          letterSpacing: '-0.03em',
          whiteSpace: 'nowrap',
          transform: `translateX(${-(1 - easeOut) * 16}px)`,
        }}>{C.text}</div>
        <div style={{
          ...A,
          left: cx + badgeSize * 0.78,
          top: cy - unit * 0.055,
          height: unit * 0.11,
          display: 'flex', flexDirection: 'column', justifyContent: 'center', gap: 4,
          transform: `translateX(${(1 - easeOut) * 16}px)`,
        }}>
          {C.sideList.map((item, i) => (
            <span key={`sl-${i}`} style={{ color: i === 0 ? C.ink : C.muted, fontSize: Math.round(unit * 0.019), fontWeight: i === 0 ? 700 : 500, whiteSpace: 'nowrap' }}>{item}</span>
          ))}
        </div>
      </div>
    ) : null}

    {C.mode === 'keyboard-dock' ? (
      <div style={{
        ...A,
        right: width - (cx + badgeSize * 0.68),
        top: cy - badgeSize * 0.62,
        height: badgeSize * 1.24,
        borderRadius: Math.round(badgeSize * 0.34),
        background: '#090d16',
        border: '2px solid rgba(255,255,255,0.12)',
        boxShadow: '0 24px 60px rgba(0,0,0,0.45)',
        display: 'flex', alignItems: 'center',
        paddingLeft: Math.round(dockKeySize * 0.21),
        paddingRight: Math.round(badgeSize * 1.24) + 18,
        gap: dockGap,
        transform: `translateX(${-dockSlide}px)`,
      }}>
        {C.dockKeys.map((k, i) => (
          <div key={`dk-${i}`} style={{
            width: dockKeySize,
            height: dockKeySize,
            borderRadius: Math.round(dockKeySize * 0.23),
            background: '#171d2c',
            border: '1px solid rgba(255,255,255,0.1)',
            color: '#e2e8f0',
            display: 'flex', alignItems: 'center', justifyContent: 'center',
            fontFamily: 'JetBrains Mono, Inter, sans-serif',
            fontSize: Math.round(dockKeySize * 0.40),
            fontWeight: 500,
          }}>{k}</div>
        ))}
      </div>
    ) : null}

    {C.mode === 'tagline-card' ? (
      <div style={{ ...A, inset: 0 }}>
        <div style={{
          ...A,
          left: cx + markSize * 0.60 + driftX * 0.6,
          top: cy - unit * 0.055,
          height: unit * 0.11,
          display: 'flex', alignItems: 'center',
          color: C.ink,
          fontSize: taglineFs,
          fontWeight: 800,
          letterSpacing: '-0.035em',
          whiteSpace: 'nowrap',
        }}>{C.text}</div>
        <div style={{
          ...A,
          left: cx - markSize * 0.48,
          right: Math.round(width * 0.05),
          top: cy + markSize * 0.82,
          display: 'flex', flexDirection: 'column', gap: Math.round(unit * 0.008),
          color: C.muted,
          fontSize: Math.round(unit * 0.036),
          fontWeight: 500,
          lineHeight: 1.38,
          opacity: 0.8 + 0.2 * easeOut,
          transform: `translateY(${(1 - easeOut) * 10}px)`,
        }}>
          {C.subLines.map((line, i) => <div key={`tg-${i}`}>{line}</div>)}
        </div>
      </div>
    ) : null}

    {centeredMark}
  </div>
);
}
