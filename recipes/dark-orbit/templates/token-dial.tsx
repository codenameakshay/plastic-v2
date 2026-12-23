// size: 1920x1280 (responsive to 16:9 and 9:16)
// Dark Orbit — Scene 1: Oversized tilted 3D circular dial of round tokens sweeping through
// the frame with strong shallow depth-of-field falloff. Only the active token next to the
// small clapperboard character is sharp. Flips to green X-ray line-art on fast spin and
// flings tokens off the ring in the final 6 frames to carry motion into Scene 2.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, fps, width, height }) {
const CONFIG = {
  accent: '#1CF572',
  xray: '', // optional override; defaults to shade of accent
  xrayDim: '', // optional override; defaults to dark shade of accent
  characterColor: '', // optional override; defaults to light tint of accent
  fontMono: 'JetBrains Mono',
  xrayStart: 0.78,
  xrayEnd: 1.90,
  spinBlurStart: 0.78,
  spinBlurEnd: 1.90,
  flingStart: 1.80,
  // Single CONFIG value (SVG paths) for the clapperboard character; replace to use your own.
  character: {
    viewBox: '0 0 120 112',
    bodyPath: 'M18 42 H102 A8 8 0 0 1 110 50 V92 A14 14 0 0 1 96 106 H24 A14 14 0 0 1 10 92 V50 A8 8 0 0 1 18 42 Z',
    topBarPath: 'M16 16 H104 A6 6 0 0 1 110 22 V34 A4 4 0 0 1 106 38 H14 A4 4 0 0 1 10 34 V22 A6 6 0 0 1 16 16 Z',
    stripesPath: 'M24 16 L38 16 L28 38 L14 38 Z M52 16 L66 16 L56 38 L42 38 Z M80 16 L94 16 L84 38 L70 38 Z',
    hinge: [14, 38],
    eyes: [{ cx: 43, cy: 74, r: 9.2 }, { cx: 77, cy: 74, r: 9.2 }],
  },
  tokens: [
    { id: 'cut', label: 'CUT', bg: '#E63B3B', fg: '#FFFFFF', icon: 'cut' },
    { id: 'music', label: 'MUSIC', bg: '#18C964', fg: '#FFFFFF', icon: 'music' },
    { id: 'caption', label: 'CAPTION', bg: '#F4F5F7', fg: '#111216', icon: 'caption' },
    { id: 'colour', label: 'COLOUR', bg: '#2B6BFF', fg: '#FFFFFF', icon: 'colour' },
    { id: 'zoom', label: 'ZOOM', bg: '#F59E2D', fg: '#FFFFFF', icon: 'zoom' },
    { id: 'voice', label: 'VOICE', bg: '#1E2026', fg: '#FFFFFF', icon: 'voice' },
    { id: 'title', label: 'TITLE', bg: '#F4F5F7', fg: '#111216', icon: 'title' },
    { id: 'export', label: 'EXPORT', bg: 'accent', fg: 'accentDark', icon: 'export' },
  ],
  dialKeys: [
    [0.00, 0.0],
    [0.06, 0.0],
    [0.24, 1.0],
    [0.32, 1.0],
    [0.50, 2.0],
    [0.58, 2.0],
    [0.74, 3.0],
    [0.78, 3.1],
    [1.12, 5.2],
    [1.48, 7.1],
    [1.80, 9.0],
    [1.90, 9.8],
  ],
  clapAt: [0.24, 0.50, 0.74],
  blinkAt: [0.38, 1.22],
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
const xrayPeak = mixHex(xrayCol, '#ffffff', 0.64);
const xrayFill = rgba(mixHex(xrayCol, '#000000', 0.14), 0.34);
const xrayTokenBg = rgba(mixHex(xrayCol, '#000000', 0.06), 0.92);
const charCol = C.characterColor || mixHex(C.accent, '#ffffff', 0.74);
const charStroke = mixHex(charCol, '#ffffff', 0.55);
const charDark = mixHex(charCol, '#000000', 0.12);
const charHi = mixHex(charCol, '#ffffff', 0.14);
const activeAccent = mixHex(C.accent, '#ffffff', 0.90);
const accentDarkInk = mixHex(C.accent, '#000000', 0.12);
const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
const easeOutBack = (x) => {
  const c1 = 1.15;
  const c3 = c1 + 1;
  return 1 + c3 * Math.pow(x - 1, 3) + c1 * Math.pow(x - 1, 2);
};
const easeInOutCubic = (x) => (x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2);

const sampleDial = (t) => {
  const ks = C.dialKeys;
  if (t <= ks[0][0]) return ks[0][1];
  for (let i = 1; i < ks.length; i++) {
    if (t <= ks[i][0]) {
      const u = clamp((t - ks[i - 1][0]) / Math.max(0.0001, ks[i][0] - ks[i - 1][0]));
      const isStepped = ks[i][0] <= C.xrayStart + 0.01;
      const e = isStepped ? easeOutBack(u) : easeInOutCubic(u);
      return ks[i - 1][1] + (ks[i][1] - ks[i - 1][1]) * e;
    }
  }
  return ks[ks.length - 1][1];
};

const blinkScale = (t) => {
  let s = 1;
  for (let i = 0; i < C.blinkAt.length; i++) {
    const dt = Math.abs(t - C.blinkAt[i]);
    if (dt < 0.08) {
      const u = dt / 0.08;
      s = Math.min(s, 0.1 + 0.9 * (u * u));
    }
  }
  return s;
};

// Opens briefly just before each dial landing and snaps shut on the landing beat
const clapAngle = (t) => {
  let ang = 0;
  for (let i = 0; i < C.clapAt.length; i++) {
    const dt = t - C.clapAt[i];
    if (dt > -0.10 && dt < 0.03) {
      const u = clamp((dt + 0.10) / 0.10);
      const lift = dt < 0 ? Math.sin(u * Math.PI) : 0;
      ang = Math.max(ang, 22 * lift);
    }
  }
  return ang;
};

const renderIcon = (kind, color, size, xray) => {
  const sw = xray ? 2.2 : 2.8;
  const st = { strokeWidth: sw, strokeLinecap: 'round', strokeLinejoin: 'round' };
  const s = size * 0.46;
  if (kind === 'cut') {
    return (
      <svg width={s} height={s} viewBox="0 0 24 24" fill="none">
        <circle cx="6.5" cy="7" r="2.7" stroke={color} style={st} />
        <circle cx="6.5" cy="17" r="2.7" stroke={color} style={st} />
        <path d="M9 8.5L20 17.5M9 15.5L20 6.5" stroke={color} style={st} />
      </svg>
    );
  }
  if (kind === 'music') {
    return (
      <svg width={s} height={s} viewBox="0 0 24 24" fill="none">
        <path d="M9 18V6.5L19 4.5V16" stroke={color} style={st} />
        <circle cx="6.5" cy="18" r="2.5" stroke={color} style={st} />
        <circle cx="16.5" cy="16" r="2.5" stroke={color} style={st} />
      </svg>
    );
  }
  if (kind === 'caption') {
    return (
      <svg width={s} height={s} viewBox="0 0 24 24" fill="none">
        <rect x="3" y="5" width="18" height="14" rx="3.5" stroke={color} style={st} />
        <path d="M7.5 11H12.5M7.5 14.5H16.5M15 11H16.5" stroke={color} style={st} />
      </svg>
    );
  }
  if (kind === 'colour') {
    return (
      <svg width={s} height={s} viewBox="0 0 24 24" fill="none">
        <circle cx="12" cy="12" r="8" stroke={color} style={st} />
        <circle cx="12" cy="8.5" r="1.5" fill={xray ? 'none' : color} stroke={color} style={{ strokeWidth: 1.8 }} />
        <circle cx="8.8" cy="13.8" r="1.5" fill={xray ? 'none' : color} stroke={color} style={{ strokeWidth: 1.8 }} />
        <circle cx="15.2" cy="13.8" r="1.5" fill={xray ? 'none' : color} stroke={color} style={{ strokeWidth: 1.8 }} />
      </svg>
    );
  }
  if (kind === 'zoom') {
    return (
      <svg width={s} height={s} viewBox="0 0 24 24" fill="none">
        <circle cx="11" cy="11" r="6.5" stroke={color} style={st} />
        <path d="M16 16L20.5 20.5M11 8.5V13.5M8.5 11H13.5" stroke={color} style={st} />
      </svg>
    );
  }
  if (kind === 'voice') {
    return (
      <svg width={s} height={s} viewBox="0 0 24 24" fill="none">
        <path d="M5 12V12M8.5 8.5V15.5M12 5.5V18.5M15.5 9V15M19 11V13" stroke={color} style={st} />
      </svg>
    );
  }
  if (kind === 'title') {
    return (
      <svg width={s} height={s} viewBox="0 0 24 24" fill="none">
        <path d="M5 7H19M12 7V19M9 19H15" stroke={color} style={st} />
      </svg>
    );
  }
  return (
    <svg width={s} height={s} viewBox="0 0 24 24" fill="none">
      <path d="M12 16V5M7.5 9.5L12 5L16.5 9.5M5 19H19" stroke={color} style={st} />
    </svg>
  );
};

const renderCharacter = (t, size, xray) => {
  const ch = C.character;
  const eyeScaleY = blinkScale(t);
  const clap = clapAngle(t);
  const h = size * (112 / 120);
  return (
    <div style={{ position: 'relative', width: size, height: h }}>
      {/* Tight glow close to the character (cut haze ~2/3) */}
      <div
        style={{
          ...A,
          left: '50%',
          top: '54%',
          width: size * 1.28,
          height: h * 1.24,
          borderRadius: '50%',
          transform: 'translate(-50%, -50%)',
          background: xray
            ? `radial-gradient(circle, ${rgba(xrayCol, 0.14)} 0%, ${rgba(xrayCol, 0)} 64%)`
            : `radial-gradient(circle, ${rgba(charCol, 0.14)} 0%, ${rgba(charCol, 0)} 64%)`,
        }}
      />
      <svg width={size} height={h} viewBox={ch.viewBox} fill="none" style={{ position: 'relative', overflow: 'visible' }}>
        {/* Hinged striped clapper top bar */}
        <g transform={`rotate(${-clap}, ${ch.hinge[0]}, ${ch.hinge[1]})`}>
          <path
            d={ch.topBarPath}
            fill={xray ? xrayFill : charCol}
            stroke={xray ? xrayBright : charStroke}
            style={{ strokeWidth: xray ? 3.8 : 1.6, strokeLinejoin: 'round' }}
          />
          <path
            d={ch.stripesPath}
            fill={xray ? rgba(xrayBright, 0.24) : charDark}
            stroke={xray ? xrayBright : 'none'}
            style={{ strokeWidth: xray ? 1.8 : 0 }}
          />
        </g>
        {/* Rounded rectangle body */}
        <path
          d={ch.bodyPath}
          fill={xray ? xrayFill : charCol}
          stroke={xray ? xrayBright : charStroke}
          style={{ strokeWidth: xray ? 4.0 : 1.6, strokeLinejoin: 'round' }}
        />
        {/* Crisp wireframe grid inside body in X-ray mode */}
        {xray && (
          <path
            d="M36 44 V104 M60 44 V104 M84 44 V104 M12 64 H108 M12 86 H108"
            stroke={xrayDimCol}
            opacity={0.7}
            style={{ strokeWidth: 1.4 }}
          />
        )}
        {/* Hinge pin */}
        <circle cx={ch.hinge[0] + 2} cy={ch.hinge[1] + 2} r="3.2" fill={xray ? xrayBright : charDark} />
        {/* Two round eyes */}
        {ch.eyes.map((eye, idx) => (
          <g key={`eye-${idx}`} transform={`translate(${eye.cx}, ${eye.cy}) scale(1, ${eyeScaleY})`}>
            <circle
              cx="0"
              cy="0"
              r={eye.r}
              fill={xray ? 'none' : charDark}
              stroke={xray ? xrayPeak : 'none'}
              style={{ strokeWidth: xray ? 3.2 : 0 }}
            />
            {!xray && <circle cx="-2.6" cy="-2.8" r="2.7" fill={charHi} />}
          </g>
        ))}
      </svg>
    </div>
  );
};

const isPortrait = height > width;
const base = Math.min(width, height);
const scale = base / 1280;
const useBlur = time >= C.spinBlurStart && time <= C.spinBlurEnd;

const renderScene = (t) => {
  const xray = t >= C.xrayStart && t <= C.xrayEnd;
  const dialPos = sampleDial(t);
  const N = C.tokens.length;
  const stepAngle = 14.5;

  // Last 6 frames (1.80 - 1.90s): tokens leave the ring at speed toward lower-right
  const flingU = clamp((t - C.flingStart) / (C.xrayEnd - C.flingStart));
  const flingE = flingU * flingU;
  const uiFade = clamp(1 - (t - (C.flingStart - 0.02)) / 0.085);

  // Oversized ring centered off upper-right so a sweeping tilted arc fills the frame
  const camScale = (isPortrait ? 0.88 : 0.98) * (1 + 0.015 * Math.sin(t * 1.4));
  const camRotX = 54 - 4 * flingE;
  const camRotY = -8;
  const camRotZ = -18 - 6 * flingE;
  const cx = width * (isPortrait ? 1.04 : 0.98);
  const cy = isPortrait ? height * 0.20 : -height * 0.34;

  const tokenR = 885 * scale;
  const labelR = 1095 * scale;
  const tickR = 1168 * scale;
  const charR = 1315 * scale;
  const tokenSize = 212 * scale;
  const pointerDeg = 136;

  // Radial tick marks with strong focus falloff away from pointer
  const ticks = [];
  const tickCount = 120;
  const tickStep = 360 / tickCount;
  const angleOffsetDeg = -dialPos * stepAngle;
  for (let i = 0; i < tickCount; i++) {
    const aDeg = pointerDeg + i * tickStep + (angleOffsetDeg % tickStep);
    const aRad = (aDeg * Math.PI) / 180;
    const distDeg = Math.abs(((aDeg - pointerDeg + 540) % 360) - 180);
    if (distDeg > 50) continue;
    const distSteps = distDeg / stepAngle;
    const tx = Math.cos(aRad) * tickR;
    const ty = Math.sin(aRad) * tickR;
    const fade = clamp(1 - distDeg / 50) * uiFade;
    const isMajor = i % 5 === 0;
    const activeTick = distDeg < 2.2;
    const tickBlur = Math.min(18, Math.pow(Math.max(0, distSteps - 0.28), 1.35) * 6.5) * scale;
    ticks.push(
      <div
        key={`tk-${i}`}
        style={{
          ...A,
          left: tx,
          top: ty,
          width: (isMajor ? 34 : 20) * scale,
          height: (isMajor ? 5.2 : 3.2) * scale,
          borderRadius: 2.5 * scale,
          background: xray
            ? (activeTick ? xrayPeak : xrayCol)
            : (activeTick ? activeAccent : 'rgba(255,255,255,0.44)'),
          opacity: fade * (isMajor ? 0.92 : 0.42),
          filter: tickBlur > 0.7 ? `blur(${tickBlur}px)` : 'none',
          transform: `translate(-50%, -50%) rotate(${aDeg}deg)`,
        }}
      />
    );
  }

  // Tokens + radial labels: only the token next to the character is sharp; rest fall rapidly out of focus
  const tokenNodes = [];
  for (let k = -4; k <= 4; k++) {
    const idx = ((Math.round(dialPos) + k) % N + N) % N;
    const tok = C.tokens[idx];
    const rel = Math.round(dialPos) + k - dialPos;
    const aDeg = pointerDeg + rel * stepAngle;
    const aRad = (aDeg * Math.PI) / 180;
    const dist = Math.abs(rel);
    if (dist > 3.6) continue;

    // Last 6 frames: tokens break off the ring along their counter-clockwise tangent (down-right across frame)
    const tangX = -Math.sin(aRad);
    const tangY = Math.cos(aRad);
    const radX = Math.cos(aRad);
    const radY = Math.sin(aRad);
    const flingSpeed = (720 + (k + 4) * 65) * scale * flingE;
    const radialKick = (240 + Math.abs(k) * 55) * scale * flingE;

    const tx = Math.cos(aRad) * tokenR + tangX * flingSpeed + radX * radialKick;
    const ty = Math.sin(aRad) * tokenR + tangY * flingSpeed + radY * radialKick;
    const lx = Math.cos(aRad) * labelR;
    const ly = Math.sin(aRad) * labelR;

    const dofMax = xray ? 18 : 26;
    const dofBlur = Math.min(dofMax, Math.pow(Math.max(0, dist - 0.34), 1.38) * 10.5) * scale;
    const labelBlur = Math.min(18, Math.pow(Math.max(0, dist - 0.28), 1.35) * 9.0) * scale;
    const isActive = dist < 0.38;
    const tokOpacity = clamp(1 - (dist - 1.9) / 1.8) * (1 - flingE * 0.25);

    const tokBg = tok.bg === 'accent' ? C.accent : tok.bg;
    const tokFg = tok.fg === 'accentDark' ? accentDarkInk : tok.fg;
    const labelLen = String(tok.label || '').length;
    const labelSpan = labelLen > 7 ? 124 * scale : 148 * scale;
    const labelFs = Math.min(30 * scale, labelSpan / Math.max(1, labelLen * 0.65));

    tokenNodes.push(
      <div key={`tok-${k}-${idx}`} style={{ ...A, left: 0, top: 0 }}>
        <div
          style={{
            ...A,
            left: lx,
            top: ly,
            transform: `translate(-50%, -50%) rotate(${aDeg - 180}deg)`,
            fontFamily: `${C.fontMono}, monospace`,
            fontWeight: isActive ? 700 : 500,
            fontSize: labelFs,
            letterSpacing: '0.08em',
            color: xray
              ? (isActive ? xrayPeak : xrayCol)
              : (isActive ? activeAccent : 'rgba(255,255,255,0.44)'),
            filter: labelBlur > 0.7 ? `blur(${labelBlur}px)` : 'none',
            opacity: tokOpacity * uiFade,
            whiteSpace: 'nowrap',
          }}
        >
          {tok.label}
        </div>
        <div
          style={{
            ...A,
            left: tx,
            top: ty,
            width: tokenSize,
            height: tokenSize,
            borderRadius: '50%',
            transform: `translate(-50%, -50%) rotate(${aDeg - pointerDeg}deg) scale(${isActive ? 1.04 : 0.96})`,
            background: xray
              ? `radial-gradient(circle at 35% 30%, ${rgba(xrayCol, 0.14)}, ${xrayTokenBg})`
              : `radial-gradient(circle at 30% 26%, rgba(255,255,255,0.28), rgba(255,255,255,0) 48%), ${tokBg}`,
            border: xray
              ? `${3.8 * scale}px solid ${isActive ? xrayPeak : xrayCol}`
              : `${2.2 * scale}px solid rgba(255,255,255,0.24)`,
            boxShadow: xray
              ? `0 0 ${8 * scale}px ${rgba(xrayCol, 0.24)}`
              : `0 ${10 * scale}px ${22 * scale}px rgba(0,0,0,0.82)`,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            filter: dofBlur > 0.6 ? `blur(${dofBlur}px)` : 'none',
            opacity: tokOpacity,
          }}
        >
          {renderIcon(tok.icon, xray ? (isActive ? xrayPeak : xrayCol) : tokFg, tokenSize, xray)}
        </div>
      </div>
    );
  }

  const pRad = (pointerDeg * Math.PI) / 180;
  const mx = Math.cos(pRad) * charR - 110 * scale * flingE;
  const my = Math.sin(pRad) * charR + 40 * scale * flingE;

  // On final 3 frames (1.85-1.90s), dark phone silhouette begins rising from lower-right to bridge the cut
  const phonePeekU = clamp((t - 1.84) / 0.06);
  const phonePeekE = phonePeekU * phonePeekU;

  return (
    <div style={{ ...A, inset: 0, background: '#000000', overflow: 'hidden' }}>
      {/* Pure black void — zero large ambient green haze */}
      <div
        style={{
          ...A,
          left: cx,
          top: cy,
          width: 0,
          height: 0,
          transform: `perspective(${1850 * scale}px) scale(${camScale}) rotateX(${camRotX}deg) rotateY(${camRotY}deg) rotateZ(${camRotZ}deg)`,
        }}
      >
        {[740, 1020, 1210].map((r, i) => (
          <div
            key={`ring-${i}`}
            style={{
              ...A,
              left: 0,
              top: 0,
              width: r * 2 * scale,
              height: r * 2 * scale,
              borderRadius: '50%',
              transform: 'translate(-50%, -50%)',
              opacity: uiFade,
              border: xray
                ? `${(i === 1 ? 2.4 : 1.4) * scale}px solid ${rgba(xrayCol, i === 1 ? 0.42 : 0.20)}`
                : `${1.2 * scale}px solid rgba(255,255,255,${i === 2 ? 0.06 : 0.025})`,
            }}
          />
        ))}

        {/* Crisp short pointer dash between character and active label */}
        <div
          style={{
            ...A,
            left: Math.cos(pRad) * (1216 * scale),
            top: Math.sin(pRad) * (1216 * scale),
            width: 44 * scale,
            height: 4.5 * scale,
            borderRadius: 2.5 * scale,
            background: xray ? xrayPeak : activeAccent,
            opacity: uiFade,
            transform: `translate(-50%, -50%) rotate(${pointerDeg}deg)`,
          }}
        />

        {ticks}
        {tokenNodes}

        {/* Small clapperboard character anchored next to the active label */}
        <div
          style={{
            ...A,
            left: mx,
            top: my,
            transform: `translate(-50%, -50%) rotate(${pointerDeg - 90}deg) scale(${1 + 0.02 * Math.sin(t * 7)})`,
          }}
        >
          {renderCharacter(t, 114 * scale, xray)}
        </div>
      </div>

      {/* Subtle phone edge peeking in bottom-right on final frames to bridge into Scene 2 */}
      {phonePeekU > 0 && (
        <div
          style={{
            ...A,
            left: width * (0.98 - 0.12 * phonePeekE),
            top: height * (1.04 - 0.14 * phonePeekE),
            width: 460 * scale,
            height: 760 * scale,
            borderRadius: 64 * scale,
            transform: 'translate(-50%, -50%) rotate(-56deg)',
            background: 'linear-gradient(145deg, #16181D 0%, #07080A 100%)',
            border: `${3 * scale}px solid rgba(180, 190, 205, 0.24)`,
            opacity: phonePeekE * 0.85,
          }}
        />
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
