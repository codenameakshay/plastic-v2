// size: 1920x1280 (responsive to 16:9 and 9:16)
// Dark Orbit — Scenes 5 & 6: Green X-ray drop of the action token into a thick 3D tilted phone
// (offset metallic chassis, lit rim, subtle glass reflection), then snapping to full colour as
// the enlarged phone pulls back (~94% frame height) with high-contrast legible labels, rolling
// odometer counter, drawing green waveform, editing steps list, and whip-out into 4 tokens.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, fps, width, height }) {
const CONFIG = {
  accent: '#1CF572',
  xray: '', // optional override; defaults to shade of accent
  xrayDim: '', // optional override; defaults to dark shade of accent
  characterColor: '', // optional override; defaults to light tint of accent
  fontSans: 'Inter',
  fontMono: 'JetBrains Mono',
  xrayEnd: 0.88,
  whipStart: 2.44,
  whipEnd: 2.65,
  // Single CONFIG value (SVG paths) for the clapperboard character; replace to use your own.
  character: {
    viewBox: '0 0 120 112',
    bodyPath: 'M18 42 H102 A8 8 0 0 1 110 50 V92 A14 14 0 0 1 96 106 H24 A14 14 0 0 1 10 92 V50 A8 8 0 0 1 18 42 Z',
    topBarPath: 'M16 16 H104 A6 6 0 0 1 110 22 V34 A4 4 0 0 1 106 38 H14 A4 4 0 0 1 10 34 V22 A6 6 0 0 1 16 16 Z',
    stripesPath: 'M24 16 L38 16 L28 38 L14 38 Z M52 16 L66 16 L56 38 L42 38 Z M80 16 L94 16 L84 38 L70 38 Z',
    hinge: [14, 38],
    eyes: [{ cx: 43, cy: 74, r: 9.2 }, { cx: 77, cy: 74, r: 9.2 }],
  },
  statusTime: '9:41',
  navTitle: 'Projects',
  navBadge: '● 60 FPS',
  counterLabel: 'Clips cut',
  counterTarget: 148,
  counterUnit: '',
  heroIcon: 'cut',
  heroIconColor: '#E63B3B',
  heroTitle: 'Trip Reel',
  heroSubtitle: 'CUT · 60 FPS',
  heroLeftLabel: 'Beat sync · 125 BPM',
  heroLeftValue: '00:13.0',
  heroRightLabel: 'Audio mix',
  heroRightValue: '-14 LUFS',
  listHeading: 'Editing steps',
  steps: [
    { name: 'Cut to beat', sub: 'BEAT SYNC', metric: '148 cuts', delta: '+100%', color: '#E63B3B', icon: 'cut' },
    { name: 'Color grade', sub: 'DARK ORBIT', metric: 'Applied', delta: '10-bit', color: '#2B6BFF', icon: 'colour' },
    { name: 'Word captions', sub: 'TIMED', metric: '64 words', delta: '0.02s', color: '#F4F5F7', icon: 'caption' },
  ],
  exitTokens: [
    { bg: '#E63B3B', fg: '#FFFFFF', icon: 'cut' },
    { bg: '#F4F5F7', fg: '#111216', icon: 'caption' },
    { bg: '#2B6BFF', fg: '#FFFFFF', icon: 'colour' },
    { bg: 'accent', fg: '#FFFFFF', icon: 'music' },
  ],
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
const xrayCol = C.xray || mixHex(C.accent, '#000000', 0.92);
const xrayDimCol = C.xrayDim || mixHex(xrayCol, '#000000', 0.48);
const xrayBright = mixHex(xrayCol, '#ffffff', 0.72);
const xrayPeak = mixHex(xrayCol, '#ffffff', 0.60);
const xrayEdgeHi = mixHex(xrayCol, '#000000', 0.68);
const xrayEdgeMid = mixHex(xrayCol, '#000000', 0.52);
const xrayEdgeLo = mixHex(xrayCol, '#000000', 0.16);
const xrayFill = rgba(mixHex(xrayCol, '#000000', 0.14), 0.34);
const charCol = C.characterColor || mixHex(C.accent, '#ffffff', 0.88);
const charStroke = mixHex(charCol, '#ffffff', 0.52);
const charDark = mixHex(charCol, '#000000', 0.10);
const charHi = mixHex(charCol, '#ffffff', 0.14);
const accentLight = mixHex(C.accent, '#ffffff', 0.86);
const accentDarkInk = mixHex(C.accent, '#000000', 0.12);
const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -8 * x));
const easeInExpo = (x) => (x <= 0 ? 0 : Math.pow(2, 9 * x - 9));
const easeOutCubic = (x) => 1 - Math.pow(1 - x, 3);
const easeInOutCubic = (x) => (x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2);

