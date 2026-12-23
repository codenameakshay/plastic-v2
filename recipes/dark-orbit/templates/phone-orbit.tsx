// size: 1920x1280 (responsive to 16:9 and 9:16)
// Dark Orbit — Scene 2: Tokens arrive from the dial exit direction in the first 8 frames into
// a shallow-DOF orbit around a thick 3D dark glass phone (~80% frame width, metallic edge,
// bright lit rim, soft diagonal glass reflection) with a tight neon app icon and clapperboard character.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, fps, width, height }) {
const CONFIG = {
  accent: '#0DF770',
  characterStart: '#F59B4C',
  characterEnd: '', // optional override; defaults to light tint of accent
  fontSans: 'Inter',
  chatText: 'Make my trip video punchy',
  entryBlurEnd: 0.20,
  arriveDuration: 8 / 60,
  // Single CONFIG value (SVG paths) for the clapperboard character; replace to use your own.
  character: {
    viewBox: '0 0 120 112',
    bodyPath: 'M18 42 H102 A8 8 0 0 1 110 50 V92 A14 14 0 0 1 96 106 H24 A14 14 0 0 1 10 92 V50 A8 8 0 0 1 18 42 Z',
    topBarPath: 'M16 16 H104 A6 6 0 0 1 110 22 V34 A4 4 0 0 1 106 38 H14 A4 4 0 0 1 10 34 V22 A6 6 0 0 1 16 16 Z',
    stripesPath: 'M24 16 L38 16 L28 38 L14 38 Z M52 16 L66 16 L56 38 L42 38 Z M80 16 L94 16 L84 38 L70 38 Z',
    hinge: [14, 38],
    eyes: [{ cx: 43, cy: 74, r: 9.2 }, { cx: 77, cy: 74, r: 9.2 }],
  },
  // App mark glyph shown on the glowing phone icon; replace paths for your own brand mark.
  appIcon: {
    viewBox: '0 0 48 48',
    paths: [
      { d: 'M10 10 H18 A3 3 0 0 1 21 13 V17 A3 3 0 0 1 18 20 H10 A3 3 0 0 1 7 17 V13 A3 3 0 0 1 10 10 Z', opacity: 1 },
      { d: 'M28 10 H38 A3 3 0 0 1 41 13 V17 A3 3 0 0 1 38 20 H28 A3 3 0 0 1 25 17 V13 A3 3 0 0 1 28 10 Z', opacity: 0.55 },
      { d: 'M10.5 25 H24.5 A3.5 3.5 0 0 1 28 28.5 V33.5 A3.5 3.5 0 0 1 24.5 37 H10.5 A3.5 3.5 0 0 1 7 33.5 V28.5 A3.5 3.5 0 0 1 10.5 25 Z', opacity: 1 },
      { d: 'M35.5 25.5 A5.5 5.5 0 1 1 35.49 25.5 Z', opacity: 1 },
    ],
  },
  tokens: [
    { id: 'cut', bg: '#E63B3B', fg: '#FFFFFF', icon: 'cut', phase: 0.0, rScale: 1.04, yOff: -12 },
    { id: 'music', bg: '#18C964', fg: '#FFFFFF', icon: 'music', phase: 0.78, rScale: 0.94, yOff: 16 },
    { id: 'caption', bg: '#F4F5F7', fg: '#111216', icon: 'caption', phase: 1.57, rScale: 1.08, yOff: -8 },
    { id: 'colour', bg: '#2B6BFF', fg: '#FFFFFF', icon: 'colour', phase: 2.36, rScale: 0.98, yOff: 14 },
    { id: 'zoom', bg: '#F59E2D', fg: '#FFFFFF', icon: 'zoom', phase: 3.14, rScale: 1.04, yOff: -14 },
    { id: 'voice', bg: '#1D1F25', fg: '#FFFFFF', icon: 'voice', phase: 3.92, rScale: 0.94, yOff: 10 },
    { id: 'title', bg: '#F4F5F7', fg: '#111216', icon: 'title', phase: 4.71, rScale: 1.06, yOff: -10 },
    { id: 'export', bg: 'accent', fg: 'accentDark', icon: 'export', phase: 5.50, rScale: 0.96, yOff: 16 },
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
const charEndCol = C.characterEnd || mixHex(C.accent, '#ffffff', 0.74);
const accentLight = mixHex(C.accent, '#ffffff', 0.72);
const accentDeep = mixHex(C.accent, '#000000', 0.80);
const accentDarkInk = mixHex(C.accent, '#000000', 0.12);
const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -8 * x));
const easeOutCubic = (x) => 1 - Math.pow(1 - x, 3);
const easeInOutCubic = (x) => (x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2);

