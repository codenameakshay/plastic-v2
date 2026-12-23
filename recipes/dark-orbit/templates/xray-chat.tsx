// size: 1920x1280 (responsive to 16:9 and 9:16)
// Dark Orbit — Scenes 3 & 4: Green X-ray 3D un-tilt spin into a crisp upright chat exchange
// (user prompt bubble + AI reply bubble with talking clapperboard character & inline action token),
// ending with the prompt whipping upward and leaving character + action token centered.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, fps, width, height }) {
const CONFIG = {
  accent: '#1CF572',
  xray: '', // optional override; defaults to shade of accent
  xrayDim: '', // optional override; defaults to dark shade of accent
  characterColor: '', // optional override; defaults to light tint of accent
  replyTokenColor: '#E63B3B',
  fontSans: 'Inter',
  userPrompt: 'Make my trip video punchy',
  replyLine1: 'On it. Cutting',
  replyPrefix: 'to',
  replyTokenLabel: 'the beat',
  xrayEnd: 0.65,
  exitStart: 1.44,
  blinkAt: 1.20,
  // Single CONFIG value (SVG paths) for the clapperboard character; replace to use your own.
  character: {
    viewBox: '0 0 120 112',
    bodyPath: 'M18 42 H102 A8 8 0 0 1 110 50 V92 A14 14 0 0 1 96 106 H24 A14 14 0 0 1 10 92 V50 A8 8 0 0 1 18 42 Z',
    topBarPath: 'M16 16 H104 A6 6 0 0 1 110 22 V34 A4 4 0 0 1 106 38 H14 A4 4 0 0 1 10 34 V22 A6 6 0 0 1 16 16 Z',
    stripesPath: 'M24 16 L38 16 L28 38 L14 38 Z M52 16 L66 16 L56 38 L42 38 Z M80 16 L94 16 L84 38 L70 38 Z',
    hinge: [14, 38],
    eyes: [{ cx: 43, cy: 74, r: 9.2 }, { cx: 77, cy: 74, r: 9.2 }],
  },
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
const xrayFill = rgba(mixHex(xrayCol, '#000000', 0.14), 0.30);
const xrayBubbleFill = rgba(mixHex(xrayCol, '#000000', 0.12), 0.22);
const charCol = C.characterColor || mixHex(C.accent, '#ffffff', 0.88);
const charStroke = mixHex(charCol, '#ffffff', 0.52);
const charDark = mixHex(charCol, '#000000', 0.10);
const charHi = mixHex(charCol, '#ffffff', 0.14);
const sparkStroke = mixHex(C.accent, '#000000', 0.62);
const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -9 * x));
const easeInExpo = (x) => (x <= 0 ? 0 : Math.pow(2, 9 * x - 9));
const easeOutBack = (x) => {
  const c1 = 1.2;
  const c3 = c1 + 1;
  return 1 + c3 * Math.pow(x - 1, 3) + c1 * Math.pow(x - 1, 2);
};

const base = Math.min(width, height);
const isPortrait = height > width;
const scale = (base / 1280) * (isPortrait ? 1.02 : 1.54);
const useBlur = time < C.xrayEnd || time >= C.exitStart;

const dots = [
  [-0.36, -0.32, 4], [0.34, -0.28, 3], [-0.28, 0.14, 5], [0.38, 0.08, 4],
  [-0.42, -0.06, 3], [0.22, -0.38, 6], [-0.14, -0.40, 3], [0.44, -0.18, 4],
  [-0.32, 0.34, 4], [0.30, 0.30, 5], [0.12, 0.38, 3], [-0.18, 0.28, 4],
  [0.06, -0.32, 3], [-0.46, 0.22, 5], [0.46, 0.26, 3],
];

const renderCutIcon = (color, sz) => (
  <svg width={sz} height={sz} viewBox="0 0 24 24" fill="none">
    <circle cx="6.5" cy="7" r="2.6" stroke={color} style={{ strokeWidth: 2.6, strokeLinecap: 'round' }} />
    <circle cx="6.5" cy="17" r="2.6" stroke={color} style={{ strokeWidth: 2.6, strokeLinecap: 'round' }} />
    <path d="M9 8.5L20 17.5M9 15.5L20 6.5" stroke={color} style={{ strokeWidth: 2.6, strokeLinecap: 'round' }} />
  </svg>
);

