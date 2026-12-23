// size: 1920x1280 (responsive to 16:9 and 9:16)
// Dark Orbit — Scene 8: Tilted green X-ray word unwinds flat into calm centered text, which splits
// open as tiny tokens flash inside the gap and the clapperboard character rockets through on two
// thin, flickering light streaks (~1.45 body lengths) as the camera closes in and banks hard with
// directional motion blur on the words on both sides.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, fps, width, height }) {
const CONFIG = {
  accent: '#1CF572',
  xray: '', // optional override; defaults to shade of accent
  trailCore: '', // optional override; defaults to pale tint of accent
  characterColor: '', // optional override; defaults to light tint of accent
  fontSans: 'Inter',
  xrayWord: 'Edit by chat',
  leftWord: 'Edit',
  rightWord: 'by chat',
  xrayEnd: 0.38,
  splitStart: 0.44,
  rocketStart: 0.72,
  bankStart: 0.96,
  // Single CONFIG value (SVG paths) for the clapperboard character; replace to use your own.
  character: {
    viewBox: '0 0 120 112',
    bodyPath: 'M18 42 H102 A8 8 0 0 1 110 50 V92 A14 14 0 0 1 96 106 H24 A14 14 0 0 1 10 92 V50 A8 8 0 0 1 18 42 Z',
    topBarPath: 'M16 16 H104 A6 6 0 0 1 110 22 V34 A4 4 0 0 1 106 38 H14 A4 4 0 0 1 10 34 V22 A6 6 0 0 1 16 16 Z',
    stripesPath: 'M24 16 L38 16 L28 38 L14 38 Z M52 16 L66 16 L56 38 L42 38 Z M80 16 L94 16 L84 38 L70 38 Z',
    hinge: [14, 38],
    eyes: [{ cx: 43, cy: 74, r: 9.2 }, { cx: 77, cy: 74, r: 9.2 }],
  },
  miniTokens: [
    { bg: '#E63B3B', fg: '#FFFFFF', icon: 'cut' },
    { bg: '#F4F5F7', fg: '#111216', icon: 'caption' },
    { bg: 'accent', fg: '#FFFFFF', icon: 'music' },
    { bg: '#2B6BFF', fg: '#FFFFFF', icon: 'colour' },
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
const xrayBright = mixHex(xrayCol, '#ffffff', 0.72);
const xrayWordFill = rgba(mixHex(xrayCol, '#000000', 0.16), 0.24);
const charCol = C.characterColor || mixHex(C.accent, '#ffffff', 0.82);
const charStroke = mixHex(charCol, '#ffffff', 0.36);
const charDark = mixHex(charCol, '#000000', 0.10);
const charHi = mixHex(charCol, '#ffffff', 0.10);
const streakMid = C.trailCore || mixHex(C.accent, '#ffffff', 0.40);
const speedTint = mixHex(C.accent, '#ffffff', 0.22);
const corrInner = mixHex(C.accent, '#000000', 0.24);
const corrMid = mixHex(C.accent, '#000000', 0.12);
const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -9 * x));
const easeInExpo = (x) => (x <= 0 ? 0 : Math.pow(2, 8 * x - 8));
const easeInOutCubic = (x) => (x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2);

const renderIcon = (kind, color, sz) => {
  const st = { strokeWidth: 2.7, strokeLinecap: 'round', strokeLinejoin: 'round' };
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
      <circle cx="12" cy="8.5" r="1.5" fill={color} />
      <circle cx="8.8" cy="13.8" r="1.5" fill={color} />
      <circle cx="15.2" cy="13.8" r="1.5" fill={color} />
    </svg>
  );
};

// Fine speed-lines streaking past along the local Y flight corridor
const speedLines = [
  [-210, -240, 88, 0.24], [195, -180, 74, 0.22], [-145, 90, 96, 0.20],
  [162, 130, 82, 0.22], [-255, 25, 68, 0.18], [248, -60, 90, 0.18],
  [-88, -295, 64, 0.16], [112, 235, 76, 0.16],
];

const base = Math.min(width, height);
const isPortrait = height > width;
const scale = (base / 1280) * (isPortrait ? 0.94 : 1.38);