const renderIcon = (kind, color, size) => {
  const st = { strokeWidth: 2.7, strokeLinecap: 'round', strokeLinejoin: 'round' };
  const s = size * 0.48;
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
        <circle cx="12" cy="8.5" r="1.5" fill={color} />
        <circle cx="8.8" cy="13.8" r="1.5" fill={color} />
        <circle cx="15.2" cy="13.8" r="1.5" fill={color} />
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

const renderCharacter = (color, size, blink, clap) => {
  const ch = C.character;
  const h = size * (112 / 120);
  return (
    <div style={{ position: 'relative', width: size, height: h }}>
      <div
        style={{
          ...A,
          left: '50%',
          top: '54%',
          width: size * 1.24,
          height: h * 1.2,
          borderRadius: '50%',
          transform: 'translate(-50%, -50%)',
          background: `radial-gradient(circle, ${color}24 0%, rgba(0,0,0,0) 64%)`,
        }}
      />
      <svg width={size} height={h} viewBox={ch.viewBox} fill="none" style={{ position: 'relative', overflow: 'visible' }}>
        <g transform={`rotate(${-clap}, ${ch.hinge[0]}, ${ch.hinge[1]})`}>
          <path d={ch.topBarPath} fill={color} stroke="rgba(255,255,255,0.45)" style={{ strokeWidth: 1.5, strokeLinejoin: 'round' }} />
          <path d={ch.stripesPath} fill="#0A1412" />
        </g>
        <path d={ch.bodyPath} fill={color} stroke="rgba(255,255,255,0.42)" style={{ strokeWidth: 1.5, strokeLinejoin: 'round' }} />
        <circle cx={ch.hinge[0] + 2} cy={ch.hinge[1] + 2} r="3.2" fill="#0A1412" />
        {ch.eyes.map((eye, idx) => (
          <g key={`ce-${idx}`} transform={`translate(${eye.cx}, ${eye.cy}) scale(1, ${blink})`}>
            <circle cx="0" cy="0" r={eye.r} fill="#0A1412" />
            <circle cx="-2.6" cy="-2.6" r="2.6" fill="#FFFFFF" />
          </g>
        ))}
      </svg>
    </div>
  );
};

const base = Math.min(width, height);
const isPortrait = height > width;
const scale = (base / 1280) * (isPortrait ? 0.78 : 1.0);
const useBlur = time <= C.entryBlurEnd;

const renderScene = (t) => {
  // First 8 frames (0 - 0.133s): tokens arrive from upper-left moving down-right (matching dial exit!)
  const arriveU = clamp(t / C.arriveDuration);
  const arriveE = easeOutCubic(arriveU);
  const phoneInE = easeOutExpo(clamp(t / 0.24));
  const driftU = clamp(t / 1.55);

  // Phone spans ~78-80% of frame width cleanly inside top/bottom edges
  const camScale = (isPortrait ? 0.96 : 1.06) + 0.10 * easeInOutCubic(driftU);
  const phoneRotX = 52 - 3 * easeInOutCubic(driftU);
  const phoneRotY = 6 - 3 * Math.sin(driftU * Math.PI);
  const phoneRotZ = -56 + 3 * easeInOutCubic(driftU);

  const cx = width * 0.51;
  const cy = height * 0.49;
  const phoneOffX = 290 * scale * (1 - phoneInE);
  const phoneOffY = 200 * scale * (1 - phoneInE);

  const phoneW = 590 * scale;
  const phoneH = 1170 * scale;

  const orbitRx = (680 - 90 * easeOutCubic(driftU)) * scale;
  const orbitRy = (410 - 55 * easeOutCubic(driftU)) * scale;
  const orbitRot = -0.58 + 0.50 * arriveE + 1.45 * easeOutCubic(driftU) + 0.42 * driftU;

  const tokenItems = C.tokens.map((tok, i) => {
    const theta = tok.phase + orbitRot;
    const ox = Math.cos(theta) * orbitRx * tok.rScale;
    const oyRaw = Math.sin(theta) * orbitRy * tok.rScale;
    const tilt = -0.34;
    // Directional sweep arrival from upper-left to lower-right during first 8 frames
    const sweepLead = 1 + (i % 3) * 0.16;
    const arrDx = -540 * scale * sweepLead * (1 - arriveE);
    const arrDy = -290 * scale * sweepLead * (1 - arriveE);
    const x = cx + ox * Math.cos(tilt) - oyRaw * Math.sin(tilt) + arrDx;
    const y = cy + ox * Math.sin(tilt) + oyRaw * Math.cos(tilt) + tok.yOff * scale + arrDy;
    const depth = Math.sin(theta);
    const tokScale = 0.78 + 0.50 * ((depth + 1) / 2);
    const focalDist = Math.abs(depth - 0.10);
    const dofBlur = Math.min(22, Math.max(0, (focalDist - 0.22) * 18.0)) * scale;
    const endFade = clamp(1 - Math.max(0, t - 1.25) / 0.30);
    return { tok, i, x, y, depth, tokScale, dofBlur, endFade };
  });

  const backTokens = tokenItems.filter((it) => it.depth < 0).sort((a, b) => a.depth - b.depth);
  const frontTokens = tokenItems.filter((it) => it.depth >= 0).sort((a, b) => a.depth - b.depth);

  const drawToken = (it) => {
    const sz = 136 * scale * it.tokScale;
    const tokBg = it.tok.bg === 'accent' ? C.accent : it.tok.bg;
    const tokFg = it.tok.fg === 'accentDark' ? accentDarkInk : it.tok.fg;
    return (
      <div
        key={`orb-${it.i}`}
        style={{
          ...A,
          left: it.x,
          top: it.y,
          width: sz,
          height: sz,
          borderRadius: '50%',
          transform: 'translate(-50%, -50%)',
          background: `radial-gradient(circle at 30% 25%, rgba(255,255,255,0.32), rgba(255,255,255,0) 52%), ${tokBg}`,
          border: `${1.8 * scale}px solid rgba(255,255,255,0.26)`,
          boxShadow: `0 ${12 * scale}px ${24 * scale}px rgba(0,0,0,0.78)`,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          filter: it.dofBlur > 0.6 ? `blur(${it.dofBlur}px)` : 'none',
          opacity: (0.68 + 0.32 * ((it.depth + 1) / 2)) * it.endFade,
        }}
      >
        {renderIcon(it.tok.icon, tokFg, sz)}
      </div>
    );
  };

  // Clapperboard character enters from left-lower matching dial exit, arcs across and claps on landing
  const mU = clamp(t / 1.32);
  const mE = easeInOutCubic(mU);
  const mx = cx + (-660 + 470 * mE + Math.sin(mE * Math.PI) * 110) * scale;
  const my = cy + (120 + 130 * mE - Math.sin(mE * Math.PI) * 290) * scale;
  const mScale = 0.78 + 0.34 * mE;
  const mRot = -26 + 16 * mE;
  const mColor = t > 1.20 ? charEndCol : C.characterStart;
  const mBlink = Math.abs(t - 0.94) < 0.07 ? 0.14 : 1;
  // Open clapper during mid-air hop and snap shut at landing (~1.16s)
  const mClap = t > 0.45 && t < 1.18 ? 22 * Math.sin(clamp((t - 0.45) / 0.73) * Math.PI) : 0;

  const chatU = clamp((t - 1.38) / 0.17);
  const chatE = easeOutExpo(chatU);
  const iconGlow = 1 + 0.10 * Math.sin(t * 5.2);

  // Dense borderless extruded chassis layers for smooth solid machined-titanium edge thickness
  const thicknessLayers = [14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1];

  return (
    <div style={{ ...A, inset: 0, background: '#000000', overflow: 'hidden' }}>
      {/* Pure black background — no giant green fog */}
      {backTokens.map(drawToken)}

      {/* Tilted 3D Thick Dark Glass Phone (~80% frame width, completely inside frame) */}
      <div
        style={{
          ...A,
          left: cx + phoneOffX,
          top: cy + phoneOffY,
          width: 0,
          height: 0,
          transform: `perspective(${1250 * scale}px) scale(${camScale}) rotateX(${phoneRotX}deg) rotateY(${phoneRotY}deg) rotateZ(${phoneRotZ}deg)`,
        }}
      >
        {/* Solid extruded metallic chassis behind the glass face (smooth continuous metal slab) */}
        {thicknessLayers.map((k) => {
          const isBack = k === 14;
          const dx = -0.82 * k * scale;
          const dy = 2.0 * k * scale;
          return (
            <div
              key={`edge-${k}`}
              style={{
                ...A,
                left: -phoneW / 2 + dx,
                top: -phoneH / 2 + dy,
                width: phoneW,
                height: phoneH,
                borderRadius: 78 * scale,
                background:
                  'linear-gradient(132deg, #7C8492 0%, #32363E 22%, #929AA8 46%, #202329 70%, #646B78 88%, #282B32 100%)',
                border: isBack ? `${1.5 * scale}px solid rgba(215, 224, 238, 0.28)` : 'none',
                boxShadow: isBack ? `0 ${34 * scale}px ${64 * scale}px rgba(0,0,0,0.96)` : 'none',
              }}
            />
          );
        })}

        {/* Metallic side hardware buttons on the extruded edge */}
        <div
          style={{
            ...A,
            left: -phoneW / 2 - 14 * scale,
            top: -phoneH * 0.22 + 16 * scale,
            width: 8 * scale,
            height: 92 * scale,
            borderRadius: 4 * scale,
            background: 'linear-gradient(180deg, #98A0AE 0%, #3A3E46 50%, #7A8290 100%)',
          }}
        />
        <div
          style={{
            ...A,
            left: -phoneW / 2 - 14 * scale,
            top: -phoneH * 0.08 + 16 * scale,
            width: 8 * scale,
            height: 92 * scale,
            borderRadius: 4 * scale,
            background: 'linear-gradient(180deg, #8A92A0 0%, #343840 50%, #6A7280 100%)',
          }}
        />

        {/* Front Glass Face with bright lit chamfer rim & one soft diagonal reflection */}
        <div
          style={{
            ...A,
            left: -phoneW / 2,
            top: -phoneH / 2,
            width: phoneW,
            height: phoneH,
            borderRadius: 76 * scale,
            background: 'linear-gradient(155deg, #16181D 0%, #0A0B0D 42%, #050608 78%, #101216 100%)',
            borderTop: `${3.8 * scale}px solid rgba(242, 246, 255, 0.78)`,
            borderLeft: `${3.6 * scale}px solid rgba(226, 232, 244, 0.62)`,
            borderRight: `${2.8 * scale}px solid rgba(165, 174, 190, 0.34)`,
            borderBottom: `${3.0 * scale}px solid rgba(120, 128, 142, 0.28)`,
            boxShadow: `inset 0 ${3 * scale}px ${14 * scale}px rgba(255,255,255,0.22), inset ${3 * scale}px 0 ${12 * scale}px rgba(255,255,255,0.14), inset 0 -${4 * scale}px ${18 * scale}px rgba(0,0,0,0.92)`,
            overflow: 'hidden',
          }}
        >
          {/* One soft diagonal studio reflection sweeping across the dark OLED glass */}
          <div
            style={{
              ...A,
              left: -phoneW * 0.25,
              top: -phoneH * 0.18,
              width: phoneW * 1.55,
              height: phoneH * 0.68,
              background:
                'linear-gradient(142deg, rgba(255,255,255,0.22) 0%, rgba(255,255,255,0.09) 26%, rgba(255,255,255,0.02) 48%, rgba(255,255,255,0) 64%)',
              transform: 'rotate(-14deg)',
            }}
          />

          {/* Inner screen hairline bezel */}
          <div
            style={{
              ...A,
              inset: 12 * scale,
              borderRadius: 64 * scale,
              border: `${1.4 * scale}px solid rgba(255,255,255,0.08)`,
            }}
          />

          {/* Dynamic Island */}
          <div
            style={{
              ...A,
              left: '50%',
              top: 32 * scale,
              width: 146 * scale,
              height: 36 * scale,
              borderRadius: 20 * scale,
              background: '#010102',
              border: `${1 * scale}px solid rgba(255,255,255,0.07)`,
              transform: 'translateX(-50%)',
            }}
          />

          {/* Tight accent glow close to the app icon */}
          <div
            style={{
              ...A,
              left: '50%',
              top: '50%',
              width: 196 * scale,
              height: 196 * scale,
              borderRadius: '50%',
              transform: 'translate(-50%, -50%)',
              background: `radial-gradient(circle, ${rgba(C.accent, 0.20 * iconGlow)} 0%, ${rgba(C.accent, 0.04)} 48%, rgba(0,0,0,0) 70%)`,
            }}
          />

          {/* Centered Brand App Icon */}
          <div
            style={{
              ...A,
              left: '50%',
              top: '50%',
              width: 128 * scale,
              height: 128 * scale,
              borderRadius: 30 * scale,
              transform: 'translate(-50%, -50%)',
              background: `linear-gradient(145deg, ${accentLight} 0%, ${C.accent} 55%, ${accentDeep} 100%)`,
              boxShadow: `0 0 ${16 * scale * iconGlow}px ${rgba(C.accent, 0.62)}, 0 0 ${34 * scale * iconGlow}px ${rgba(C.accent, 0.26)}, inset 0 ${2 * scale}px ${5 * scale}px rgba(255,255,255,0.55)`,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
            }}
          >
            <svg width={70 * scale} height={70 * scale} viewBox={(C.appIcon && C.appIcon.viewBox) || '0 0 48 48'} fill="none">
              {((C.appIcon && C.appIcon.paths) || []).map((p, idx) => (
                <path key={`ai-${idx}`} d={p.d} fill={accentDarkInk} opacity={p.opacity == null ? 1 : p.opacity} fillRule="evenodd" />
              ))}
            </svg>
          </div>
        </div>
      </div>

      {frontTokens.map(drawToken)}

      {/* Clapperboard Character hopping across */}
      <div
        style={{
          ...A,
          left: mx,
          top: my,
          transform: `translate(-50%, -50%) rotate(${mRot}deg) scale(${mScale})`,
        }}
      >
        {renderCharacter(mColor, 92 * scale, mBlink, mClap)}
      </div>

      {/* Incoming Chat Pill */}
      {chatU > 0 && (
        <div
          style={{
            ...A,
            left: cx - (140 - 40 * chatE) * scale,
            top: cy - (260 - 70 * chatE) * scale,
            transform: `translate(-50%, -50%) rotate(-32deg) scale(${0.7 + 0.3 * chatE})`,
            padding: `${18 * scale}px ${34 * scale}px`,
            borderRadius: 999,
            background: '#F5F5F7',
            color: '#111216',
            fontFamily: `${C.fontSans}, sans-serif`,
            fontWeight: 600,
            fontSize: Math.min(30 * scale, (width * 0.56) / Math.max(1, String(C.chatText || '').length * 0.55)),
            boxShadow: `0 ${10 * scale}px ${24 * scale}px rgba(0,0,0,0.45)`,
            opacity: chatE,
            whiteSpace: 'nowrap',
          }}
        >
          {C.chatText}
        </div>
      )}
    </div>
  );
};

return (
  <div style={{ ...A, left: 0, top: 0, width, height, overflow: 'hidden', background: '#000000' }}>
    {useBlur ? (
      <MotionBlur time={time} fps={fps || 60} samples={12} shutter={180} render={renderScene} />
    ) : (
      renderScene(time)
    )}
  </div>
);
}