const base = Math.min(width, height);
const isPortrait = height > width;
const scale = (base / 1280) * (isPortrait ? 0.90 : 1.0);
const useBlur = time < C.xrayEnd || time >= C.whipStart;

const renderIcon = (kind, color, sz, xray) => {
  const st = { strokeWidth: xray ? 2.5 : 2.7, strokeLinecap: 'round', strokeLinejoin: 'round' };
  if (kind === 'cut') {
    return (
      <svg width={sz} height={sz} viewBox="0 0 24 24" fill="none">
        <circle cx="6.5" cy="7" r="2.6" stroke={color} style={st} />
        <circle cx="6.5" cy="17" r="2.6" stroke={color} style={st} />
        <path d="M9 8.5L20 17.5M9 15.5L20 6.5" stroke={color} style={st} />
      </svg>
    );
  }
  if (kind === 'music') {
    return (
      <svg width={sz} height={sz} viewBox="0 0 24 24" fill="none">
        <path d="M9 18V6.5L19 4.5V16" stroke={color} style={st} />
        <circle cx="6.5" cy="18" r="2.5" stroke={color} style={st} />
        <circle cx="16.5" cy="16" r="2.5" stroke={color} style={st} />
      </svg>
    );
  }
  if (kind === 'caption') {
    return (
      <svg width={sz} height={sz} viewBox="0 0 24 24" fill="none">
        <rect x="3" y="5" width="18" height="14" rx="3.5" stroke={color} style={st} />
        <path d="M7.5 11H12.5M7.5 14.5H16.5M15 11H16.5" stroke={color} style={st} />
      </svg>
    );
  }
  return (
    <svg width={sz} height={sz} viewBox="0 0 24 24" fill="none">
      <circle cx="12" cy="12" r="8" stroke={color} style={st} />
      <circle cx="12" cy="8.5" r="1.5" fill={xray ? 'none' : color} stroke={color} style={{ strokeWidth: 1.6 }} />
      <circle cx="8.8" cy="13.8" r="1.5" fill={xray ? 'none' : color} stroke={color} style={{ strokeWidth: 1.6 }} />
      <circle cx="15.2" cy="13.8" r="1.5" fill={xray ? 'none' : color} stroke={color} style={{ strokeWidth: 1.6 }} />
    </svg>
  );
};

const renderCharacter = (sz, xray, clap = 0) => {
  const ch = C.character;
  const h = sz * (112 / 120);
  return (
    <svg width={sz} height={h} viewBox={ch.viewBox} fill="none" style={{ overflow: 'visible' }}>
      <g transform={`rotate(${-clap}, ${ch.hinge[0]}, ${ch.hinge[1]})`}>
        <path
          d={ch.topBarPath}
          fill={xray ? xrayFill : charCol}
          stroke={xray ? xrayBright : charStroke}
          style={{ strokeWidth: xray ? 3.8 : 1.5, strokeLinejoin: 'round' }}
        />
        <path
          d={ch.stripesPath}
          fill={xray ? rgba(xrayBright, 0.24) : charDark}
          stroke={xray ? xrayBright : 'none'}
          style={{ strokeWidth: xray ? 1.8 : 0 }}
        />
      </g>
      <path
        d={ch.bodyPath}
        fill={xray ? xrayFill : charCol}
        stroke={xray ? xrayBright : charStroke}
        style={{ strokeWidth: xray ? 3.8 : 1.5, strokeLinejoin: 'round' }}
      />
      {xray && (
        <path
          d="M36 44 V104 M60 44 V104 M84 44 V104 M12 64 H108 M12 86 H108"
          stroke={xrayDimCol}
          opacity={0.72}
          style={{ strokeWidth: 1.4 }}
        />
      )}
      <circle cx={ch.hinge[0] + 2} cy={ch.hinge[1] + 2} r="3.2" fill={xray ? xrayBright : charDark} />
      {ch.eyes.map((eye, idx) => (
        <g key={`xe-${idx}`} transform={`translate(${eye.cx}, ${eye.cy})`}>
          <circle
            cx="0"
            cy="0"
            r={eye.r}
            fill={xray ? 'none' : charDark}
            stroke={xray ? xrayPeak : 'none'}
            style={{ strokeWidth: xray ? 3.0 : 0 }}
          />
          {!xray && <circle cx="-2.4" cy="-2.4" r="2.5" fill={charHi} />}
        </g>
      ))}
    </svg>
  );
};