// Lively double-clap talking animation right as the AI reply lands
const talkClapAngle = (t) => {
  const dt = t - C.xrayEnd;
  if (dt > 0.02 && dt < 0.22) return 22 * Math.sin(((dt - 0.02) / 0.20) * Math.PI);
  if (dt > 0.24 && dt < 0.42) return 15 * Math.sin(((dt - 0.24) / 0.18) * Math.PI);
  return 0;
};

const renderCharacter = (t, sz, xray) => {
  const ch = C.character;
  const dt = Math.abs(t - C.blinkAt);
  const eyeScaleY = dt < 0.08 ? 0.1 + 0.9 * Math.pow(dt / 0.08, 2) : 1;
  const clap = xray ? 0 : talkClapAngle(t);
  const h = sz * (112 / 120);
  return (
    <div style={{ position: 'relative', width: sz, height: h }}>
      <div
        style={{
          ...A,
          left: '50%',
          top: '54%',
          width: sz * 1.24,
          height: h * 1.2,
          borderRadius: '50%',
          transform: 'translate(-50%, -50%)',
          background: xray
            ? `radial-gradient(circle, ${rgba(xrayCol, 0.12)} 0%, rgba(0,0,0,0) 64%)`
            : `radial-gradient(circle, ${rgba(charCol, 0.10)} 0%, rgba(0,0,0,0) 64%)`,
        }}
      />
      <svg width={sz} height={h} viewBox={ch.viewBox} fill="none" style={{ position: 'relative', overflow: 'visible' }}>
        <g transform={`rotate(${-clap}, ${ch.hinge[0]}, ${ch.hinge[1]})`}>
          <path
            d={ch.topBarPath}
            fill={xray ? xrayFill : charCol}
            stroke={xray ? xrayBright : charStroke}
            style={{ strokeWidth: xray ? 3.8 : 1.5, strokeLinejoin: 'round' }}
          />
          <path
            d={ch.stripesPath}
            fill={xray ? rgba(xrayBright, 0.22) : charDark}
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
            opacity={0.68}
            style={{ strokeWidth: 1.4 }}
          />
        )}
        <circle cx={ch.hinge[0] + 2} cy={ch.hinge[1] + 2} r="3.2" fill={xray ? xrayBright : charDark} />
        {ch.eyes.map((eye, idx) => (
          <g key={`ce-${idx}`} transform={`translate(${eye.cx}, ${eye.cy}) scale(1, ${eyeScaleY})`}>
            <circle
              cx="0"
              cy="0"
              r={eye.r}
              fill={xray ? 'none' : charDark}
              stroke={xray ? xrayBright : 'none'}
              style={{ strokeWidth: xray ? 3.0 : 0 }}
            />
            {!xray && <circle cx="-2.5" cy="-2.6" r="2.6" fill={charHi} />}
          </g>
        ))}
      </svg>
    </div>
  );
};

