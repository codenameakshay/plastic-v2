// size: 1920x1080 or 1080x1920
// Shape cuts: hard stop to near-black, thin lit curved horizon callback, final phrase
// gliding up from the bottom arc into place, leading words popping in on the beat,
// and the trailing period dot detaching and becoming the accent dot of the wordmark.
// Works for any brand name length (3 to 16+ chars), any accent hex, and 16:9 or 9:16.
// Edit CONFIG only.

import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, frame, fps, width, height }) {
const CONFIG = {
  shape: 'circle', // 'circle' | 'triangle' | 'line'
  bg: '#0B0C0E',
  horizonCore: '#9AB5C8',
  horizonHalo: '#4C6273',
  textColor: '#ECEAE2',
  accent: '#2F6BFF', // brand accent for the dot on the wordmark (default Plastic blue, vivid on dark)
  fontFamily: '"EB Garamond", serif',
  // Assembled sentence: leadWords pop in sequentially before tailPhrase (which glides up from the arc)
  leadWords: ['Direct', 'the', 'whole', 'film'],
  tailPhrase: 'in words', // trailing dot '.' is rendered separately so it can detach and travel!
  // Timings in seconds from start of this scene (default total 8.12 s = 203 frames at 25 fps):
  glideDuration: 0.24, // f0..f6: tailPhrase uncurls and glides into horizontal sentence slot
  leadTimes: [0.44, 0.84, 1.24, 1.64], // beat pops every 0.40 s (f11, f21, f31, f41)
  dotDetachAt: 3.36, // f84: sentence words fade while period dot lifts off
  wordmarkAt: 3.64, // f91 (21.32 s in full film): dot lands on wordmark and turns CONFIG.accent
  subtitleAt: 3.76, // f94: subtitle fades softly below wordmark
  wordmark: 'Solstice', // any length (3..16+ chars); dot lands on first 'i'/'j', else as trailing period
  dotLetterIndex: -1, // -1 = auto-detect first 'i' or 'j' (case-sensitive lowercase); else explicit index
  subtitle: 'Edit by chat',
  grain: 0.18,
  duration: 8.12,
};

const C = CONFIG;
const A = { position: 'absolute' };
const isPortrait = height > width;
const unit = Math.min(width, height);
const sceneFps = fps || 25;
const fIdx = typeof frame === 'number' ? frame : Math.round(time * sceneFps);
const dur = Math.max(1, C.duration);
const uAll = Math.max(0, Math.min(1, time / dur));

const hexToRgb = (hex) => {
  const h = String(hex || '#2F6BFF').replace('#', '');
  const f = h.length === 3 ? h.split('').map((c) => c + c).join('') : h.slice(0, 6);
  const n = parseInt(f, 16) || 0;
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
};
const mixColor = (hexA, hexB, tVal) => {
  const [r1, g1, b1] = hexToRgb(hexA);
  const [r2, g2, b2] = hexToRgb(hexB);
  const w = Math.max(0, Math.min(1, tVal));
  return `rgb(${Math.round(r1 + (r2 - r1) * w)}, ${Math.round(g1 + (g2 - g1) * w)}, ${Math.round(b1 + (b2 - b1) * w)})`;
};

// Responsive typography sizing (matches reference ~8.2% H sentence, ~20.5% H wordmark, auto-shrinking for long copy)
const fullSentenceText = [...C.leadWords, `${C.tailPhrase}.`].join(' ');
const sentCharBudget = isPortrait ? 18 : 31;
const sentBase = unit * (isPortrait ? 0.074 : 0.082);
const sentFit = fullSentenceText.length > sentCharBudget ? Math.max(0.58, sentCharBudget / fullSentenceText.length) : 1;
const sentSafeMax = fullSentenceText.length > 0 ? (width * 0.86) / (fullSentenceText.length * 0.48) : sentBase;
const sentenceFontSize = Math.round(Math.min(sentBase * sentFit, sentSafeMax) * 10) / 10;

const estCharW = (ch) => {
  if ('ijlI.,!| '.includes(ch)) return 0.29;
  if ('mwMW'.includes(ch)) return 0.78;
  if ('frt'.includes(ch)) return 0.36;
  return 0.50;
};
const wmWidths = C.wordmark.split('').map(estCharW);
const wmEmTotal = Math.max(1, wmWidths.reduce((s, v) => s + v, 0));

const wmLen = Math.max(1, (C.wordmark || '').length);
const wmMaxChars = isPortrait ? 6.2 : 8.6;
const wmBase = unit * (isPortrait ? 0.205 : 0.205);
const wmRawFs = wmBase * (wmLen > wmMaxChars ? Math.max(0.42, wmMaxChars / wmLen) : 1);
const wordmarkFontSize = Math.round(Math.min(wmRawFs, (width * 0.86) / wmEmTotal) * 10) / 10;
const subFontSize = Math.round(unit * (isPortrait ? 0.050 : 0.048) * 10) / 10;

// Detect which character gets the traveling dot (first lowercase 'i' or 'j', else trailing dot)
const autoIdx = C.wordmark.search(/[ij]/);
const dotIdx = C.dotLetterIndex >= 0 && C.dotLetterIndex < C.wordmark.length ? C.dotLetterIndex : autoIdx;
const hasStemDot = dotIdx >= 0;
const dotChar = hasStemDot ? C.wordmark[dotIdx] : '';
const dotlessChar = dotChar === 'i' ? '\u0131' : dotChar === 'j' ? '\u0237' : dotChar;
const wmBefore = hasStemDot ? C.wordmark.slice(0, dotIdx) : C.wordmark;
const wmAfter = hasStemDot ? C.wordmark.slice(dotIdx + 1) : '';

// Approximate horizontal offsets for the smooth period-to-wordmark travel animation
const sentCenterY = height * (isPortrait ? 0.45 : 0.485);
const wmCenterY = height * (isPortrait ? 0.44 : 0.455);

// Estimate start/end coordinates of the period dot in screen pixels for the smooth flight
const estSentWidth = fullSentenceText.length * sentenceFontSize * 0.47;
const startDotX = width * 0.5 + estSentWidth * 0.5 - sentenceFontSize * 0.12;
const startDotY = sentCenterY + sentenceFontSize * 0.25;

// Estimate end coordinates of the dot on the wordmark (when landing, the exact inline dot snaps pixel-locked)
const wmTotalW = wmEmTotal * wordmarkFontSize;
const beforeW = (hasStemDot ? wmWidths.slice(0, dotIdx) : wmWidths).reduce((s, v) => s + v, 0) * wordmarkFontSize;
const targetW = hasStemDot ? wmWidths[dotIdx] * wordmarkFontSize * 0.52 : wordmarkFontSize * 0.14;
const endDotX = width * 0.5 - wmTotalW * 0.5 + beforeW + targetW;
const endDotY = hasStemDot
  ? wmCenterY - wordmarkFontSize * (dotChar === 'j' ? 0.24 : 0.24)
  : wmCenterY + wordmarkFontSize * 0.24;

// Gentle breathing horizon rise across the outro
const horizonLift = Math.sin(uAll * Math.PI) * unit * 0.014;
const horizonBright = 0.88 + 0.12 * Math.sin(uAll * Math.PI * 1.2);
const grainX = ((fIdx * 31) % 21) - 10;
const grainY = ((fIdx * 47) % 21) - 10;

// Horizon geometry (callback to opening-rim.tsx — broader, softer misty silver-blue atmospheric arc)
const hTopY = height * (isPortrait ? 0.82 : 0.805) - horizonLift;
const hEdgeY = height * (isPortrait ? 0.905 : 0.915) - horizonLift * 0.6;
const hCurveD = `M ${(-width * 0.08).toFixed(1)} ${hEdgeY.toFixed(1)} Q ${(width * 0.5).toFixed(1)} ${(hTopY - (hEdgeY - hTopY) * 0.90).toFixed(1)} ${(width * 1.08).toFixed(1)} ${hEdgeY.toFixed(1)}`;
const hFillD = `${hCurveD} L ${(width * 1.08).toFixed(1)} ${(height + 40).toFixed(1)} L ${(-width * 0.08).toFixed(1)} ${(height + 40).toFixed(1)} Z`;

// Render moving tail phrase (glides from bottom arc position into its final right-side slot)
const renderGlideTail = (t) => {
  const gu = Math.max(0, Math.min(1, t / Math.max(0.04, C.glideDuration)));
  const ge = 1 - Math.pow(1 - gu, 3.2);
  const startYOff = height * (isPortrait ? 0.26 : 0.30);
  const startXOff = -estSentWidth * 0.28;
  const dy = startYOff * (1 - ge);
  const dx = startXOff * (1 - ge);
  const sc = 1 + 0.14 * (1 - ge);
  return (
    <div style={{
      ...A,
      left: 0,
      right: 0,
      top: sentCenterY - sentenceFontSize * 0.68,
      display: 'flex',
      justifyContent: 'center',
      alignItems: 'baseline',
      fontFamily: C.fontFamily,
      fontSize: sentenceFontSize,
      fontWeight: 500,
      letterSpacing: '-0.008em',
      color: C.textColor,
      whiteSpace: 'nowrap',
      paddingLeft: width * 0.06,
      paddingRight: width * 0.06,
    }}>
      <span style={{ opacity: 0 }}>
        {C.leadWords.join(' ')}{' '}
      </span>
      <span style={{
        display: 'inline-block',
        transform: `translate(${dx.toFixed(2)}px, ${dy.toFixed(2)}px) scale(${sc.toFixed(4)})`,
        transformOrigin: 'center center',
        textShadow: '0 2px 16px rgba(0,0,0,0.65)',
      }}>
        {C.tailPhrase}.
      </span>
    </div>
  );
};

// Render flying period dot during dotDetachAt -> wordmarkAt
const renderFlyingDot = (t) => {
  const du = Math.max(0, Math.min(1, (t - C.dotDetachAt) / Math.max(0.08, C.wordmarkAt - C.dotDetachAt)));
  const de = 1 - Math.pow(1 - du, 3.0);
  const arcLift = Math.sin(du * Math.PI) * unit * 0.085;
  const x = startDotX + (endDotX - startDotX) * de;
  const y = startDotY + (endDotY - startDotY) * de - arcLift;
  const startDia = Math.max(6, sentenceFontSize * 0.125);
  const endDia = Math.max(11, wordmarkFontSize * 0.124);
  const dia = startDia + (endDia - startDia) * de;
  const col = mixColor(C.textColor, C.accent, Math.max(0, (du - 0.35) / 0.65));
  return (
    <div style={{
      ...A,
      left: x - dia * 0.5,
      top: y - dia * 0.5,
      width: dia,
      height: dia,
      borderRadius: '50%',
      background: `radial-gradient(circle at 38% 35%, color-mix(in srgb, ${col} 76%, #FFFFFF), ${col} 68%)`,
      boxShadow: `0 0 ${(dia * 1.6).toFixed(1)}px color-mix(in srgb, ${C.accent} 78%, transparent)`,
    }} />
  );
};

// Phase flags
const isGliding = time < C.glideDuration;
const isSentenceVisible = time < C.dotDetachAt + 0.16;
const sentenceFade = time < C.dotDetachAt
  ? 1
  : Math.max(0, 1 - (time - C.dotDetachAt) / 0.14);
const isDotFlying = time >= C.dotDetachAt && time < C.wordmarkAt;
const isWordmarkVisible = time >= C.wordmarkAt;
const wmRevealU = Math.max(0, Math.min(1, (time - C.wordmarkAt) / 0.28));
const wmEase = 1 - Math.pow(1 - wmRevealU, 2.6);
const dotColorU = Math.max(0, Math.min(1, (time - C.wordmarkAt) / 0.38));
const landedDotColor = mixColor(C.textColor, C.accent, 0.35 + 0.65 * dotColorU);
const subAlpha = Math.max(0, Math.min(1, (time - C.subtitleAt) / 0.32));
const landedDotDia = Math.max(11, wordmarkFontSize * 0.124);
const landedDotFill = `radial-gradient(circle at 38% 35%, color-mix(in srgb, ${landedDotColor} 76%, #FFFFFF), ${landedDotColor} 68%)`;
const landedDotGlow = `0 0 ${(landedDotDia * 1.35).toFixed(1)}px color-mix(in srgb, ${C.accent} 72%, transparent), 0 0 ${(landedDotDia * 0.55).toFixed(1)}px color-mix(in srgb, ${C.accent} 85%, #FFFFFF)`;

return (
  <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: C.bg }}>
    {/* Soft ambient top-to-bottom dark atmosphere with misty silver-blue rise above horizon */}
    <div style={{
      ...A,
      inset: 0,
      background: `radial-gradient(ellipse 92% 58% at 50% 88%, color-mix(in srgb, ${C.horizonCore} 30%, ${C.bg}) 0%, color-mix(in srgb, ${C.horizonHalo} 16%, ${C.bg}) 38%, ${C.bg} 74%)`,
    }} />

    {/* Thin lit horizon callback along bottom edge */}
    <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0 }}>
      <defs>
        <linearGradient id="horStroke" x1="0%" y1="0%" x2="100%" y2="0%">
          <stop offset="0%" stopColor={C.horizonHalo} stopOpacity={0.28 * horizonBright} />
          <stop offset="22%" stopColor={C.horizonCore} stopOpacity={0.78 * horizonBright} />
          <stop offset="50%" stopColor="#BFD5E4" stopOpacity={0.98 * horizonBright} />
          <stop offset="78%" stopColor={C.horizonCore} stopOpacity={0.78 * horizonBright} />
          <stop offset="100%" stopColor={C.horizonHalo} stopOpacity={0.28 * horizonBright} />
        </linearGradient>
        <filter id="horWideBlur" filterUnits="userSpaceOnUse" x={-240} y={0} width={width + 480} height={height + 240}>
          <feGaussianBlur stdDeviation={Math.max(18, unit * 0.048)} />
        </filter>
        <filter id="horTightBlur" filterUnits="userSpaceOnUse" x={-240} y={0} width={width + 480} height={height + 240}>
          <feGaussianBlur stdDeviation={Math.max(8, unit * 0.018)} />
        </filter>
      </defs>

      {C.shape === 'circle' ? (
        <g>
          {/* Wide soft atmospheric glow above the curved limb */}
          <path d={hCurveD} fill="none" stroke="url(#horStroke)" style={{ strokeWidth: unit * 0.19, opacity: 0.48 }} filter="url(#horWideBlur)" />
          {/* Crisp luminous horizon band */}
          <path d={hCurveD} fill="none" stroke="url(#horStroke)" style={{ strokeWidth: unit * 0.058, opacity: 0.90 }} filter="url(#horTightBlur)" />
          {/* Dark planet body below the lit curve */}
          <path d={hFillD} fill="#080A0C" style={{ opacity: 0.90 }} />
          {/* Delicate inner rim highlight sitting right on the curve edge */}
          <path d={hCurveD} fill="none" stroke="url(#horStroke)" style={{ strokeWidth: Math.max(7, unit * 0.020), opacity: 0.85 }} filter="url(#horTightBlur)" />
        </g>
      ) : null}

      {C.shape === 'triangle' ? (
        <g>
          <polyline
            points={`${(-width * 0.05).toFixed(1)},${(hEdgeY + unit * 0.02).toFixed(1)} ${(width * 0.5).toFixed(1)},${(hTopY - unit * 0.02).toFixed(1)} ${(width * 1.05).toFixed(1)},${(hEdgeY + unit * 0.02).toFixed(1)}`}
            fill="none"
            stroke="url(#horStroke)"
            style={{ strokeWidth: unit * 0.055, opacity: 0.45 }}
            filter="url(#horWideBlur)"
          />
          <polyline
            points={`${(-width * 0.05).toFixed(1)},${(hEdgeY + unit * 0.02).toFixed(1)} ${(width * 0.5).toFixed(1)},${(hTopY - unit * 0.02).toFixed(1)} ${(width * 1.05).toFixed(1)},${(hEdgeY + unit * 0.02).toFixed(1)}`}
            fill="none"
            stroke="url(#horStroke)"
            style={{ strokeWidth: unit * 0.014, opacity: 0.92 }}
            filter="url(#horTightBlur)"
          />
          <polygon
            points={`${(-width * 0.05).toFixed(1)},${(hEdgeY + unit * 0.028).toFixed(1)} ${(width * 0.5).toFixed(1)},${(hTopY - unit * 0.012).toFixed(1)} ${(width * 1.05).toFixed(1)},${(hEdgeY + unit * 0.028).toFixed(1)} ${(width * 1.05).toFixed(1)},${(height + 40).toFixed(1)} ${(-width * 0.05).toFixed(1)},${(height + 40).toFixed(1)}`}
            fill="#080A0C"
          />
        </g>
      ) : null}

      {C.shape === 'line' ? (
        <g>
          <line x1={0} y1={hTopY + unit * 0.02} x2={width} y2={hTopY + unit * 0.02} stroke="url(#horStroke)" style={{ strokeWidth: unit * 0.055, opacity: 0.42 }} filter="url(#horWideBlur)" />
          <line x1={0} y1={hTopY + unit * 0.02} x2={width} y2={hTopY + unit * 0.02} stroke="url(#horStroke)" style={{ strokeWidth: unit * 0.012, opacity: 0.94 }} filter="url(#horTightBlur)" />
          <rect x={0} y={hTopY + unit * 0.026} width={width} height={height} fill="#080A0C" />
        </g>
      ) : null}
    </svg>

    {/* Subtle animated 35mm film grain */}
    {C.grain > 0 ? (
      <div style={{
        ...A,
        inset: -24,
        opacity: C.grain,
        mixBlendMode: 'overlay',
        pointerEvents: 'none',
        transform: `translate(${grainX}px, ${grainY}px)`,
        backgroundImage: 'radial-gradient(rgba(255,255,255,0.6) 0.85px, transparent 0.85px), radial-gradient(rgba(0,0,0,0.5) 0.85px, transparent 0.85px)',
        backgroundSize: '4.5px 4.5px',
        backgroundPosition: '0 0, 2.25px 2.25px',
      }} />
    ) : null}

    {/* Phase A: Tail phrase gliding up from bottom arc with MotionBlur */}
    {isGliding ? (
      <div style={{ ...A, inset: 0 }}>
        <MotionBlur time={time} fps={sceneFps} shutter={180} samples={12} render={renderGlideTail} />
      </div>
    ) : null}

    {/* Phase B & C: Horizontal sentence assembling word by word in fixed slots */}
    {!isGliding && isSentenceVisible ? (
      <div style={{
        ...A,
        left: width * 0.05,
        right: width * 0.05,
        top: sentCenterY - sentenceFontSize * 0.68,
        textAlign: 'center',
        fontFamily: C.fontFamily,
        fontSize: sentenceFontSize,
        fontWeight: 500,
        letterSpacing: '-0.008em',
        color: C.textColor,
        textShadow: '0 2px 16px rgba(0,0,0,0.65)',
        opacity: sentenceFade,
        lineHeight: 1.2,
      }}>
        {C.leadWords.map((word, idx) => {
          const appearAt = C.leadTimes[idx] !== undefined ? C.leadTimes[idx] : 0.44 + idx * 0.40;
          const visible = time >= appearAt;
          return (
            <span key={`w-${idx}`} style={{ opacity: visible ? 1 : 0 }}>
              {word}{' '}
            </span>
          );
        })}
        <span>{C.tailPhrase}</span>
        {/* Period hides the instant the dot detaches to fly */}
        <span style={{ opacity: time < C.dotDetachAt ? 1 : 0 }}>.</span>
      </div>
    ) : null}

    {/* Phase D: Period dot detaching and flying smoothly to the wordmark dot position */}
    {isDotFlying ? (
      <div style={{ ...A, inset: 0 }}>
        <MotionBlur time={time} fps={sceneFps} shutter={180} samples={12} render={renderFlyingDot} />
      </div>
    ) : null}

    {/* Phase E: Centered editorial wordmark with the landed accent dot + subtitle */}
    {isWordmarkVisible ? (
      <div style={{
        ...A,
        left: width * 0.06,
        right: width * 0.06,
        top: wmCenterY - wordmarkFontSize * 0.62,
        display: 'flex',
        flexDirection: 'column',
        alignItems: 'center',
      }}>
        <div style={{
          fontFamily: C.fontFamily,
          fontSize: wordmarkFontSize,
          fontWeight: 500,
          letterSpacing: '-0.02em',
          lineHeight: 1.0,
          color: C.textColor,
          textShadow: '0 4px 26px rgba(0,0,0,0.6)',
          whiteSpace: 'nowrap',
        }}>
          <span style={{ opacity: wmEase }}>{wmBefore}</span>
          {hasStemDot ? (
            <span style={{ position: 'relative', display: 'inline-block' }}>
              <span style={{ opacity: wmEase }}>{dotlessChar}</span>
              {/* Exact pixel-locked landed dot sitting right above the stem of 'i' or 'j' */}
              <span style={{
                ...A,
                left: '50%',
                top: dotChar === 'j' ? '0.24em' : '0.248em',
                width: landedDotDia,
                height: landedDotDia,
                transform: 'translate(-50%, -50%)',
                borderRadius: '50%',
                background: landedDotFill,
                boxShadow: landedDotGlow,
              }} />
            </span>
          ) : (
            <span style={{ position: 'relative', display: 'inline-block', width: landedDotDia * 1.35, height: '0.6em' }}>
              <span style={{
                ...A,
                left: '55%',
                bottom: '0.02em',
                width: landedDotDia,
                height: landedDotDia,
                transform: 'translate(-50%, 0)',
                borderRadius: '50%',
                background: landedDotFill,
                boxShadow: landedDotGlow,
              }} />
            </span>
          )}
          <span style={{ opacity: wmEase }}>{wmAfter}</span>
        </div>

        {C.subtitle ? (
          <div style={{
            marginTop: wordmarkFontSize * 0.14,
            fontFamily: C.fontFamily,
            fontSize: subFontSize,
            fontWeight: 400,
            textAlign: 'center',
            letterSpacing: '0.015em',
            color: `color-mix(in srgb, ${C.textColor} 88%, ${C.bg})`,
            opacity: subAlpha,
            transform: `translateY(${((1 - subAlpha) * 6).toFixed(2)}px)`,
            textShadow: '0 2px 12px rgba(0,0,0,0.6)',
          }}>
            {C.subtitle}
          </div>
        ) : null}
      </div>
    ) : null}
  </div>
);
}
