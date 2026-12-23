// size: 1920x1080 or 1080x1920
// Step Zoom: signature crescendo push-in where one bold monogram+wordmark lockup opens monumental (~88% frame width) and zooms exponentially across beats while swapping high-contrast flat print colorways (keeping dark grounds on fast beats for WCAG 2.3.1 safety).
// Edit CONFIG only. Works for any brand name from 3 to 14 letters (1 or 2 words) at 16:9 and 9:16.

export default function Graphic({ time, frame, width, height, fps }) {
  const CONFIG = {
    name: 'Plastic',
    subline: 'laboratories',
    colours: {
      black: '#000000',
      white: '#F5F5F5',
      accent: '#F81420',
      magenta: '#FF00B8',
      green: '#14F44E',
      yellow: '#F8E800',
      cyan: '#00E8F8',
      blue: '#1424FF',
      orange: '#FF6400',
      violet: '#8808FF',
    },
    framesPerStep: 5,
    totalSteps: 10,
    fps: 24,
    duration: 2.083333333,
  };

  const C = CONFIG;
  const rate = fps || C.fps || 24;
  const f = typeof frame === 'number' ? frame : Math.round(time * rate);
  const unit = Math.min(width, height);
  const isPortrait = height > width;
  const pal = C.colours || {};
  const BK = pal.black || '#000000';
  const ACC = pal.accent || '#F81420';
  const GRN = pal.green || '#14F44E';
  const CYN = pal.cyan || '#00E8F8';
  const YEL = pal.yellow || '#F8E800';
  const MAG = pal.magenta || '#FF00B8';

  const rawName = String(C.name || 'Plastic').trim() || 'Plastic';
  const initial1 = rawName[0].toUpperCase();
  const subText = String(C.subline != null ? C.subline : 'laboratories').toLowerCase();

  const stepF = Math.max(2, C.framesPerStep || 5);
  const totalSteps = Math.max(4, C.totalSteps || 10);
  const stepIdx = Math.min(totalSteps - 1, Math.floor(f / stepF));
  const localF = f - stepIdx * stepF;
  const punchU = Math.min(1, localF / Math.max(1, stepF - 1));

  // WCAG 2.3.1 safe colorway progression: holds accent ground for steps 0..2 (15f = 0.625s), then switches to pure dark #000000 ground for steps 3..9 with vivid neon ink swaps
  const palettes = [
    { bg: ACC, fg: BK },
    { bg: ACC, fg: BK },
    { bg: ACC, fg: BK },
    { bg: BK, fg: GRN },
    { bg: BK, fg: GRN },
    { bg: BK, fg: CYN },
    { bg: BK, fg: GRN },
    { bg: BK, fg: YEL },
    { bg: BK, fg: MAG },
    { bg: BK, fg: ACC },
  ];
  const curPal = palettes[stepIdx % palettes.length];

  // Exponential crescendo zoom from 1.00x -> 2.48x across the 10 beats, with crisp 2-frame settle per beat
  const baseScale = 1.00 * Math.pow(1.106, stepIdx);
  const settleBump = (1 - Math.pow(punchU, 0.45)) * 0.028;
  const scale = baseScale * (1 + settleBump);

  // Subtle horizontal + slight upward drift as zoom deepens so tracked subline stays cleanly legible
  const shiftX = -width * 0.011 * stepIdx;
  const shiftY = -height * 0.008 * stepIdx;

  // Optical character length weighting so step 0 opens monumental (~88% width) for 3..14 letters
  let wLen = 0;
  const lowerName = rawName.toLowerCase();
  for (let i = 0; i < lowerName.length; i++) {
    const ch = lowerName[i];
    if (ch === ' ') wLen += 0.36;
    else if ('il1!.,'.includes(ch)) wLen += 0.44;
    else if ('fjrts'.includes(ch)) wLen += 0.68;
    else if ('mw'.includes(ch)) wLen += 1.32;
    else wLen += 0.94;
  }
  wLen = Math.max(2.5, wLen);

  const safeW = width * (isPortrait ? 0.90 : 0.89);
  const badgeSz = Math.round(unit * (isPortrait ? 0.22 : 0.33));
  const gapPx = Math.round(unit * 0.032);
  const textMaxW = safeW - badgeSz - gapPx;
  const fs = Math.round(Math.max(68, Math.min(unit * (isPortrait ? 0.34 : 0.46), textMaxW / (wLen * 0.44))));
  const baseSubFs = Math.max(22, Math.round(fs * 0.165));
  const subFs = subText
    ? Math.max(14, Math.min(baseSubFs, Math.floor(textMaxW / Math.max(1, subText.length * 1.12))))
    : baseSubFs;

  // Subtle worn-print grain on alternating beats
  const usePrintGrain = stepIdx % 2 === 1;
  const grainId = `sz-grain-${stepIdx}`;
  const roughId = `sz-rough-${stepIdx}`;

  return (
    <div style={{
      position: 'relative',
      width,
      height,
      background: curPal.bg,
      overflow: 'hidden',
      display: 'flex',
      alignItems: 'center',
      justifyContent: 'center',
    }}>
      <svg width="0" height="0" style={{ position: 'absolute' }}>
        <defs>
          <filter id={roughId} x="-8%" y="-8%" width="116%" height="116%">
            <feTurbulence type="fractalNoise" baseFrequency="0.035" numOctaves="3" seed={(stepIdx * 13 + 7) % 89} result="n" />
            <feDisplacementMap in="SourceGraphic" in2="n" scale="3.8" xChannelSelector="R" yChannelSelector="G" />
          </filter>
          <filter id={grainId}>
            <feTurbulence type="fractalNoise" baseFrequency="0.72" numOctaves="2" seed={(stepIdx * 17 + 3) % 97} />
            <feColorMatrix type="saturate" values="0" />
          </filter>
        </defs>
      </svg>

      <div style={{
        transform: `translate(${shiftX.toFixed(1)}px, ${shiftY.toFixed(1)}px) scale(${scale.toFixed(4)})`,
        transformOrigin: 'center center',
        display: 'flex',
        alignItems: 'center',
        gap: gapPx,
        filter: usePrintGrain ? `url(#${roughId})` : undefined,
      }}>
        {/* Ribbon monogram, the same as in mark-parade.tsx */}
        <svg width={badgeSz} height={badgeSz} viewBox="0 0 100 100" style={{ display: 'block', flexShrink: 0 }}>
          <polygon points="8,3 92,3 92,97 50,78 8,97" fill={curPal.fg} />
          <text
            x="50"
            y="62"
            fill={curPal.bg}
            style={{
              fontFamily: 'Space Grotesk, sans-serif',
              fontSize: 62,
              fontWeight: 700,
              textAnchor: 'middle',
            }}
          >
            {initial1}
          </text>
        </svg>

        {/* Tall condensed lowercase wordmark + ultra-wide tracked subline */}
        <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'flex-start' }}>
          <div style={{
            fontFamily: 'Barlow Condensed, sans-serif',
            fontWeight: 700,
            fontSize: fs,
            color: curPal.fg,
            textTransform: 'lowercase',
            letterSpacing: '-0.012em',
            lineHeight: 0.92,
            whiteSpace: 'nowrap',
          }}>
            {rawName}
          </div>
          <div style={{
            fontFamily: 'Space Grotesk, sans-serif',
            fontWeight: 500,
            fontSize: subFs,
            color: curPal.fg,
            letterSpacing: '0.50em',
            marginTop: Math.round(fs * 0.12),
            paddingLeft: Math.round(fs * 0.03),
            whiteSpace: 'nowrap',
          }}>
            {subText}
          </div>
        </div>
      </div>

      {/* Subtle archival film grain on textured beats */}
      {usePrintGrain ? (
        <div style={{
          position: 'absolute',
          inset: 0,
          pointerEvents: 'none',
          opacity: 0.14,
          mixBlendMode: curPal.bg === BK ? 'screen' : 'overlay',
          filter: `url(#${grainId})`,
          background: '#808080',
        }} />
      ) : null}
    </div>
  );
}
