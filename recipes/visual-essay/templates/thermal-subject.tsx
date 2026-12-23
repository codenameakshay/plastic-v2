// size: 1440x1080 (works at 4:3 and 9:16)
// Visual essay: thermal-color silhouette of a real person (mode: 'profile') or rising hand (mode: 'hand')
// from Pexels video with `matte: true` and an SVG thermal gradient map (black -> purple -> red -> orange -> white).
// Edit CONFIG only. Times are seconds from the start of THIS clip.
// Assets: subject = stock video of a person side-profile or rising hand, bound with `matte: true`.
export default function Graphic({ time, frame, fps, width, height, assets }) {
const CONFIG = {
  mode: 'profile', // 'profile' (flat answer + pivot + day return) | 'hand' (split text left/right + fingertip sparks)
  font: 'Inter Tight',
  dark: '#151216',
  paper: '#dad7db',
  whiteText: '#fff6eb',
  inkText: '#2b1e16',
  // For mode === 'profile':
  phrase1: [
    { text: 'we', at: 0.14 },
    { text: "don't", at: 0.42 },
    { text: 'memorize', at: 0.62 },
    { text: 'them.', at: 1.05 },
  ],
  pivotAt: 1.42,
  phrase2: [
    { text: 'we', at: 1.50 },
    { text: 'just', at: 1.84 },
    { text: 'feel', at: 2.04 },
    { text: 'them.', at: 2.27 },
  ],
  dayReturnStart: 1.75,
  dayReturnEnd: 2.38,
  burnWipeStart: 2.42,
  burnWipeEnd: 2.667,
  // For mode === 'hand':
  leftWords: [
    { text: 'through', at: 0.15 },
    { text: 'the', at: 0.44 },
    { text: "mind's", at: 0.54 },
  ],
  rightWords: [
    { text: 'own', at: 0.86 },
    { text: 'way', at: 1.02 },
    { text: 'to', at: 1.19 },
  ],
  handWarmEndStart: 1.72,
  handWarmEnd: 2.083,
  // Subject framing tweak (flipX: true to face left if stock faces right)
  flipX: false,
  subjectScale: 1.0,
};

const C = CONFIG;
const F = typeof frame === 'number' ? frame : Math.round(time * (fps || 24));
const isPortrait = height > width;
const u = Math.min(width, height) / 1080;
const cx = width / 2;
const cy = height / 2;
const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
const eo3 = (x) => 1 - Math.pow(1 - clamp(x), 3);
const eio = (x) => { const t = clamp(x); return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2; };
const A = { position: 'absolute' };
const subject = assets && assets.subject;

// Subtle film dust specks on near-black (deterministic per frame)
const specks = [
  { x: 0.12, y: 0.22, r: 2.0 }, { x: 0.34, y: 0.78, r: 1.5 },
  { x: 0.77, y: 0.18, r: 2.2 }, { x: 0.86, y: 0.64, r: 1.6 },
  { x: 0.21, y: 0.42, r: 1.4 },
];

// Render word list with 3-frame pixel-smear arrival and optional caret
const renderWords = (list, color, glow, fontSize, showCaretAt) => {
  const shown = list.filter((w) => time >= w.at);
  if (!shown.length) return null;
  const last = shown[shown.length - 1];
  const lastDt = time - last.at;
  const caretW = lastDt < 0.08 ? 22 * u : lastDt < 0.22 ? 4 * u : 0;
  return (
    <span style={{
      fontFamily: `${C.font}, Inter, sans-serif`, fontWeight: 700,
      fontSize, color, letterSpacing: '-0.055em',
      textShadow: glow ? '0 0 12px rgba(255,190,130,0.48)' : 'none',
      display: 'inline-flex', flexWrap: 'wrap', alignItems: 'center', gap: `${fontSize * 0.22}px`,
    }}>
      {shown.map((w, i) => {
        const dt = time - w.at;
        const p = eo3(clamp(dt / 0.11));
        const blurPx = dt < 0.09 ? (1 - dt / 0.09) * 8 * u : 0;
        return (
          <span key={`${w.text}-${i}`} style={{
            display: 'inline-block', opacity: 0.35 + 0.65 * p,
            transform: `scaleX(${1 + (1 - p) * 0.24})`,
            filter: blurPx > 0.25 ? `blur(${blurPx.toFixed(1)}px)` : 'none',
          }}>{w.text}</span>
        );
      })}
      {showCaretAt && caretW > 0 ? (
        <span style={{
          display: 'inline-block', width: caretW, height: fontSize * 0.92,
          background: color, marginLeft: 4 * u,
          boxShadow: glow ? '0 0 8px rgba(255,210,160,0.55)' : 'none',
        }} />
      ) : null}
    </span>
  );
};

// Warm-up phase (0..0.28s): purple-magenta rising into hot orange-yellow
const warmIn = eo3(clamp(time / 0.32));

if (C.mode === 'profile') {
  const dayP = eio(clamp((time - C.dayReturnStart) / (C.dayReturnEnd - C.dayReturnStart)));
  const burnP = clamp((time - C.burnWipeStart) / (C.burnWipeEnd - C.burnWipeStart));
  const activePhrase = time < C.pivotAt ? C.phrase1 : C.phrase2;

  // Interpolate background near-black -> warm mauve -> off-white paper
  const lerp = (a, b, t) => Math.round(a + (b - a) * t);
  const bgR = lerp(21, 218, dayP);
  const bgG = lerp(18, 215, dayP);
  const bgB = lerp(22, 219, dayP);
  const bgColor = `rgb(${bgR},${bgG},${bgB})`;
  const textColor = dayP > 0.52 ? C.inkText : C.whiteText;

  // Thermal LUT shifts from cool purple on entrance -> hot orange/yellow -> dark ink silhouette on day return
  const cool = 1 - warmIn;
  const rVals = dayP > 0.45
    ? `${(0.18 * (1 - dayP) + 0.14 * dayP).toFixed(2)} ${(0.28 * (1 - dayP) + 0.18 * dayP).toFixed(2)} ${(0.36 * (1 - dayP) + 0.22 * dayP).toFixed(2)} ${(0.45 * (1 - dayP) + 0.26 * dayP).toFixed(2)} ${(0.52 * (1 - dayP) + 0.30 * dayP).toFixed(2)}`
    : `${(0.20 + 0.54 * warmIn).toFixed(2)} ${(0.48 + 0.44 * warmIn).toFixed(2)} ${(0.78 + 0.20 * warmIn).toFixed(2)} ${(0.92 + 0.08 * warmIn).toFixed(2)} 1.00`;
  const gVals = dayP > 0.45
    ? `${(0.14 * (1 - dayP) + 0.12 * dayP).toFixed(2)} ${(0.22 * (1 - dayP) + 0.16 * dayP).toFixed(2)} ${(0.28 * (1 - dayP) + 0.20 * dayP).toFixed(2)} ${(0.36 * (1 - dayP) + 0.24 * dayP).toFixed(2)} ${(0.44 * (1 - dayP) + 0.28 * dayP).toFixed(2)}`
    : `${(0.05 + 0.14 * warmIn).toFixed(2)} ${(0.10 + 0.32 * warmIn).toFixed(2)} ${(0.22 + 0.40 * warmIn).toFixed(2)} ${(0.58 + 0.28 * warmIn).toFixed(2)} ${(0.90 + 0.09 * warmIn).toFixed(2)}`;
  const bVals = dayP > 0.45
    ? `${(0.16 * (1 - dayP) + 0.14 * dayP).toFixed(2)} ${(0.24 * (1 - dayP) + 0.18 * dayP).toFixed(2)} ${(0.30 * (1 - dayP) + 0.22 * dayP).toFixed(2)} ${(0.38 * (1 - dayP) + 0.26 * dayP).toFixed(2)} ${(0.45 * (1 - dayP) + 0.30 * dayP).toFixed(2)}`
    : `${(0.45 * cool + 0.08 * warmIn).toFixed(2)} ${(0.58 * cool + 0.04 * warmIn).toFixed(2)} ${(0.35 * cool + 0.05 * warmIn).toFixed(2)} ${(0.20 * cool + 0.18 * warmIn).toFixed(2)} ${(0.65 + 0.28 * warmIn).toFixed(2)}`;

  // Subject framing: right side in 4:3, full-bleed right edge & headroom-safe in 9:16
  const subjLeft = isPortrait ? width * 0.26 : width * 0.42;
  const subjW = isPortrait
    ? Math.max(820 * u * C.subjectScale, width - subjLeft + 24)
    : 880 * u * C.subjectScale;
  const subjTop = isPortrait ? height * 0.30 : height * 0.08;
  const breathY = Math.sin(time * 2.1) * 5 * u;
  const enterBlur = (1 - warmIn) * 14 * u;

  // Brief orbiting white/yellow spark lines around the head (like f96, f108, f116)
  const orbit1 = time >= 0.06 && time <= 0.30;
  const orbit2 = time >= 0.56 && time <= 0.98;

  return (
    <div style={{ ...A, inset: 0, background: bgColor, overflow: 'hidden' }}>
      {/* SVG thermal gradient map filter */}
      <svg width={1} height={1} style={{ position: 'absolute', opacity: 0, pointerEvents: 'none' }}>
        <defs>
          <filter id="thermalProfile" colorInterpolationFilters="sRGB">
            <feColorMatrix type="matrix" values="0.34 0.56 0.10 0 0.08  0.34 0.56 0.10 0 0.08  0.34 0.56 0.10 0 0.08  0 0 0 1 0" result="gray" />
            <feComponentTransfer in="gray" result="mapped">
              <feFuncR type="table" tableValues={rVals} />
              <feFuncG type="table" tableValues={gVals} />
              <feFuncB type="table" tableValues={bVals} />
            </feComponentTransfer>
          </filter>
        </defs>
      </svg>

      {/* Thermal outer glow behind subject */}
      <div style={{
        ...A, left: subjLeft + subjW * 0.12, top: subjTop + subjW * 0.08,
        width: subjW * 0.78, height: subjW * 0.95, borderRadius: '50%',
        background: `radial-gradient(circle, rgba(245,112,24,${0.32 * warmIn * (1 - dayP)}) 0%, rgba(180,25,35,${0.14 * warmIn * (1 - dayP)}) 52%, rgba(0,0,0,0) 75%)`,
      }} />

      {/* Real stock video person silhouette through matte + thermal gradient map */}
      <div style={{
        ...A, left: subjLeft, top: subjTop + breathY,
        width: subjW, height: height - subjTop + 80 * u,
        transform: `scaleX(${C.flipX ? -1 : 1})`,
        filter: `url(#thermalProfile) ${enterBlur > 0.3 ? `blur(${enterBlur.toFixed(1)}px)` : ''}`,
        opacity: 1 - clamp((burnP - 0.15) / 0.45),
      }}>
        {subject ? (
          <img src={subject.url} style={{ width: '100%', height: '100%', objectFit: 'cover', objectPosition: isPortrait ? '50% 6%' : '50% 18%' }} />
        ) : (
          /* Stand-in profile silhouette if asset missing during offline template check */
          <svg viewBox="0 0 400 520" style={{ width: '100%', height: '100%' }}>
            <defs>
              <radialGradient id="spGrad" cx="55%" cy="85%" r="80%">
                <stop offset="0%" stopColor="#ffffff" />
                <stop offset="45%" stopColor="#a0a0a0" />
                <stop offset="100%" stopColor="#353535" />
              </radialGradient>
            </defs>
            <path d="M 140 520 C 145 430, 175 395, 195 365 L 185 315 C 145 315, 125 302, 125 270 L 112 246 L 128 228 C 122 200, 130 175, 138 158 C 118 128, 135 80, 185 68 C 235 55, 295 82, 315 135 C 332 185, 318 250, 292 292 L 298 355 C 335 390, 365 445, 375 520 Z" fill="url(#spGrad)" />
          </svg>
        )}
      </div>

      {/* Hot white-yellow shoulder thermal hotspot overlay (adds organic heat core like f112) */}
      {dayP < 0.75 ? (
        <div style={{
          ...A, left: subjLeft + subjW * (isPortrait ? 0.38 : 0.24), top: height * 0.72,
          width: subjW * 0.56, height: height * 0.38, borderRadius: '50%',
          background: `radial-gradient(ellipse, rgba(255,250,210,${0.65 * warmIn * (1 - dayP)}) 0%, rgba(255,165,30,${0.25 * warmIn * (1 - dayP)}) 52%, rgba(0,0,0,0) 75%)`,
          mixBlendMode: 'screen',
          opacity: 1 - clamp(burnP * 2),
        }} />
      ) : null}

      {/* Brief orbiting halo/spark lines around head */}
      <svg width={width} height={height} style={{ ...A, inset: 0, pointerEvents: 'none' }}>
        {orbit1 ? (
          <ellipse cx={subjLeft + subjW * 0.45} cy={subjTop + subjW * 0.34} rx={165 * u} ry={42 * u}
            transform={`rotate(${-14 + time * 40} ${subjLeft + subjW * 0.45} ${subjTop + subjW * 0.34})`}
            fill="none" stroke="#ffd858" style={{ strokeWidth: 5 * u, opacity: 0.78 }} />
        ) : null}
        {orbit2 ? (
          <ellipse cx={subjLeft + subjW * 0.48} cy={subjTop + subjW * 0.32} rx={210 * u} ry={48 * u}
            transform={`rotate(${24 + (time - 0.56) * 28} ${subjLeft + subjW * 0.48} ${subjTop + subjW * 0.32})`}
            fill="none" stroke="#fff4e0"
            style={{ strokeWidth: 3 * u, strokeLinecap: 'round', strokeDasharray: `${280 * u} ${600 * u}`, opacity: 0.82 * Math.sin(clamp((time - 0.56) / 0.42) * Math.PI) }}
          />
        ) : null}
        {/* Subtle dust specks on dark */}
        {dayP < 0.5 ? specks.map((sp, i) => (
          <circle key={i} cx={((sp.x + (F % 3) * 0.004) % 1) * width} cy={sp.y * height} r={sp.r * u} fill="#fff6eb" style={{ opacity: 0.16 * (1 - dayP) }} />
        )) : null}
      </svg>

      {/* Left-centered flat answer & pivot text */}
      <div style={{
        ...A,
        left: isPortrait ? width * 0.08 : width * 0.10,
        top: isPortrait ? height * 0.18 : cy,
        width: isPortrait ? width * 0.84 : width * 0.38,
        transform: 'translateY(-50%)',
        opacity: 1 - clamp(burnP * 2.5),
      }}>
        {renderWords(activePhrase, textColor, dayP < 0.4, (isPortrait ? 70 : 42) * u, true)}
      </div>

      {/* Fast thermal-burn diagonal sweep wipe out at end (f152-f157) */}
      {burnP > 0 ? (
        <div style={{
          ...A, inset: 0,
          background: burnP < 0.45
            ? `linear-gradient(155deg, ${C.dark} ${Math.max(0, 62 - burnP * 110)}%, #b81d18 ${Math.max(15, 78 - burnP * 100)}%, #f7b728 ${Math.max(30, 92 - burnP * 90)}%, #fff5d6 100%)`
            : `radial-gradient(circle at 50% 52%, rgba(235,120,30,${(1 - burnP) * 0.6}) 0%, rgba(160,28,22,${(1 - burnP) * 0.75}) 32%, ${C.paper} ${Math.min(100, (burnP - 0.35) * 165)}%)`,
          opacity: clamp(burnP * 3.2),
        }} />
      ) : null}
    </div>
  );
}

// mode === 'hand': rising open thermal hand centered at bottom with split left/right text and fingertip sparks
const warmEndP = eio(clamp((time - C.handWarmEndStart) / (C.handWarmEnd - C.handWarmEndStart)));
const lerp = (a, b, t) => Math.round(a + (b - a) * t);
const bgColor = `rgb(${lerp(21, 95, warmEndP)},${lerp(18, 72, warmEndP)},${lerp(22, 82, warmEndP)})`;
const cool = 1 - warmIn;
const rVals = `${(0.24 + 0.38 * warmIn).toFixed(2)} ${(0.55 + 0.32 * warmIn).toFixed(2)} ${(0.84 + 0.14 * warmIn).toFixed(2)} 0.98 1.00`;
const gVals = `${(0.05 + 0.10 * warmIn).toFixed(2)} ${(0.12 + 0.25 * warmIn).toFixed(2)} ${(0.32 + 0.34 * warmIn).toFixed(2)} ${(0.64 + 0.22 * warmIn).toFixed(2)} 0.96`;
const bVals = `${(0.45 * cool + 0.08 * warmIn).toFixed(2)} ${(0.50 * cool + 0.05 * warmIn).toFixed(2)} ${(0.25 * cool + 0.06 * warmIn).toFixed(2)} ${(0.15 * cool + 0.18 * warmIn).toFixed(2)} 0.72`;

const handW = (isPortrait ? 640 : 620) * u * C.subjectScale;
const handRise = (1 - eo3(clamp(time / 0.38))) * 160 * u;
const enterBlur = (1 - warmIn) * 14 * u;
const splitSize = (isPortrait ? 60 : 39) * u;

// Tiny white sparks floating gently above fingertips
const sparks = [
  { x: -120, y: -150, ph: 0.2 }, { x: -45, y: -195, ph: 1.4 },
  { x: 40, y: -235, ph: 2.5 }, { x: 95, y: -110, ph: 3.7 },
];

return (
  <div style={{ ...A, inset: 0, background: bgColor, overflow: 'hidden' }}>
    <svg width={1} height={1} style={{ position: 'absolute', opacity: 0, pointerEvents: 'none' }}>
      <defs>
        <filter id="thermalHand" colorInterpolationFilters="sRGB">
          <feColorMatrix type="matrix" values="0.34 0.56 0.10 0 0.12  0.34 0.56 0.10 0 0.12  0.34 0.56 0.10 0 0.12  0 0 0 1 0" result="gray" />
          <feComponentTransfer in="gray">
            <feFuncR type="table" tableValues={rVals} />
            <feFuncG type="table" tableValues={gVals} />
            <feFuncB type="table" tableValues={bVals} />
          </feComponentTransfer>
        </filter>
      </defs>
    </svg>

    {/* Soft orange-crimson aura behind rising hand */}
    <div style={{
      ...A, left: cx - handW * 0.45, top: height * 0.28,
      width: handW * 0.9, height: height * 0.75, borderRadius: '50%',
      background: `radial-gradient(ellipse, rgba(245,120,25,${0.26 * warmIn}) 0%, rgba(185,22,42,${0.12 * warmIn}) 52%, rgba(0,0,0,0) 76%)`,
    }} />

    {/* Real stock video rising hand through matte + thermal gradient map */}
    <div style={{
      ...A, left: cx - handW / 2, top: height * (isPortrait ? 0.34 : 0.22) + handRise,
      width: handW, height: height * (isPortrait ? 0.70 : 0.84),
      filter: `url(#thermalHand) ${enterBlur > 0.3 ? `blur(${enterBlur.toFixed(1)}px)` : ''}`,
    }}>
      {subject ? (
        <img src={subject.url} style={{ width: '100%', height: '100%', objectFit: 'contain', objectPosition: '50% 100%' }} />
      ) : (
        <svg viewBox="0 0 360 520" style={{ width: '100%', height: '100%' }}>
          <defs>
            <linearGradient id="shGrad" x1="0" y1="1" x2="0" y2="0">
              <stop offset="0%" stopColor="#888888" />
              <stop offset="50%" stopColor="#e8e8e8" />
              <stop offset="100%" stopColor="#a0a0a0" />
            </linearGradient>
          </defs>
          <path d="M 145 520 L 145 360 C 110 340, 82 290, 82 250 L 110 250 L 138 295 L 95 165 L 125 155 L 165 260 L 165 100 L 198 100 L 198 255 L 245 125 L 275 138 L 222 285 L 275 215 L 298 232 L 232 365 L 225 520 Z" fill="url(#shGrad)" />
        </svg>
      )}
    </div>

    {/* Fingertip white sparks + subtle swirl trails on entrance */}
    <svg width={width} height={height} style={{ ...A, inset: 0, pointerEvents: 'none' }}>
      {time < 0.34 ? (
        <g opacity={1 - time / 0.34}>
          <path d={`M ${cx - 80 * u} ${cy + 140 * u} Q ${cx - 110 * u} ${cy - 40 * u} ${cx + 20 * u} ${cy - 180 * u}`} fill="none" stroke="#fff6eb" style={{ strokeWidth: 4 * u, opacity: 0.6 }} />
          <path d={`M ${cx + 90 * u} ${cy + 120 * u} Q ${cx + 120 * u} ${cy - 50 * u} ${cx - 10 * u} ${cy - 170 * u}`} fill="none" stroke="#fff6eb" style={{ strokeWidth: 3 * u, opacity: 0.45 }} />
        </g>
      ) : null}
      {time >= 0.38 ? sparks.map((s, idx) => {
        const sy = cy + s.y * u - ((time - 0.38) * 24 * u) + Math.sin(time * 5 + s.ph) * 8 * u;
        const sx = cx + s.x * u + Math.cos(time * 3 + s.ph) * 6 * u;
        const op = 0.55 + 0.45 * Math.sin(time * 9 + s.ph * 2);
        return (
          <ellipse key={idx} cx={sx} cy={sy} rx={3.2 * u} ry={8 * u}
            transform={`rotate(${-18 + idx * 14} ${sx} ${sy})`}
            fill="#fff9f0" style={{ opacity: op * (1 - warmEndP * 0.5) }} />
        );
      }) : null}
    </svg>

    {/* Split left/right text straddling the rising hand dead-center */}
    <div style={{
      ...A,
      left: isPortrait ? width * 0.06 : width * 0.06,
      top: isPortrait ? height * 0.22 : cy,
      width: isPortrait ? width * 0.42 : width * 0.32,
      transform: 'translateY(-50%)',
      display: 'flex', justifyContent: isPortrait ? 'flex-start' : 'flex-end',
    }}>
      {renderWords(C.leftWords, C.whiteText, true, splitSize, false)}
    </div>
    <div style={{
      ...A,
      right: isPortrait ? width * 0.06 : width * 0.06,
      top: isPortrait ? height * 0.22 : cy,
      width: isPortrait ? width * 0.42 : width * 0.32,
      transform: 'translateY(-50%)',
      display: 'flex', justifyContent: 'flex-start',
    }}>
      {renderWords(C.rightWords, C.whiteText, true, splitSize, true)}
    </div>
  </div>
);
}