const renderScene = (t) => {
  const xray = t < C.xrayEnd;
  const cx = width * 0.5;
  const cy = height * 0.5;

  const spinU = clamp(t / C.xrayEnd);
  const spinE = Math.pow(spinU, 2.4);
  const rotX = xray ? 46 * (1 - spinE) : 0;
  const rotZ = xray ? -40 * (1 - spinE) : 0;
  const stageScale = xray ? 1.18 - 0.18 * spinE : 1.0 + 0.015 * clamp((t - C.xrayEnd) / 0.85);

  const landU = clamp((t - C.xrayEnd) / 0.16);
  const landScale = xray ? 1 : 0.96 + 0.04 * easeOutBack(landU);

  const exitU = clamp((t - C.exitStart) / 0.28);
  const exitE = easeInExpo(exitU);
  const exitOut = easeOutExpo(exitU);

  const phoneW = 468 * scale;
  const phoneTopY = height * (isPortrait ? 0.76 : 0.79);

  return (
    <div style={{ ...A, inset: 0, background: '#000000', overflow: 'hidden' }}>
      {dots.map(([dx, dy, r], idx) => (
        <div
          key={`d-${idx}`}
          style={{
            ...A,
            left: cx + dx * width + Math.sin(t * 1.6 + idx) * 14 * scale,
            top: cy + dy * height + Math.cos(t * 1.2 + idx) * 12 * scale,
            width: r * (xray ? 2.2 : 1.2) * scale,
            height: r * (xray ? 2.2 : 1.2) * scale,
            borderRadius: '50%',
            background: xray ? xrayCol : 'rgba(255,255,255,0.22)',
            opacity: xray ? 0.18 : 0.20,
          }}
        />
      ))}

      <div
        style={{
          ...A,
          inset: 0,
          transform: `perspective(${1100 * scale}px) scale(${stageScale * landScale}) rotateX(${rotX}deg) rotateZ(${rotZ}deg)`,
          transformOrigin: '50% 50%',
        }}
      >
        <div
          style={{
            ...A,
            left: cx,
            top: cy - 68 * scale,
            width: 580 * scale,
            transform: 'translate(-50%, -50%)',
          }}
        >
          {/* User Prompt Bubble */}
          <div
            style={{
              display: 'flex',
              justifyContent: 'flex-end',
              marginBottom: 24 * scale,
              transform: `translateY(${-460 * exitE * scale}px) scale(${1 - 0.1 * exitE})`,
              opacity: 1 - exitE,
            }}
          >
            <div
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 12 * scale,
                padding: `${17 * scale}px ${28 * scale}px`,
                borderRadius: 24 * scale,
                background: xray ? xrayBubbleFill : '#F5F5F7',
                border: xray ? `${2.8 * scale}px solid ${xrayCol}` : '1px solid rgba(255,255,255,0.4)',
                boxShadow: xray
                  ? `0 0 ${10 * scale}px ${rgba(xrayCol, 0.22)}`
                  : `0 ${10 * scale}px ${26 * scale}px rgba(0,0,0,0.55)`,
                color: xray ? xrayBright : '#0D0E12',
                fontFamily: `${C.fontSans}, sans-serif`,
                fontWeight: 600,
                fontSize: Math.min(30 * scale, (490 * scale) / Math.max(1, String(C.userPrompt || '').length * 0.56)),
                letterSpacing: '-0.015em',
                textShadow: xray ? `0 0 ${6 * scale}px ${rgba(xrayCol, 0.4)}` : 'none',
                whiteSpace: 'nowrap',
              }}
            >
              <span>{C.userPrompt}</span>
              <svg width={26 * scale} height={26 * scale} viewBox="0 0 24 24" fill="none">
                <path
                  d="M12 2L14.4 9.6L22 12L14.4 14.4L12 22L9.6 14.4L2 12L9.6 9.6L12 2Z"
                  fill={xray ? 'none' : C.accent}
                  stroke={xray ? xrayBright : sparkStroke}
                  style={{ strokeWidth: xray ? 2.2 : 1.2, strokeLinejoin: 'round' }}
                />
              </svg>
            </div>
          </div>

          {/* AI Reply Row */}
          <div style={{ display: 'flex', alignItems: 'center', gap: 18 * scale }}>
            <div
              style={{
                transform: `translate(${155 * exitOut * scale}px, ${15 * exitOut * scale}px) scale(${1 + 0.34 * exitOut})`,
              }}
            >
              {renderCharacter(t, 76 * scale, xray)}
            </div>

            <div
              style={{
                position: 'relative',
                padding: `${18 * scale}px ${26 * scale}px`,
                borderRadius: 24 * scale,
                background: xray ? xrayBubbleFill : 'rgba(32, 34, 39, 0.96)',
                border: xray
                  ? `${2.4 * scale}px solid ${xrayCol}`
                  : `${1.5 * scale}px solid rgba(255,255,255,0.14)`,
                boxShadow: xray
                  ? `0 0 ${9 * scale}px ${rgba(xrayCol, 0.20)}`
                  : `0 ${12 * scale}px ${28 * scale}px rgba(0,0,0,0.6)`,
                color: xray ? xrayBright : '#F2F3F7',
                fontFamily: `${C.fontSans}, sans-serif`,
                fontWeight: 500,
                fontSize: Math.min(28 * scale, (420 * scale) / Math.max(1, Math.max(String(C.replyLine1 || '').length, String(C.replyPrefix || '').length + String(C.replyTokenLabel || '').length + 3) * 0.56)),
                lineHeight: 1.32,
                letterSpacing: '-0.01em',
                opacity: 1 - exitOut * 0.98,
                transform: `scale(${1 - 0.08 * exitOut})`,
              }}
            >
              <div>{C.replyLine1}</div>
              <div style={{ display: 'flex', alignItems: 'center', gap: 10 * scale, marginTop: 4 * scale }}>
                <span style={{ opacity: 0.78 }}>{C.replyPrefix}</span>
                <span
                  style={{
                    display: 'inline-flex',
                    alignItems: 'center',
                    justifyContent: 'center',
                    width: 34 * scale,
                    height: 34 * scale,
                    flexShrink: 0,
                    borderRadius: '50%',
                    background: xray ? 'none' : (C.replyTokenColor === 'accent' ? C.accent : C.replyTokenColor),
                    border: xray ? `${2 * scale}px solid ${xrayCol}` : '1px solid rgba(255,255,255,0.3)',
                  }}
                >
                  {renderCutIcon(xray ? xrayBright : '#FFFFFF', 18 * scale)}
                </span>
                <span style={{ fontWeight: 600, color: xray ? xrayBright : '#FFFFFF' }}>{C.replyTokenLabel}</span>
              </div>
            </div>
          </div>

          {exitU > 0.05 && (
            <div
              style={{
                ...A,
                left: 310 * scale,
                top: 98 * scale,
                width: 96 * scale,
                height: 96 * scale,
                borderRadius: '50%',
                transform: `translate(-50%, -50%) scale(${0.45 + 0.55 * exitOut})`,
                background: 'radial-gradient(circle at 30% 25%, rgba(255,255,255,0.20), rgba(255,255,255,0) 55%), #17181C',
                border: `${2 * scale}px solid rgba(255,255,255,0.28)`,
                boxShadow: `0 0 ${10 * scale}px ${rgba(C.accent, 0.16)}`,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                opacity: exitOut,
              }}
            >
              {renderCutIcon('#FFFFFF', 46 * scale)}
            </div>
          )}
        </div>

        {/* Top Bezel of Glass Phone with metallic titanium edge thickness & lit rim */}
        <div
          style={{
            ...A,
            left: cx - phoneW / 2 - 4 * scale,
            top: phoneTopY - 4 * scale,
            width: phoneW + 8 * scale,
            height: 468 * scale,
            borderRadius: `${66 * scale}px ${66 * scale}px 0 0`,
            background: xray
              ? rgba(mixHex(xrayCol, '#000000', 0.16), 0.24)
              : 'linear-gradient(125deg, #6E7582 0%, #2B2F36 30%, #868E9C 56%, #24272D 100%)',
            border: xray ? `${2.2 * scale}px solid ${rgba(xrayCol, 0.45)}` : 'none',
          }}
        />
        <div
          style={{
            ...A,
            left: cx - phoneW / 2,
            top: phoneTopY,
            width: phoneW,
            height: 460 * scale,
            borderRadius: `${62 * scale}px ${62 * scale}px 0 0`,
            background: xray
              ? rgba(mixHex(xrayCol, '#000000', 0.12), 0.20)
              : 'linear-gradient(168deg, #1B1D22 0%, #0A0B0E 36%, #030305 100%)',
            borderTop: xray ? `${3.2 * scale}px solid ${xrayBright}` : `${3.2 * scale}px solid rgba(235, 240, 250, 0.68)`,
            borderLeft: xray ? `${3.0 * scale}px solid ${xrayCol}` : `${2.8 * scale}px solid rgba(205, 214, 228, 0.45)`,
            borderRight: xray ? `${3.0 * scale}px solid ${xrayCol}` : `${2.6 * scale}px solid rgba(150, 158, 172, 0.28)`,
            borderBottom: 'none',
            boxShadow: xray
              ? `0 0 ${12 * scale}px ${rgba(xrayCol, 0.22)}`
              : `0 -${8 * scale}px ${32 * scale}px rgba(0,0,0,0.9), inset 0 ${3 * scale}px ${12 * scale}px rgba(255,255,255,0.16)`,
            overflow: 'hidden',
          }}
        >
          <div
            style={{
              ...A,
              left: '50%',
              top: 28 * scale,
              width: 118 * scale,
              height: 30 * scale,
              borderRadius: 16 * scale,
              background: xray ? 'none' : '#020203',
              border: xray ? `${2.2 * scale}px solid ${xrayCol}` : `${1.2 * scale}px solid rgba(255,255,255,0.12)`,
              transform: 'translateX(-50%)',
            }}
          />
          {!xray && (
            <div
              style={{
                ...A,
                left: -phoneW * 0.2,
                top: -20 * scale,
                width: phoneW * 1.3,
                height: 240 * scale,
                background: 'linear-gradient(142deg, rgba(255,255,255,0.10) 0%, rgba(255,255,255,0.03) 34%, rgba(255,255,255,0) 60%)',
                transform: 'rotate(-10deg)',
              }}
            />
          )}
        </div>
      </div>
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