const wavePath = 'M 2 38 L 18 35 L 30 19 L 42 46 L 54 10 L 68 42 L 82 23 L 96 36 L 110 14 L 124 32 L 138 22 L 152 28';
const waveLen = 340;

// Exact mechanical odometer: higher digits roll only during the final 10% carry window
const renderOdometer = (value, target, fontSize) => {
  const digitsStr = String(Math.round(target));
  const numCols = digitsStr.length;
  const h = fontSize * 1.12;
  const cols = [];
  for (let p = numCols - 1; p >= 0; p--) {
    const place = Math.pow(10, p);
    const scaled = value / place;
    const baseDig = Math.floor(scaled) % 10;
    const rem = scaled - Math.floor(scaled);
    const carryFrac = p === 0 ? rem : clamp((rem - 0.9) / 0.1);
    const nextDig = (baseDig + 1) % 10;
    cols.push(
      <div key={`od-${p}`} style={{ position: 'relative', width: fontSize * 0.62, height: h, overflow: 'hidden', display: 'inline-block' }}>
        <div style={{ ...A, left: 0, top: -carryFrac * h, width: '100%', textAlign: 'center', lineHeight: `${h}px` }}>{baseDig}</div>
        <div style={{ ...A, left: 0, top: (1 - carryFrac) * h, width: '100%', textAlign: 'center', lineHeight: `${h}px` }}>{nextDig}</div>
      </div>
    );
  }
  return (
    <div style={{ display: 'inline-flex', alignItems: 'center', fontFamily: `${C.fontSans}, sans-serif`, fontWeight: 700, fontSize, color: '#FFFFFF', letterSpacing: '-0.03em' }}>
      {cols}
      {C.counterUnit && <span style={{ marginLeft: fontSize * 0.14, fontSize: fontSize * 0.45, color: '#B8BDC8', fontWeight: 500 }}>{C.counterUnit}</span>}
    </div>
  );
};

