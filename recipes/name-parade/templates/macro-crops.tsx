// size: 1920x1080 or 1080x1920
// Macro Crops: extreme typographic crops (2.6x-4.8x scale) where letters of CONFIG.name become bold abstract architecture that slides with MotionBlur, splits, tears sideways with analog tape damage, prints with ragged ink/specks/misregistration, and swaps colours on the beat.
// Edit CONFIG only. Works for any brand name from 3 to 14 letters (1 or 2 words) at 16:9 and 9:16.

import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, frame, width, height, fps }) {
  const CONFIG = {
    name: 'Plastic',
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
    seed: 202,
    variant: 'crops-1', // 'crops-1' (80f, slide/split/swap/print/tape) | 'crops-2' (60f, chromatic/tape-tear/whip) | 'custom'
    fps: 24,
    duration: 3.333333333,
    cuts: null,
  };

  const C = CONFIG;
  const rate = fps || C.fps || 24;
  const f = typeof frame === 'number' ? frame : Math.round(time * rate);
  const unit = Math.min(width, height);
  const pal = C.colours || {};
  const BK = pal.black || '#000000';
  const WH = pal.white || '#F5F5F5';
  const ACC = pal.accent || '#F81420';
  const MAG = pal.magenta || '#FF00B8';
  const GRN = pal.green || '#14F44E';
  const YEL = pal.yellow || '#F8E800';
  const CYN = pal.cyan || '#00E8F8';
  const BLU = pal.blue || '#1424FF';
  const ORG = pal.orange || '#FF6400';
  const VIO = pal.violet || '#8808FF';

  const rawName = String(C.name || 'Plastic').trim() || 'Plastic';
  const cleanUpper = rawName.toUpperCase();
  const repeated = (cleanUpper + cleanUpper + cleanUpper);
  const sliceAt = (startIdx, count, lower) => {
    const s = repeated.slice(startIdx % cleanUpper.length, (startIdx % cleanUpper.length) + count);
    return lower ? s.toLowerCase() : s;
  };

  const hash = (n) => {
    let x = (Math.imul(n ^ (C.seed * 2654435761), 0x45d9f3b) >>> 0);
    x = Math.imul(x ^ (x >>> 16), 0x45d9f3b) >>> 0;
    return ((x ^ (x >>> 16)) >>> 0) / 4294967296;
  };

  // Safe schedule: holds chromatic grounds across 2+ cuts or uses dark ground #000000 on 3f-4f cuts (zero >3 Hz red/white flashes)
  const buildCuts = () => {
    if (Array.isArray(C.cuts) && C.cuts.length > 0) return C.cuts;
    if (C.variant === 'crops-2') {
      // 60 frames (2.500 s @ 24fps): 14 high-impact chromatic RGB split, tape-tear bands, & whip crops
      return [
        { frames: 4, mode: 'rgb-split', text: sliceAt(0, 4, false), font: 'Archivo Black', bg: BK, fg: WH, shift: 18, dir: 1, treatment: 'tape' },
        { frames: 4, mode: 'rgb-split', text: sliceAt(2, 4, false), font: 'Anton', bg: BK, fg: YEL, shift: 20, dir: -1, treatment: 'none' },
        { frames: 4, mode: 'scan-slice', text: sliceAt(1, 5, true), font: 'Inter Tight', bg: BK, fg: CYN, shift: 42, dir: 1, treatment: 'tape' },
        { frames: 4, mode: 'concentric', text: sliceAt(0, 3, false), font: 'Montserrat', bg: BK, fg: MAG, acc: CYN, dir: 1, treatment: 'print' },
        { frames: 5, mode: 'whip-slide', text: sliceAt(3, 4, false), font: 'Syne', bg: BLU, fg: YEL, dir: 1, treatment: 'print' },
        { frames: 5, mode: 'outline-giant', text: sliceAt(1, 4, false), font: 'Montserrat', bg: BLU, fg: WH, acc: WH, dir: -1, treatment: 'tape' },
        { frames: 4, mode: 'rgb-split', text: sliceAt(0, 3, false), font: 'Orbitron', bg: BK, fg: MAG, shift: 18, dir: 1, treatment: 'none' },
        { frames: 4, mode: 'scan-slice', text: sliceAt(2, 4, false), font: 'Black Ops One', bg: BK, fg: ACC, shift: 48, dir: -1, treatment: 'tape' },
        { frames: 4, mode: 'monogram-giant', text: cleanUpper[0], font: 'Alfa Slab One', bg: BK, fg: ORG, acc: ACC, dir: 1, treatment: 'print' },
        { frames: 4, mode: 'rgb-split', text: sliceAt(1, 4, true), font: 'Fraunces', bg: BK, fg: MAG, shift: 22, dir: 1, treatment: 'none' },
        { frames: 5, mode: 'split-band', text: sliceAt(0, 5, false), font: 'Archivo Black', bg: VIO, fg: GRN, acc: BK, dir: -1, treatment: 'print' },
        { frames: 5, mode: 'outline-giant', text: sliceAt(2, 4, false), font: 'Anton', bg: VIO, fg: GRN, acc: CYN, dir: 1, treatment: 'none' },
        { frames: 4, mode: 'scan-slice', text: sliceAt(3, 4, false), font: 'Rammetto One', bg: BK, fg: CYN, shift: 52, dir: 1, treatment: 'tape' },
        { frames: 4, mode: 'rgb-split', text: cleanUpper, font: 'Archivo Black', bg: BK, fg: WH, shift: 24, dir: -1, treatment: 'print' },
      ];
    }
    // 'crops-1': 80 frames (3.333 s @ 24fps): 14 bold architectural macro crops (5f-6f each)
    return [
      { frames: 6, mode: 'venetian-crop', text: sliceAt(1, 4, true), font: 'Archivo Black', bg: CYN, fg: ACC, dir: 1, treatment: 'print' },
      { frames: 6, mode: 'outline-giant', text: sliceAt(2, 4, false), font: 'Barlow Condensed', bg: GRN, fg: BK, acc: BK, dir: -1, treatment: 'none' },
      { frames: 5, mode: 'whip-slide', text: sliceAt(0, 2, false), font: 'Pacifico', bg: BK, fg: GRN, dir: 1, treatment: 'none' },
      { frames: 6, mode: 'whip-slide', text: sliceAt(2, 3, true), font: 'Inter Tight', bg: WH, fg: BK, dir: -1, treatment: 'print' },
      { frames: 6, mode: 'whip-slide', text: sliceAt(1, 4, false), font: 'Alfa Slab One', bg: BK, fg: WH, dir: 1, treatment: 'tape' },
      { frames: 6, mode: 'whip-slide', text: sliceAt(0, 4, false), font: 'Montserrat', bg: WH, fg: ACC, dir: -1, treatment: 'none' },
      { frames: 6, mode: 'whip-slide', text: sliceAt(0, 4, false), font: 'Montserrat', bg: ACC, fg: WH, dir: 1, treatment: 'print' },
      { frames: 6, mode: 'split-band', text: sliceAt(2, 4, false), font: 'Syne', bg: BK, fg: MAG, acc: BK, dir: -1, treatment: 'print' },
      { frames: 6, mode: 'monogram-giant', text: sliceAt(1, 3, false), font: 'Bungee', bg: YEL, fg: BLU, acc: YEL, dir: 1, treatment: 'none' },
      { frames: 5, mode: 'whip-slide', text: sliceAt(2, 4, false), font: 'Rubik', bg: BK, fg: CYN, dir: -1, treatment: 'tape' },
      { frames: 6, mode: 'concentric', text: sliceAt(0, 2, false), font: 'Archivo Black', bg: CYN, fg: ACC, acc: BLU, dir: 1, treatment: 'none' },
      { frames: 5, mode: 'stencil-rough', text: sliceAt(0, 2, false), font: 'Black Ops One', bg: VIO, fg: GRN, dir: 1, treatment: 'print' },
      { frames: 6, mode: 'whip-slide', text: sliceAt(1, 4, true), font: 'Barlow Condensed', bg: ORG, fg: BK, dir: -1, treatment: 'print' },
      { frames: 5, mode: 'monogram-giant', text: cleanUpper[0], font: 'Playfair Display', bg: BK, fg: YEL, acc: YEL, dir: 1, treatment: 'tape' },
    ];
  };

  const cuts = buildCuts();
  let acc = 0;
  let active = cuts[cuts.length - 1];
  let cutStartTime = 0;
  let cutDur = active.frames / rate;
  let cutIndex = 0;
  let localFrame = 0;
  for (let i = 0; i < cuts.length; i++) {
    const c = cuts[i];
    if (f >= acc && f < acc + c.frames) {
      active = c;
      cutStartTime = acc / rate;
      cutDur = c.frames / rate;
      cutIndex = i;
      localFrame = f - acc;
      break;
    }
    acc += c.frames;
  }

  const bg = active.bg || BK;
  const fg = active.fg || WH;
  const accCol = active.acc || ACC;
  const treatment = active.treatment || (active.rough ? 'print' : 'none');
  const roughId = `crop-rough-${cutIndex}`;
  const grainId = `crop-grain-${cutIndex}`;
  const isFastMove = (active.mode === 'whip-slide' || active.mode === 'split-band' || active.mode === 'scan-slice') && treatment !== 'tape';
  const dir = active.dir || 1;

  // Deterministic specks for worn-print treatment
  const printSpecks = treatment === 'print'
    ? Array.from({ length: 110 }, (_, k) => {
        const s = cutIndex * 313 + k * 29 + 11;
        const cx = hash(s) * width;
        const cy = hash(s + 1) * height;
        const rx = 1.5 + hash(s + 2) * 5.2;
        const ry = 1.0 + hash(s + 3) * 3.0;
        const rot = Math.round(hash(s + 4) * 180);
        const isDropout = hash(s + 5) > 0.42;
        return { cx, cy, rx, ry, rot, fill: isDropout ? bg : fg, op: 0.45 + hash(s + 6) * 0.48 };
      })
    : [];

  // Deterministic tape tear bands
  const tapeBands = treatment === 'tape'
    ? [
        { top: 0, bot: 24, shift: (hash(cutIndex * 41 + 1) - 0.5) * 36 },
        { top: 24, bot: 32, shift: (hash(cutIndex * 41 + 2) > 0.5 ? 1 : -1) * (65 + hash(cutIndex * 41 + 3) * 95) },
        { top: 32, bot: 53, shift: (hash(cutIndex * 41 + 4) - 0.5) * 28 },
        { top: 53, bot: 61, shift: (hash(cutIndex * 41 + 5) > 0.5 ? -1 : 1) * (80 + hash(cutIndex * 41 + 6) * 110) },
        { top: 61, bot: 76, shift: (hash(cutIndex * 41 + 7) - 0.5) * 32 },
        { top: 76, bot: 83, shift: (hash(cutIndex * 41 + 8) > 0.5 ? 1 : -1) * (55 + hash(cutIndex * 41 + 9) * 85) },
        { top: 83, bot: 100, shift: (hash(cutIndex * 41 + 10) - 0.5) * 24 },
      ]
    : [];

  // Core visual renderer at exact shutter sample time `t`
  const renderCoreAt = (t, colorOverride) => {
    const localT = Math.max(0, Math.min(cutDur, t - cutStartTime));
    const u = Math.max(0, Math.min(1, localT / Math.max(0.04, cutDur)));
    const easeOut = 1 - Math.pow(1 - u, 3);
    const giantFs = Math.round(unit * 0.98);
    const fontCss = `"${active.font || 'Archivo Black'}", sans-serif`;
    const ink = colorOverride || fg;

    if (active.mode === 'whip-slide') {
      const slidePx = dir * width * (0.14 - 0.26 * easeOut);
      const scale = 1.08 - 0.04 * easeOut;
      return (
        <div style={{
          position: 'absolute',
          inset: 0,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          transform: `translateX(${slidePx.toFixed(1)}px) scale(${scale.toFixed(4)})`,
        }}>
          <div style={{
            fontFamily: fontCss,
            fontWeight: 900,
            fontStyle: active.font === 'Barlow Condensed' ? 'italic' : 'normal',
            fontSize: giantFs,
            color: ink,
            letterSpacing: '-0.045em',
            lineHeight: 0.82,
            whiteSpace: 'nowrap',
          }}>
            {active.text}
          </div>
        </div>
      );
    }

    if (active.mode === 'venetian-crop') {
      const slidePx = dir * width * (0.06 - 0.14 * easeOut);
      const stripe = Math.round(unit * 0.022);
      return (
        <div style={{
          position: 'absolute',
          inset: 0,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          transform: `translateX(${slidePx.toFixed(1)}px)`,
        }}>
          <div style={{ position: 'relative' }}>
            <div style={{
              fontFamily: fontCss,
              fontWeight: 900,
              fontSize: Math.round(unit * 0.92),
              color: ink,
              letterSpacing: '-0.04em',
              lineHeight: 0.85,
              whiteSpace: 'nowrap',
            }}>
              {active.text}
            </div>
            {!colorOverride ? (
              <div style={{
                position: 'absolute',
                left: 0,
                right: 0,
                top: 0,
                height: '44%',
                backgroundImage: `repeating-linear-gradient(180deg, transparent 0px, transparent ${stripe}px, ${bg} ${stripe}px, ${bg} ${stripe * 1.7}px)`,
              }} />
            ) : null}
          </div>
        </div>
      );
    }

    if (active.mode === 'outline-giant') {
      const drift = dir * width * (0.05 - 0.12 * easeOut);
      const sw = Math.max(8, Math.round(unit * 0.013));
      return (
        <div style={{
          position: 'absolute',
          inset: 0,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          transform: `translateX(${drift.toFixed(1)}px)`,
        }}>
          <div style={{
            fontFamily: fontCss,
            fontWeight: 900,
            fontSize: Math.round(unit * 0.96),
            color: 'transparent',
            WebkitTextStroke: `${sw}px ${ink}`,
            letterSpacing: '-0.02em',
            lineHeight: 0.85,
            whiteSpace: 'nowrap',
          }}>
            {active.text}
          </div>
        </div>
      );
    }

    if (active.mode === 'split-band') {
      const slideTop = dir * width * (0.14 - 0.28 * easeOut);
      const bandH = Math.round(height * 0.56);
      return (
        <div style={{ position: 'absolute', inset: 0, display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
          <div style={{
            width: '100%',
            height: bandH,
            background: colorOverride ? 'transparent' : fg,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            overflow: 'hidden',
          }}>
            <div style={{
              fontFamily: fontCss,
              fontWeight: 900,
              fontStyle: 'italic',
              fontSize: Math.round(unit * 0.44),
              color: colorOverride || accCol,
              letterSpacing: '-0.02em',
              whiteSpace: 'nowrap',
              transform: `translateX(${slideTop.toFixed(1)}px)`,
            }}>
              {active.text}
            </div>
          </div>
        </div>
      );
    }

    if (active.mode === 'concentric') {
      const zoom = 1.0 + 0.14 * easeOut;
      const rings = [0, 1, 2, 3, 4];
      return (
        <div style={{
          position: 'absolute',
          inset: 0,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          transform: `scale(${zoom.toFixed(4)})`,
        }}>
          {rings.map((r) => (
            <div key={r} style={{
              position: 'absolute',
              fontFamily: fontCss,
              fontWeight: 900,
              fontSize: Math.round(unit * (1.02 - r * 0.11)),
              color: 'transparent',
              WebkitTextStroke: `${Math.round(unit * 0.024)}px ${colorOverride || (r % 2 === 0 ? fg : accCol)}`,
              letterSpacing: '-0.03em',
              whiteSpace: 'nowrap',
            }}>
              {active.text}
            </div>
          ))}
        </div>
      );
    }

    if (active.mode === 'stencil-rough') {
      const scale = 1.15 + 0.08 * easeOut;
      return (
        <div style={{
          position: 'absolute',
          inset: 0,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          transform: `scale(${scale.toFixed(4)}) translateY(${Math.round(height * 0.08)}px)`,
        }}>
          <div style={{
            fontFamily: 'Black Ops One, sans-serif',
            fontSize: Math.round(unit * 0.90),
            color: ink,
            lineHeight: 0.8,
            whiteSpace: 'nowrap',
          }}>
            {active.text}
          </div>
        </div>
      );
    }

    if (active.mode === 'monogram-giant') {
      const zoom = 1.0 + 0.12 * easeOut;
      return (
        <div style={{
          position: 'absolute',
          inset: 0,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          transform: `scale(${zoom.toFixed(4)})`,
        }}>
          <div style={{
            fontFamily: fontCss,
            fontWeight: 900,
            fontSize: Math.round(unit * 1.18),
            color: ink,
            lineHeight: 0.78,
            letterSpacing: '-0.05em',
            whiteSpace: 'nowrap',
          }}>
            {active.text}
          </div>
        </div>
      );
    }

    if (active.mode === 'rgb-split') {
      const shift = Math.round((active.shift || 18) * (1.2 - 0.45 * easeOut));
      const slide = dir * width * (0.04 - 0.09 * easeOut);
      const fs = Math.round(unit * 0.86);
      const shared = {
        position: 'absolute',
        fontFamily: fontCss,
        fontWeight: 900,
        fontSize: fs,
        letterSpacing: '-0.03em',
        lineHeight: 0.85,
        whiteSpace: 'nowrap',
      };
      return (
        <div style={{
          position: 'absolute',
          inset: 0,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          transform: `translateX(${slide.toFixed(1)}px)`,
        }}>
          <div style={{ ...shared, color: CYN, transform: `translateX(${-shift}px)`, mixBlendMode: 'screen' }}>
            {active.text}
          </div>
          <div style={{ ...shared, color: ACC, transform: `translateX(${shift}px)`, mixBlendMode: 'screen' }}>
            {active.text}
          </div>
          <div style={{ ...shared, color: ink }}>
            {active.text}
          </div>
        </div>
      );
    }

    // 'scan-slice': horizontal glitch bands offsetting the giant word left/right with color split
    const slices = [0, 1, 2, 3, 4, 5, 6];
    const bandPct = 100 / slices.length;
    const baseShift = active.shift || 42;
    return (
      <div style={{ position: 'absolute', inset: 0 }}>
        {slices.map((s) => {
          const offset = ((s % 2 === 0 ? 1 : -1) * baseShift * (1.35 - 0.6 * easeOut) * dir) + (s - 3) * 18 * dir;
          return (
            <div key={s} style={{
              position: 'absolute',
              inset: 0,
              clipPath: `inset(${(s * bandPct).toFixed(2)}% 0 ${(100 - (s + 1) * bandPct).toFixed(2)}% 0)`,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              transform: `translateX(${offset.toFixed(1)}px)`,
            }}>
              <div style={{
                fontFamily: fontCss,
                fontWeight: 900,
                fontSize: Math.round(unit * 0.90),
                color: colorOverride || (s % 3 === 0 ? ACC : fg),
                letterSpacing: '-0.04em',
                lineHeight: 0.85,
                whiteSpace: 'nowrap',
              }}>
                {active.text}
              </div>
            </div>
          );
        })}
      </div>
    );
  };

  // Wrap core render with worn-print or tape-tear treatment
  const renderAt = (t) => {
    if (treatment === 'print') {
      const misX = (hash(cutIndex * 23 + 1) > 0.5 ? 1 : -1) * Math.round(unit * 0.0085);
      const misY = (hash(cutIndex * 23 + 2) > 0.5 ? 1 : -1) * Math.round(unit * 0.0045);
      const misColor = bg === CYN ? ACC : (fg === ACC ? CYN : ACC);
      return (
        <div style={{ position: 'absolute', inset: 0, filter: `url(#${roughId})` }}>
          {/* Slight offset print plate misregistration ghost */}
          <div style={{
            position: 'absolute',
            inset: 0,
            transform: `translate(${misX}px, ${misY}px)`,
            opacity: 0.44,
          }}>
            {renderCoreAt(t, misColor)}
          </div>
          {renderCoreAt(t, null)}
        </div>
      );
    }

    if (treatment === 'tape') {
      const splitPx = Math.round(unit * 0.015);
      const jitterSign = (localFrame % 2 === 0 ? 1 : -1);
      return (
        <div style={{ position: 'absolute', inset: 0 }}>
          {tapeBands.map((b, bi) => {
            const bandShift = b.shift + jitterSign * (bi % 2 === 1 ? 14 : -5);
            const clip = `inset(${b.top}% 0 ${100 - b.bot}% 0)`;
            return (
              <div key={bi} style={{ position: 'absolute', inset: 0, clipPath: clip }}>
                {/* Cyan color split channel */}
                <div style={{
                  position: 'absolute',
                  inset: 0,
                  transform: `translateX(${(bandShift - splitPx).toFixed(1)}px)`,
                  opacity: 0.72,
                  mixBlendMode: bg === BK ? 'screen' : 'normal',
                }}>
                  {renderCoreAt(t, CYN)}
                </div>
                {/* Red/Accent color split channel */}
                <div style={{
                  position: 'absolute',
                  inset: 0,
                  transform: `translateX(${(bandShift + splitPx).toFixed(1)}px)`,
                  opacity: 0.72,
                  mixBlendMode: bg === BK ? 'screen' : 'normal',
                }}>
                  {renderCoreAt(t, ACC)}
                </div>
                {/* Main shifted ink band */}
                <div style={{
                  position: 'absolute',
                  inset: 0,
                  transform: `translateX(${bandShift.toFixed(1)}px)`,
                }}>
                  {renderCoreAt(t, null)}
                </div>
              </div>
            );
          })}
          {/* Crisp horizontal tape tracking streaks along tear seams */}
          {[24, 53, 76].map((pct, si) => (
            <div key={si} style={{
              position: 'absolute',
              left: `${Math.round(hash(cutIndex * 19 + si) * 20)}%`,
              width: `${55 + Math.round(hash(cutIndex * 19 + si + 3) * 40)}%`,
              top: `${pct}%`,
              height: Math.max(3, Math.round(unit * 0.004)),
              background: si % 2 === 0 ? CYN : WH,
              opacity: 0.55,
            }} />
          ))}
        </div>
      );
    }

    return renderCoreAt(t, null);
  };

  return (
    <div style={{ position: 'relative', width, height, background: bg, overflow: 'hidden' }}>
      <svg width="0" height="0" style={{ position: 'absolute' }}>
        <defs>
          <filter id={roughId} x="-12%" y="-12%" width="124%" height="124%">
            <feTurbulence type="fractalNoise" baseFrequency="0.030 0.044" numOctaves="3" seed={(cutIndex + C.seed) % 89} result="n" />
            <feDisplacementMap in="SourceGraphic" in2="n" scale="8.5" xChannelSelector="R" yChannelSelector="G" />
          </filter>
          <filter id={grainId}>
            <feTurbulence type="fractalNoise" baseFrequency="0.70" numOctaves="2" seed={(cutIndex * 11 + C.seed) % 97} />
            <feColorMatrix type="saturate" values="0" />
          </filter>
        </defs>
      </svg>

      {isFastMove ? (
        <MotionBlur time={time} fps={rate} shutter={120} samples={18} render={renderAt} />
      ) : (
        renderAt(time)
      )}

      {/* Worn print ink specks, dropout pinholes & tactile paper grain */}
      {treatment === 'print' ? (
        <>
          <svg
            width={width}
            height={height}
            viewBox={`0 0 ${width} ${height}`}
            style={{ position: 'absolute', inset: 0, pointerEvents: 'none' }}
          >
            {printSpecks.map((sp, i) => (
              <ellipse
                key={i}
                cx={sp.cx.toFixed(1)}
                cy={sp.cy.toFixed(1)}
                rx={sp.rx.toFixed(1)}
                ry={sp.ry.toFixed(1)}
                fill={sp.fill}
                opacity={sp.op.toFixed(2)}
                transform={`rotate(${sp.rot} ${sp.cx.toFixed(1)} ${sp.cy.toFixed(1)})`}
              />
            ))}
          </svg>
          <div style={{
            position: 'absolute',
            inset: 0,
            pointerEvents: 'none',
            opacity: bg === BK ? 0.14 : 0.18,
            mixBlendMode: bg === BK ? 'screen' : 'overlay',
            filter: `url(#${grainId})`,
            background: '#808080',
          }} />
        </>
      ) : null}

      {/* Analog tape scanlines & faint video noise */}
      {treatment === 'tape' ? (
        <div style={{
          position: 'absolute',
          inset: 0,
          pointerEvents: 'none',
          backgroundImage: 'repeating-linear-gradient(180deg, rgba(0,0,0,0.18) 0px, rgba(0,0,0,0.18) 2px, transparent 2px, transparent 5px)',
        }} />
      ) : null}
    </div>
  );
}