const renderScene = (t) => {
  const cx = width * 0.5;
  const cy = height * 0.5;

  // === PART A: GREEN X-RAY OUTLINED WORD UNWINDING (0.00 - 0.38s) ===
  if (t < C.xrayEnd) {
    const u = clamp(t / C.xrayEnd);
    const e = Math.pow(u, 2.6);
    const rotZ = -34 * (1 - e);
    const rotX = 24 * (1 - e);
    const sc = 1.32 - 0.32 * e;
    const svgW = 860 * scale;
    const svgH = 220 * scale;
    const xrayFs = Math.min(72, Math.round(780 / Math.max(1, String(C.xrayWord || '').length * 0.56)));
    return (
      <div style={{ ...A, inset: 0, background: '#000000', overflow: 'hidden' }}>
        <div
          style={{
            ...A,
            left: cx,
            top: cy,
            transform: `translate(-50%, -50%) perspective(${1000 * scale}px) scale(${sc}) rotateX(${rotX}deg) rotateZ(${rotZ}deg)`,
          }}
        >
          <svg width={svgW} height={svgH} viewBox="0 0 860 220" style={{ overflow: 'visible' }}>
            <text
              x="430"
              y="130"
              fill="none"
              stroke={xrayCol}
              opacity={0.16}
              style={{
                fontFamily: `${C.fontSans}, sans-serif`,
                fontWeight: 600,
                fontSize: xrayFs,
                textAnchor: 'middle',
                letterSpacing: '-0.02em',
                strokeWidth: 5.5,
              }}
            >
              {C.xrayWord}
            </text>
            <text
              x="430"
              y="130"
              fill={xrayWordFill}
              stroke={xrayBright}
              style={{
                fontFamily: `${C.fontSans}, sans-serif`,
                fontWeight: 600,
                fontSize: xrayFs,
                textAnchor: 'middle',
                letterSpacing: '-0.02em',
                strokeWidth: 2.5,
              }}
            >
              {C.xrayWord}
            </text>
          </svg>
        </div>
      </div>
    );
  }

  // === PART B & C: LINE OPENS + CLAPPERBOARD CHARACTER ROCKETS THROUGH ON THIN STREAKS (0.38 - 1.60s) ===
  const splitU = clamp((t - C.splitStart) / 0.36);
  const splitE = easeInOutCubic(splitU);

  const rocketU = clamp((t - C.rocketStart) / 0.88);
  const arriveE = easeOutExpo(clamp((t - C.rocketStart) / 0.24));
  const surgeE = easeInExpo(clamp((t - 1.32) / 0.28));
  const charY = (290 * (1 - arriveE) + 4 * arriveE - 480 * surgeE) * scale;

  const bankU = clamp((t - C.bankStart) / 0.24);
  const bankE = easeInOutCubic(bankU);

  // Closer camera & dramatic bank matching ref_10.15 / ref_10.35
  const camRotX = 50 * bankE;
  const camRotZ = -44 * bankE;
  const camScale = 1.0 + 1.46 * bankE;
  const camShiftX = -16 * bankE * scale;
  const camShiftY = 24 * bankE * scale;

  const gapHalf = (12 + 148 * splitE + 18 * bankE) * scale;
  const maxSideChars = Math.max(1, String(C.leftWord || '').length, String(C.rightWord || '').length);
  const availSideW = Math.max(160 * scale, cx - 190 * scale - width * 0.04);
  const fontSize = Math.min(46 * scale, availSideW / (maxSideChars * 0.56));

  const miniWindow = t >= 0.46 && t < 0.74;
  const miniStep = Math.floor(Math.max(0, t - 0.46) / 0.09);

  // Character body size & thin light streak length (~1.45 body lengths max, with slight flicker)
  const charW = 104 * scale;
  const charH = charW * (112 / 120);
  const baseStreakLen = charH * (1.18 + 0.30 * clamp(rocketU * 1.4));
  const flickL = 0.85 + 0.15 * (0.5 + 0.5 * Math.sin(t * 79 + 0.5) * Math.cos(t * 127));
  const flickR = 0.85 + 0.15 * (0.5 + 0.5 * Math.sin(t * 87 + 2.3) * Math.cos(t * 113));
  const streakLenL = baseStreakLen * flickL;
  const streakLenR = baseStreakLen * flickR;

  // Clapper pops open on launch, snaps tight aerodynamic shut with subtle thrust vibration in flight
  const launchClap = t >= C.rocketStart && t < C.rocketStart + 0.22
    ? 20 * Math.sin(((t - C.rocketStart) / 0.22) * Math.PI)
    : 2.5 * Math.abs(Math.sin(t * 42)) * bankE;

  const chaseTokOp = clamp((t - 0.94) / 0.14) * clamp(1 - (t - 1.48) / 0.12);
  const wordOp = 1 - clamp((t - 1.42) / 0.18);

  // Directional smear blur along the flight axis (local Y inside the banked 3D stage)
  const renderMotionWord = (text, alignLeft, baseBlurPx) => {
    const smearAmp = bankE * (alignLeft ? 10 : 17) * scale;
    const dofBlur = bankE * baseBlurPx * scale;
    const taps = smearAmp > 1.2
      ? [
          [-1.0, 0.08],
          [-0.66, 0.13],
          [-0.33, 0.19],
          [0.0, 0.32],
          [0.33, 0.19],
          [0.66, 0.13],
          [1.0, 0.08],
        ]
      : [[0, 1]];

    return (
      <div
        style={{
          ...A,
          left: alignLeft ? -gapHalf : gapHalf,
          top: 0,
          transform: alignLeft ? 'translate(-100%, -50%)' : 'translate(0%, -50%)',
          fontFamily: `${C.fontSans}, sans-serif`,
          fontWeight: 600,
          fontSize,
          letterSpacing: '-0.02em',
          color: '#FFFFFF',
          whiteSpace: 'nowrap',
          opacity: wordOp,
        }}
      >
        {/* Invisible spacer to lock layout box */}
        <span style={{ visibility: 'hidden' }}>{text}</span>
        {taps.map(([offset, weight], idx) => (
          <span
            key={`mw-${idx}`}
            style={{
              ...A,
              left: 0,
              top: offset * smearAmp,
              opacity: weight,
              filter: dofBlur > 0.6 ? `blur(${dofBlur}px)` : 'none',
            }}
          >
            {text}
          </span>
        ))}
      </div>
    );
  };

  const ch = C.character;

  return (
    <div style={{ ...A, inset: 0, background: '#000000', overflow: 'hidden' }}>
      <div
        style={{
          ...A,
          left: cx + camShiftX,
          top: cy + camShiftY,
          width: 0,
          height: 0,
          transform: `perspective(${1000 * scale}px) scale(${camScale}) rotateX(${camRotX}deg) rotateZ(${camRotZ}deg)`,
        }}
      >
        {/* Subtle dark cool-slate corridor oval — haze cut ~2/3 so blacks stay pure #000000 */}
        {splitU > 0.1 && (
          <div
            style={{
              ...A,
              left: 0,
              top: 0,
              width: (340 + 180 * bankE) * scale,
              height: (740 + 140 * bankE) * scale,
              borderRadius: '50%',
              transform: 'translate(-50%, -50%)',
              background: `radial-gradient(ellipse at 50% 48%, ${rgba(corrInner, 0.14 + 0.10 * bankE)} 0%, ${rgba(corrMid, 0.08 + 0.06 * bankE)} 46%, rgba(0,0,0,0) 70%)`,
            }}
          />
        )}

        {/* Hairline speed streaks zipping along the flight corridor */}
        {rocketU > 0.05 &&
          speedLines.map(([sx, sy, sl, so], idx) => {
            const loopY = ((sy + t * 520 + idx * 70) % 720) - 360;
            return (
              <div
                key={`sl-${idx}`}
                style={{
                  ...A,
                  left: sx * scale,
                  top: loopY * scale,
                  width: 1.4 * scale,
                  height: sl * scale,
                  background: `linear-gradient(180deg, rgba(255,255,255,0) 0%, ${rgba(speedTint, 0.45)} 50%, rgba(255,255,255,0) 100%)`,
                  opacity: so * clamp(rocketU * 3) * wordOp,
                }}
              />
            );
          })}

        {/* Left & Right words with directional blur along the motion axis */}
        {renderMotionWord(C.leftWord, true, 2.0)}
        {renderMotionWord(C.rightWord, false, 5.2)}

        {/* Tiny round tokens flashing inside the opening gap (0.46 - 0.74s) */}
        {miniWindow && (
          <div
            style={{
              ...A,
              left: 0,
              top: 0,
              transform: 'translate(-50%, -50%)',
              display: 'flex',
              gap: 12 * scale,
              alignItems: 'center',
            }}
          >
            {[0, 1].map((j) => {
              const tk = C.miniTokens[(miniStep + j) % C.miniTokens.length];
              return (
                <div
                  key={`mn-${j}`}
                  style={{
                    width: 34 * scale,
                    height: 34 * scale,
                    borderRadius: '50%',
                    background: tk.bg === 'accent' ? C.accent : tk.bg,
                    border: `${1.5 * scale}px solid rgba(255,255,255,0.3)`,
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'center',
                  }}
                >
                  {renderIcon(tk.icon, tk.fg, 16 * scale)}
                </div>
              );
            })}
          </div>
        )}

        {/* Companion tokens peeling off ahead & right of the flying character in 3D chase */}
        {chaseTokOp > 0.01 && (
          <div style={{ opacity: chaseTokOp }}>
            <div
              style={{
                ...A,
                left: -24 * scale,
                top: charY - 108 * scale,
                width: 96 * scale,
                height: 62 * scale,
                borderRadius: 999,
                transform: 'translate(-50%, -50%)',
                background: 'radial-gradient(circle at 30% 25%, rgba(255,255,255,0.4), rgba(255,255,255,0) 56%), #F4F5F7',
                boxShadow: `0 ${10 * scale}px ${22 * scale}px rgba(0,0,0,0.75)`,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                filter: `blur(${4.2 * scale}px)`,
              }}
            >
              {renderIcon('caption', '#111216', 36 * scale)}
            </div>
            <div
              style={{
                ...A,
                left: 88 * scale,
                top: charY - 26 * scale,
                width: 78 * scale,
                height: 78 * scale,
                borderRadius: '50%',
                transform: 'translate(-50%, -50%)',
                background: '#101216',
                border: `${1.8 * scale}px solid rgba(255,255,255,0.22)`,
                boxShadow: `0 ${8 * scale}px ${18 * scale}px rgba(0,0,0,0.8)`,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                filter: `blur(${1.6 * scale}px)`,
              }}
            >
              {renderIcon('cut', '#FFFFFF', 36 * scale)}
            </div>
          </div>
        )}

        {/* Clapperboard Character + TWO thin tapered flickering light streaks (~1.45 body lengths) */}
        {rocketU > 0 && (
          <div style={{ ...A, left: 0, top: charY }}>
            {/* Two thin luminous flickering light streaks (~1.45 body lengths, soft feathered glow fading to nothing) */}
            {[-25, 25].map((offX, idx) => {
              const sLen = idx === 0 ? streakLenL : streakLenR;
              const flk = idx === 0 ? flickL : flickR;
              return (
                <div
                  key={`stk-${idx}`}
                  style={{
                    ...A,
                    left: offX * scale,
                    top: charH * 0.42,
                    width: 0,
                    height: 0,
                  }}
                >
                  {/* Soft luminous outer sheath */}
                  <div
                    style={{
                      ...A,
                      left: 0,
                      top: 0,
                      width: 14 * scale,
                      height: sLen,
                      transform: 'translateX(-50%)',
                      clipPath: 'polygon(14% 0%, 86% 0%, 54% 100%, 46% 100%)',
                      background: `linear-gradient(180deg, ${rgba(C.accent, 0.52 * flk)} 0%, ${rgba(C.accent, 0.22 * flk)} 38%, ${rgba(C.accent, 0)} 100%)`,
                      filter: `blur(${4.2 * scale}px)`,
                    }}
                  />
                  {/* Thin hot white-accent streak core */}
                  <div
                    style={{
                      ...A,
                      left: 0,
                      top: 0,
                      width: 5.2 * scale,
                      height: sLen * 0.94,
                      transform: 'translateX(-50%)',
                      clipPath: 'polygon(10% 0%, 90% 0%, 54% 100%, 46% 100%)',
                      background: `linear-gradient(180deg, rgba(255,255,255,${0.98 * flk}) 0%, ${rgba(streakMid, 0.86 * flk)} 16%, ${rgba(C.accent, 0.44 * flk)} 46%, ${rgba(C.accent, 0)} 100%)`,
                      filter: `blur(${1.0 * scale}px)`,
                    }}
                  />
                </div>
              );
            })}

            {/* Tight glow close to character thrusters */}
            <div
              style={{
                ...A,
                left: 0,
                top: 10 * scale,
                width: 118 * scale,
                height: 118 * scale,
                borderRadius: '50%',
                transform: 'translate(-50%, -42%)',
                background: `radial-gradient(circle, ${rgba(C.accent, 0.18)} 0%, ${rgba(C.accent, 0.03)} 48%, rgba(0,0,0,0) 70%)`,
              }}
            />

            {/* Clapperboard Character */}
            <div
              style={{
                ...A,
                left: 0,
                top: 0,
                transform: 'translate(-50%, -50%)',
              }}
            >
              <svg width={charW} height={charH} viewBox={ch.viewBox} fill="none" style={{ overflow: 'visible' }}>
                <g transform={`rotate(${-launchClap}, ${ch.hinge[0]}, ${ch.hinge[1]})`}>
                  <path
                    d={ch.topBarPath}
                    fill={charCol}
                    stroke={charStroke}
                    style={{ strokeWidth: 2.2, strokeLinejoin: 'round' }}
                  />
                  <path d={ch.stripesPath} fill={charDark} />
                </g>
                <path
                  d={ch.bodyPath}
                  fill={charCol}
                  stroke={charStroke}
                  style={{ strokeWidth: 2.2, strokeLinejoin: 'round' }}
                />
                <circle cx={ch.hinge[0] + 2} cy={ch.hinge[1] + 2} r="3.2" fill={charDark} />
                {ch.eyes.map((eye, idx) => (
                  <g key={`fe-${idx}`} transform={`translate(${eye.cx}, ${eye.cy})`}>
                    <circle cx="0" cy="0" r={eye.r} fill={charDark} />
                    <circle cx="-2.6" cy="-2.6" r="2.7" fill={charHi} />
                  </g>
                ))}
              </svg>
            </div>
          </div>
        )}
      </div>
    </div>
  );
};

const useBlur = time < C.xrayEnd || time >= C.rocketStart;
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