const renderScene = (t) => {
  const cx = width * 0.5;
  const cy = height * 0.5;
  const xray = t < C.xrayEnd;

  // === PART A: CLOSE-UP X-RAY TOKEN DROP INTO THICK TILTED PHONE (0.00 - 0.88s) ===
  if (xray) {
    const dropU = clamp((t - 0.10) / 0.64);
    const dropE = easeInOutCubic(dropU);
    const snapU = clamp((t - 0.72) / 0.16);
    const snapE = easeOutExpo(snapU);

    const rotX = 48 * (1 - snapE);
    const rotZ = -38 * (1 - snapE);
    const camScale = 1.56 + 0.16 * snapE;

    const phoneW = 540 * scale;
    const phoneH = 1040 * scale;
    const phoneTop = -phoneH / 2 + 220 * (1 - dropE) * scale;

    const tokX = (36 - 36 * dropE) * scale;
    const tokY = (-195 + 165 * dropE) * scale;
    const tokScale = 1.24 - 0.20 * dropE;

    const mX = (-158 + 38 * dropE) * scale;
    const mY = (-165 + 125 * dropE) * scale;
    const mClap = dropU > 0.12 && dropU < 0.88 ? 22 * Math.sin(clamp((dropU - 0.12) / 0.76) * Math.PI) : 0;

    return (
      <div style={{ ...A, inset: 0, background: '#000000', overflow: 'hidden' }}>
        <div
          style={{
            ...A,
            left: cx,
            top: cy + 36 * scale,
            width: 0,
            height: 0,
            transform: `perspective(${1150 * scale}px) scale(${camScale}) rotateX(${rotX}deg) rotateZ(${rotZ}deg)`,
          }}
        >
          {/* Smooth extruded metallic chassis thickness behind X-ray phone */}
          {[12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1].map((k) => (
            <div
              key={`xedge-${k}`}
              style={{
                ...A,
                left: -phoneW / 2 - 1.15 * k * scale,
                top: phoneTop + 2.2 * k * scale,
                width: phoneW,
                height: phoneH,
                borderRadius: 78 * scale,
                background:
                  `linear-gradient(132deg, ${xrayEdgeMid} 0%, ${xrayEdgeLo} 28%, ${xrayEdgeHi} 52%, ${mixHex(xrayCol, '#000000', 0.11)} 78%, ${mixHex(xrayCol, '#000000', 0.42)} 100%)`,
                border: k === 12 ? `${1.8 * scale}px solid ${rgba(xrayBright, 0.34)}` : 'none',
              }}
            />
          ))}

          {/* Front X-ray phone glass with bright lit rim & soft diagonal reflection */}
          <div
            style={{
              ...A,
              left: -phoneW / 2,
              top: phoneTop,
              width: phoneW,
              height: phoneH,
              borderRadius: 76 * scale,
              background: `linear-gradient(155deg, ${rgba(mixHex(xrayCol, '#000000', 0.18), 0.44)} 0%, ${rgba(mixHex(xrayCol, '#000000', 0.06), 0.92)} 55%, ${rgba(mixHex(xrayCol, '#000000', 0.10), 0.88)} 100%)`,
              borderTop: `${4.2 * scale}px solid ${xrayPeak}`,
              borderLeft: `${4.0 * scale}px solid ${xrayBright}`,
              borderRight: `${3.0 * scale}px solid ${xrayCol}`,
              borderBottom: `${3.0 * scale}px solid ${mixHex(xrayCol, '#000000', 0.72)}`,
              boxShadow: `0 0 ${14 * scale}px ${rgba(xrayCol, 0.24)}, inset 0 ${2 * scale}px ${12 * scale}px ${rgba(xrayPeak, 0.16)}`,
              overflow: 'hidden',
            }}
          >
            {/* Soft diagonal glass reflection in X-ray mode */}
            <div
              style={{
                ...A,
                left: -phoneW * 0.25,
                top: -phoneH * 0.14,
                width: phoneW * 1.5,
                height: phoneH * 0.56,
                background: `linear-gradient(142deg, ${rgba(xrayPeak, 0.09)} 0%, ${rgba(xrayPeak, 0.03)} 34%, rgba(0,0,0,0) 60%)`,
                transform: 'rotate(-14deg)',
              }}
            />
            <div
              style={{
                ...A,
                left: '50%',
                top: 32 * scale,
                width: 136 * scale,
                height: 32 * scale,
                borderRadius: 18 * scale,
                border: `${2.4 * scale}px solid ${xrayBright}`,
                transform: 'translateX(-50%)',
              }}
            />
            <div
              style={{
                ...A,
                left: '50%',
                top: 248 * scale,
                width: 430 * scale,
                height: 224 * scale,
                borderRadius: 30 * scale,
                transform: 'translateX(-50%)',
                border: `${3 * scale}px solid ${rgba(xrayCol, 0.44 + 0.54 * dropE)}`,
                boxShadow: `0 0 ${12 * scale * dropE}px ${rgba(xrayCol, 0.26)}`,
              }}
            />
          </div>

          <div style={{ ...A, left: mX, top: mY, transform: 'translate(-50%, -50%)' }}>
            {renderCharacter(104 * scale, true, mClap)}
          </div>

          <div
            style={{
              ...A,
              left: tokX,
              top: tokY,
              width: 128 * scale * tokScale,
              height: 128 * scale * tokScale,
              borderRadius: '50%',
              transform: 'translate(-50%, -50%)',
              background: rgba(mixHex(xrayCol, '#000000', 0.15), 0.72),
              border: `${3.6 * scale}px solid ${xrayPeak}`,
              boxShadow: `0 0 ${14 * scale}px ${rgba(xrayCol, 0.32)}`,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
            }}
          >
            {renderIcon(C.heroIcon || 'cut', xrayPeak, 58 * scale * tokScale, true)}
          </div>
        </div>
      </div>
    );
  }

  // === PART B: ENLARGED LIVE FULL-COLOUR PHONE SCREEN PULLBACK & WHIP EXIT (0.88 - 2.65s) ===
  const pt = t - C.xrayEnd;
  const pullU = clamp((pt - 0.16) / 1.16);
  const pullE = easeInOutCubic(pullU);

  const whipU = clamp((t - C.whipStart) / (C.whipEnd - C.whipStart));
  const whipE = easeInExpo(whipU);

  // Enlarged ~18%: settles cleanly at ~94% of frame height (matching ref_7.15)
  const phoneScale = (2.06 - 1.07 * pullE) * (isPortrait ? 0.96 : 1.0);
  const phoneShiftY = (360 * (1 - pullE) + 1350 * whipE) * scale;

  const phoneW = 576 * scale;
  const phoneH = 1212 * scale;

  const sheenX = -140 + 540 * clamp(pt / 0.38);
  const sheenOp = clamp(1 - pt / 0.42);
  const charOut = clamp(pt / 0.34);

  const countU = clamp((pt - 0.14) / 0.62);
  const countVal = countU >= 0.995 ? C.counterTarget : C.counterTarget * easeOutExpo(countU);
  const countOp = clamp((pt - 0.10) / 0.16);

  const waveDraw = easeOutCubic(clamp((pt - 0.16) / 0.60));
  const listBaseU = clamp((pt - 0.42) / 0.44);

  const tokRowU = clamp((whipU - 0.42) / 0.55);
  const tokRowE = easeOutExpo(tokRowU);

  return (
    <div style={{ ...A, inset: 0, background: '#000000', overflow: 'hidden' }}>
      {whipU < 0.96 && (
        <div
          style={{
            ...A,
            left: cx,
            top: cy + phoneShiftY,
            width: phoneW,
            height: phoneH,
            transform: `translate(-50%, -50%) scale(${phoneScale})`,
            opacity: 1 - whipE * 0.8,
          }}
        >
          {/* Side metallic hardware buttons on phone chassis */}
          <div
            style={{
              ...A,
              left: -6 * scale,
              top: 230 * scale,
              width: 6 * scale,
              height: 78 * scale,
              borderRadius: `${4 * scale}px 0 0 ${4 * scale}px`,
              background: 'linear-gradient(180deg, #98A0AE 0%, #3E434C 50%, #7C8492 100%)',
            }}
          />
          <div
            style={{
              ...A,
              left: -6 * scale,
              top: 326 * scale,
              width: 6 * scale,
              height: 78 * scale,
              borderRadius: `${4 * scale}px 0 0 ${4 * scale}px`,
              background: 'linear-gradient(180deg, #8E96A4 0%, #383D46 50%, #727A88 100%)',
            }}
          />
          <div
            style={{
              ...A,
              right: -6 * scale,
              top: 274 * scale,
              width: 6 * scale,
              height: 112 * scale,
              borderRadius: `0 ${4 * scale}px ${4 * scale}px 0`,
              background: 'linear-gradient(180deg, #8C94A2 0%, #363B44 50%, #6E7684 100%)',
            }}
          />

          {/* Outer metallic titanium frame */}
          <div
            style={{
              ...A,
              inset: 0,
              borderRadius: 76 * scale,
              padding: 7 * scale,
              background: 'linear-gradient(135deg, #9DA6B6 0%, #383C44 26%, #666E7C 54%, #262930 78%, #7C8494 100%)',
              boxShadow: `0 ${28 * scale}px ${76 * scale}px rgba(0,0,0,0.92)`,
            }}
          >
            {/* Inner OLED phone display */}
            <div
              style={{
                position: 'relative',
                width: '100%',
                height: '100%',
                borderRadius: 69 * scale,
                background: '#0D0E12',
                border: `${2 * scale}px solid #040406`,
                overflow: 'hidden',
              }}
            >
              {/* Subtle top diagonal glass sheen */}
              <div
                style={{
                  ...A,
                  left: -phoneW * 0.25,
                  top: -phoneH * 0.12,
                  width: phoneW * 1.45,
                  height: phoneH * 0.34,
                  background: 'linear-gradient(146deg, rgba(255,255,255,0.055) 0%, rgba(255,255,255,0.015) 40%, rgba(255,255,255,0) 64%)',
                  transform: 'rotate(-10deg)',
                  pointerEvents: 'none',
                }}
              />

              {/* Status Bar */}
              <div style={{ ...A, left: 38 * scale, right: 38 * scale, top: 26 * scale, display: 'flex', justifyContent: 'space-between', alignItems: 'center', color: '#FFFFFF', fontFamily: `${C.fontSans}, sans-serif`, fontWeight: 600, fontSize: 21 * scale }}>
                <span>{C.statusTime}</span>
                <div style={{ width: 138 * scale, height: 34 * scale, borderRadius: 20 * scale, background: '#010102', border: `${1 * scale}px solid rgba(255,255,255,0.08)` }} />
                <div style={{ display: 'flex', gap: 6 * scale, alignItems: 'center' }}>
                  <div style={{ width: 22 * scale, height: 13 * scale, borderRadius: 3.5 * scale, border: `${1.8 * scale}px solid #FFFFFF`, padding: 2 * scale }}>
                    <div style={{ width: '82%', height: '100%', background: C.accent, borderRadius: 1.5 * scale }} />
                  </div>
                </div>
              </div>

              {/* Nav Header */}
              <div style={{ ...A, left: 32 * scale, right: 32 * scale, top: 84 * scale, display: 'flex', justifyContent: 'space-between', alignItems: 'center', fontFamily: `${C.fontSans}, sans-serif`, fontSize: 22 * scale }}>
                <span style={{ color: '#FFFFFF', fontWeight: 600 }}>{C.navTitle}</span>
                <span style={{ padding: `${6 * scale}px ${14 * scale}px`, borderRadius: 999, background: rgba(C.accent, 0.14), border: `${1 * scale}px solid ${rgba(C.accent, 0.34)}`, color: accentLight, fontWeight: 600, fontSize: 16 * scale }}>{C.navBadge}</span>
              </div>

              {/* High-Contrast Odometer Counter */}
              <div style={{ ...A, left: 0, right: 0, top: 146 * scale, textAlign: 'center', opacity: countOp, transform: `translateY(${(1 - countOp) * 20 * scale}px)` }}>
                <div style={{ fontFamily: `${C.fontSans}, sans-serif`, fontSize: 21 * scale, fontWeight: 500, color: '#C6CAD4', marginBottom: 6 * scale }}>{C.counterLabel}</div>
                {renderOdometer(countVal, C.counterTarget, Math.min(86 * scale, (360 * scale) / Math.max(3, String(Math.round(C.counterTarget)).length)))}
              </div>

              {/* Hero Card with Live Drawing Accent Waveform */}
              <div
                style={{
                  ...A,
                  left: 28 * scale,
                  right: 28 * scale,
                  top: 300 * scale,
                  height: 268 * scale,
                  boxSizing: 'border-box',
                  borderRadius: 28 * scale,
                  background: 'linear-gradient(160deg, #24262C 0%, #191B20 100%)',
                  border: `${1.5 * scale}px solid rgba(255,255,255,0.14)`,
                  padding: `${26 * scale}px ${26 * scale}px`,
                  overflow: 'hidden',
                  boxShadow: `0 ${14 * scale}px ${32 * scale}px rgba(0,0,0,0.52)`,
                }}
              >
                {sheenOp > 0.01 && (
                  <div
                    style={{
                      ...A,
                      left: sheenX * scale,
                      top: 0,
                      width: 140 * scale,
                      height: '100%',
                      background: `linear-gradient(90deg, ${rgba(C.accent, 0)} 0%, ${rgba(C.accent, 0.14)} 50%, ${rgba(C.accent, 0)} 100%)`,
                      opacity: sheenOp,
                    }}
                  />
                )}

                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10 * scale }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 14 * scale, minWidth: 0, flex: 1 }}>
                    <div style={{ width: 52 * scale, height: 52 * scale, flexShrink: 0, borderRadius: '50%', background: C.heroIconColor === 'accent' ? C.accent : C.heroIconColor, display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
                      {renderIcon(C.heroIcon || 'cut', '#FFFFFF', 26 * scale, false)}
                    </div>
                    <div style={{ minWidth: 0, flex: 1 }}>
                      <div style={{ fontFamily: `${C.fontSans}, sans-serif`, fontWeight: 700, fontSize: Math.min(27 * scale, (240 * scale) / Math.max(1, String(C.heroTitle || '').length * 0.58)), color: '#FFFFFF', letterSpacing: '-0.015em', whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>{C.heroTitle}</div>
                      <div style={{ fontFamily: `${C.fontMono}, monospace`, fontWeight: 500, fontSize: 16 * scale, color: '#B6BBC6', marginTop: 3 * scale, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>{C.heroSubtitle}</div>
                    </div>
                  </div>

                  {/* Crisp drawing green waveform with tight halo */}
                  <svg width={156 * scale} height={58 * scale} viewBox="0 0 156 58" fill="none" style={{ overflow: 'visible' }}>
                    <path
                      d={wavePath}
                      fill="none"
                      stroke={C.accent}
                      opacity={0.18}
                      style={{
                        strokeWidth: 7,
                        strokeLinecap: 'round',
                        strokeLinejoin: 'round',
                        strokeDasharray: waveLen,
                        strokeDashoffset: waveLen * (1 - waveDraw),
                      }}
                    />
                    <path
                      d={wavePath}
                      fill="none"
                      stroke={C.accent}
                      style={{
                        strokeWidth: 3.4,
                        strokeLinecap: 'round',
                        strokeLinejoin: 'round',
                        strokeDasharray: waveLen,
                        strokeDashoffset: waveLen * (1 - waveDraw),
                      }}
                    />
                  </svg>
                </div>

                <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: 56 * scale }}>
                  <div>
                    <div style={{ fontFamily: `${C.fontSans}, sans-serif`, fontWeight: 500, fontSize: 17 * scale, color: '#C2C6D0' }}>{C.heroLeftLabel}</div>
                    <div style={{ fontFamily: `${C.fontSans}, sans-serif`, fontWeight: 700, fontSize: 27 * scale, color: '#FFFFFF', marginTop: 5 * scale }}>{C.heroLeftValue}</div>
                  </div>
                  <div style={{ textAlign: 'right' }}>
                    <div style={{ fontFamily: `${C.fontSans}, sans-serif`, fontWeight: 500, fontSize: 17 * scale, color: '#C2C6D0' }}>{C.heroRightLabel}</div>
                    <div style={{ fontFamily: `${C.fontSans}, sans-serif`, fontWeight: 700, fontSize: 27 * scale, color: accentLight, marginTop: 5 * scale }}>{C.heroRightValue}</div>
                  </div>
                </div>
              </div>

              {/* Clapperboard character exiting left off the hero card */}
              {charOut < 0.99 && (
                <div style={{ ...A, left: (36 - 105 * easeInExpo(charOut)) * scale, top: 272 * scale, opacity: 1 - charOut }}>
                  {renderCharacter(48 * scale, false, 0)}
                </div>
              )}

              {/* High-Contrast Pipeline Steps List */}
              <div style={{ ...A, left: 32 * scale, right: 32 * scale, top: 604 * scale }}>
                <div style={{ fontFamily: `${C.fontSans}, sans-serif`, fontSize: 20 * scale, fontWeight: 600, color: '#CBD0DA', marginBottom: 16 * scale, opacity: listBaseU }}>
                  {C.listHeading}
                </div>
                {C.steps.map((st, idx) => {
                  const rowU = clamp((pt - 0.44 - idx * 0.09) / 0.24);
                  const rowE = easeOutCubic(rowU);
                  const stepCol = st.color === 'accent' ? C.accent : st.color;
                  return (
                    <div
                      key={`step-${idx}`}
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        gap: 10 * scale,
                        padding: `${20 * scale}px 0`,
                        borderBottom: `${1 * scale}px solid rgba(255,255,255,0.09)`,
                        opacity: rowE,
                        transform: `translateY(${(1 - rowE) * 22 * scale}px)`,
                      }}
                    >
                      <div style={{ display: 'flex', alignItems: 'center', gap: 16 * scale, minWidth: 0, flex: 1 }}>
                        <div style={{ width: 48 * scale, height: 48 * scale, flexShrink: 0, borderRadius: '50%', background: stepCol, display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
                          {renderIcon(st.icon, stepCol === '#F4F5F7' ? '#111216' : '#FFFFFF', 23 * scale, false)}
                        </div>
                        <div style={{ minWidth: 0, flex: 1 }}>
                          <div style={{ fontFamily: `${C.fontSans}, sans-serif`, fontWeight: 600, fontSize: 22 * scale, color: '#FFFFFF', whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>{st.name}</div>
                          <div style={{ fontFamily: `${C.fontMono}, monospace`, fontWeight: 500, fontSize: 15 * scale, color: '#B0B5C2', marginTop: 3 * scale, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>{st.sub}</div>
                        </div>
                      </div>
                      <svg width={64 * scale} height={26 * scale} viewBox="0 0 60 24" fill="none" style={{ flexShrink: 0 }}>
                        <path
                          d={idx % 2 === 0 ? 'M2 16 L12 10 L22 18 L34 6 L46 14 L58 8' : 'M2 14 L14 18 L26 8 L38 16 L48 6 L58 12'}
                          stroke={C.accent}
                          style={{ strokeWidth: 2.5, strokeLinecap: 'round', strokeLinejoin: 'round' }}
                        />
                      </svg>
                      <div style={{ textAlign: 'right', minWidth: 102 * scale, flexShrink: 0 }}>
                        <div style={{ fontFamily: `${C.fontSans}, sans-serif`, fontWeight: 600, fontSize: 21 * scale, color: '#FFFFFF' }}>{st.metric}</div>
                        <div style={{ fontFamily: `${C.fontMono}, monospace`, fontWeight: 600, fontSize: 16 * scale, color: accentLight, marginTop: 3 * scale }}>{st.delta}</div>
                      </div>
                    </div>
                  );
                })}
              </div>

              {/* Bottom Navigation Bar */}
              <div
                style={{
                  ...A,
                  left: 0,
                  right: 0,
                  bottom: 0,
                  height: 112 * scale,
                  background: 'linear-gradient(180deg, rgba(13,14,18,0) 0%, #090A0D 38%)',
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  padding: `0 ${36 * scale}px ${18 * scale}px`,
                }}
              >
                <div
                  style={{
                    width: 60 * scale,
                    height: 60 * scale,
                    borderRadius: '50%',
                    background: '#22242A',
                    border: `${1.5 * scale}px solid rgba(255,255,255,0.12)`,
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'center',
                  }}
                >
                  <svg width={26 * scale} height={26 * scale} viewBox="0 0 24 24" fill="none">
                    <path d="M4 10.5L12 4L20 10.5V19A1.5 1.5 0 0 1 18.5 20.5H5.5A1.5 1.5 0 0 1 4 19V10.5Z" stroke="#E2E5EE" style={{ strokeWidth: 2.2, strokeLinejoin: 'round' }} />
                  </svg>
                </div>
                <div
                  style={{
                    width: 68 * scale,
                    height: 68 * scale,
                    borderRadius: '50%',
                    background: C.accent,
                    boxShadow: `0 0 ${14 * scale}px ${rgba(C.accent, 0.42)}`,
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'center',
                  }}
                >
                  <svg width={30 * scale} height={30 * scale} viewBox="0 0 24 24" fill="none">
                    <path d="M12 5V19M5 12H19" stroke={accentDarkInk} style={{ strokeWidth: 3.2, strokeLinecap: 'round' }} />
                  </svg>
                </div>
              </div>
            </div>
          </div>
        </div>
      )}

      {/* 4 centered round tokens appearing on whip-out */}
      {tokRowU > 0 && (
        <div
          style={{
            ...A,
            left: cx,
            top: cy,
            transform: `translate(-50%, -50%) scale(${0.65 + 0.35 * tokRowE})`,
            display: 'flex',
            gap: 18 * scale,
            opacity: tokRowE,
          }}
        >
          {C.exitTokens.map((tk, i) => (
            <div
              key={`ex-${i}`}
              style={{
                width: 112 * scale,
                height: 112 * scale,
                borderRadius: '50%',
                background: tk.bg === 'accent' ? C.accent : tk.bg,
                border: `${2.4 * scale}px solid rgba(255,255,255,0.28)`,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
              }}
            >
              {renderIcon(tk.icon, tk.fg, 52 * scale, false)}
            </div>
          ))}
        </div>
      )}
    </div>
  );
};

return (
  <div style={{ ...A, left: 0, top: 0, width, height, overflow: 'hidden', background: '#000000' }}>
    {useBlur ? (
      <MotionBlur time={time} fps={fps || 60} samples={8} shutter={180} render={renderScene} />
    ) : (
      renderScene(time)
    )}
  </div>
);
}
