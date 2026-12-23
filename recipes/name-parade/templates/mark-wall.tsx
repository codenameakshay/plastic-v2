// size: 1920x1080 or 1080x1920
// Mark Wall: a dense scrolling wall of all company marks at once (5 alternating counter-scrolling rows of 25+ distinct typography, badge & custom-join lockups with optical MotionBlur, archival print texture, and bold flat poster palettes).
// Edit CONFIG only. Works for any brand name from 3 to 14 letters (1 or 2 words) at 16:9 and 9:16.

import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, frame, width, height, fps }) {
  const CONFIG = {
    name: 'Plastic',
    smallprint: ['INC.', 'CORPORATION', 'LABORATORIES', 'WORKS', 'LOGIC', 'SYSTEMS', 'SOUND', 'OPTICS'],
    catalogLabel: 'Laboratories',
    catalogNumber: '118',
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
    seed: 404,
    fps: 24,
    duration: 3.333333333,
  };

  const C = CONFIG;
  const rate = fps || C.fps || 24;
  const f = typeof frame === 'number' ? frame : Math.round(time * rate);
  const unit = Math.min(width, height);
  const isPortrait = height > width;
  const pal = C.colours || {};
  const BK = pal.black || '#000000';
  const WH = pal.white || '#F5F5F5';
  const ACC = pal.accent || '#F81420';
  const GRN = pal.green || '#14F44E';
  const YEL = pal.yellow || '#F8E800';
  const CYN = pal.cyan || '#00E8F8';
  const BLU = pal.blue || '#1424FF';

  const rawName = String(C.name || 'Plastic').trim() || 'Plastic';
  const upper = rawName.toUpperCase();
  const lower = rawName.toLowerCase();
  const init1 = upper[0];
  const chars = upper.split('');
  const subs = (C.smallprint && C.smallprint.length > 0) ? C.smallprint : ['INC.', 'CORP.', 'WORKS', 'SYSTEMS'];

  // 80 frames (3.333s) split into 4 bold long-hold visual beats (each >= 10f, WCAG 2.3.1 safe)
  const beats = [
    { start: 0, end: 22, kind: 'wall', bg: BK, fg: WH, acc: WH, speed: 1.0, grain: true },
    { start: 22, end: 44, kind: 'wall', bg: YEL, fg: BLU, acc: BLU, speed: 1.25, grain: true },
    { start: 44, end: 54, kind: 'catalog', bg: BK, fg: ACC, num: String(C.catalogNumber || '118'), grain: false },
    { start: 54, end: 80, kind: 'wall', bg: BK, fg: CYN, acc: GRN, speed: 1.55, grain: false },
  ];
  let beat = beats[beats.length - 1];
  let beatIdx = beats.length - 1;
  for (let i = 0; i < beats.length; i++) {
    if (f >= beats[i].start && f < beats[i].end) {
      beat = beats[i];
      beatIdx = i;
      break;
    }
  }

  // Swiss catalog index card intercut
  if (beat.kind === 'catalog') {
    const catLabel = C.catalogLabel != null ? String(C.catalogLabel) : 'Laboratories';
    const fullLabel = catLabel ? `${rawName} ${catLabel}` : rawName;
    const baseFs = Math.round(unit * (isPortrait ? 0.062 : 0.058));
    const padX = Math.round(width * 0.045);
    const availCatW = width - padX * 2 - Math.round(baseFs * 1.2);
    const estCatChars = fullLabel.length + String(beat.num).length + 2;
    const fs = Math.max(20, Math.min(baseFs, Math.floor(availCatW / Math.max(1, estCatChars * 0.48))));
    return (
      <div style={{
        width,
        height,
        background: beat.bg,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'space-between',
        padding: `0 ${padX}px`,
        boxSizing: 'border-box',
      }}>
        <div style={{ fontFamily: 'Barlow Condensed, sans-serif', fontWeight: 700, fontSize: fs, color: beat.fg, whiteSpace: 'nowrap' }}>
          {fullLabel}
        </div>
        <div style={{ fontFamily: 'Barlow Condensed, sans-serif', fontWeight: 700, fontSize: fs, color: beat.fg, whiteSpace: 'nowrap' }}>
          {beat.num}
        </div>
      </div>
    );
  }

  // 5 distinct rows of marks (8 rows in 9:16) with 12 unique corporate & custom-join lockups
  const rowCount = isPortrait ? 8 : 5;
  const rowH = Math.floor(height / rowCount);
  const nameFactor = Math.min(1, 7 / Math.max(5, rawName.length));
  const grainId = `wall-grain-${beatIdx}`;

  const renderTile = (rowIdx, colIdx, fg, bg, acc) => {
    const id = (rowIdx * 7 + colIdx + beatIdx * 3) % 12;
    const baseFs = Math.round(rowH * 0.46 * nameFactor);
    const bw = Math.max(2, Math.round(rowH * 0.024));
    const sub = subs[(rowIdx + colIdx) % subs.length];

    if (id === 0) {
      // Inverted plaque with border
      return (
        <div style={{
          border: `${bw}px solid ${fg}`,
          background: fg,
          color: bg,
          padding: `${Math.round(rowH * 0.06)}px ${Math.round(rowH * 0.18)}px`,
          fontFamily: 'Archivo Black, sans-serif',
          fontSize: baseFs,
          letterSpacing: '-0.02em',
          lineHeight: 1.0,
          whiteSpace: 'nowrap',
        }}>{upper}</div>
      );
    }
    if (id === 1) {
      // Hollow outline tall condensed
      return (
        <div style={{
          fontFamily: 'Anton, sans-serif',
          fontSize: Math.round(baseFs * 1.28),
          color: 'transparent',
          WebkitTextStroke: `${Math.max(2, bw)}px ${acc}`,
          letterSpacing: '0.03em',
          lineHeight: 0.95,
          whiteSpace: 'nowrap',
        }}>{upper}</div>
      );
    }
    if (id === 2) {
      // Aperture disc + bold sans
      const d = Math.round(rowH * 0.56);
      return (
        <div style={{ display: 'flex', alignItems: 'center', gap: Math.round(rowH * 0.1) }}>
          <svg width={d} height={d} viewBox="0 0 100 100" style={{ display: 'block', flexShrink: 0 }}>
            <circle cx="50" cy="50" r="46" fill={acc} />
            <circle cx="50" cy="50" r="18" fill={bg} />
            <line x1="50" y1="50" x2="96" y2="30" stroke={bg} style={{ strokeWidth: 8 }} />
            <line x1="50" y1="50" x2="20" y2="90" stroke={bg} style={{ strokeWidth: 8 }} />
            <line x1="50" y1="50" x2="10" y2="25" stroke={bg} style={{ strokeWidth: 8 }} />
          </svg>
          <span style={{
            fontFamily: 'Montserrat, sans-serif', fontWeight: 900, fontSize: Math.round(baseFs * 0.94),
            color: fg, letterSpacing: '0.03em', whiteSpace: 'nowrap',
          }}>{upper}</span>
        </div>
      );
    }
    if (id === 3) {
      // Framed box with subline
      return (
        <div style={{
          border: `${bw}px solid ${fg}`,
          padding: `${Math.round(rowH * 0.05)}px ${Math.round(rowH * 0.14)}px`,
          display: 'flex', flexDirection: 'column', alignItems: 'center',
        }}>
          <div style={{
            fontFamily: 'Space Grotesk, sans-serif', fontWeight: 700, fontSize: Math.round(baseFs * 0.90),
            color: fg, lineHeight: 0.95, whiteSpace: 'nowrap',
          }}>{upper}</div>
          <div style={{
            fontFamily: 'JetBrains Mono, monospace', fontWeight: 700, fontSize: Math.max(11, Math.round(baseFs * 0.28)),
            color: acc, letterSpacing: '0.24em', marginTop: 2,
          }}>{sub}</div>
        </div>
      );
    }
    if (id === 4) {
      // Expressive italic serif with double rule
      return (
        <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'center' }}>
          <div style={{ width: '100%', height: Math.max(3, bw), background: acc, marginBottom: 4 }} />
          <div style={{
            fontFamily: 'Playfair Display, serif', fontWeight: 900, fontStyle: 'italic',
            fontSize: Math.round(baseFs * 1.05), color: fg, lineHeight: 0.92, whiteSpace: 'nowrap',
          }}>{rawName}</div>
          <div style={{ width: '100%', height: Math.max(3, bw), background: acc, marginTop: 4 }} />
        </div>
      );
    }
    if (id === 5) {
      // Inline striped retro
      return (
        <div style={{
          fontFamily: 'Bungee Inline, sans-serif', fontSize: Math.round(baseFs * 0.95),
          color: fg, letterSpacing: '0.02em', lineHeight: 0.95, whiteSpace: 'nowrap',
        }}>{upper}</div>
      );
    }
    if (id === 6) {
      // Circle monogram + lowercase sans
      const d = Math.round(rowH * 0.54);
      return (
        <div style={{ display: 'flex', alignItems: 'center', gap: Math.round(rowH * 0.08) }}>
          <svg width={d} height={d} viewBox="0 0 100 100" style={{ display: 'block', flexShrink: 0 }}>
            <circle cx="50" cy="50" r="46" fill={fg} />
            <text x="50" y="68" fill={bg} style={{ fontFamily: 'Archivo Black, sans-serif', fontSize: 52, textAnchor: 'middle' }}>{init1}</text>
          </svg>
          <span style={{
            fontFamily: 'Inter Tight, sans-serif', fontWeight: 800, fontSize: Math.round(baseFs * 1.04),
            color: fg, letterSpacing: '-0.04em', whiteSpace: 'nowrap',
          }}>{lower}</span>
        </div>
      );
    }
    if (id === 7) {
      // Heavy slab serif + pill tag
      return (
        <div style={{ display: 'flex', alignItems: 'center', gap: Math.round(rowH * 0.08) }}>
          <span style={{
            fontFamily: 'Alfa Slab One, serif', fontSize: Math.round(baseFs * 0.96),
            color: acc, whiteSpace: 'nowrap',
          }}>{rawName}</span>
          <span style={{
            border: `${bw}px solid ${fg}`, borderRadius: 999,
            padding: `2px ${Math.round(rowH * 0.08)}px`,
            fontFamily: 'Space Grotesk, sans-serif', fontWeight: 700,
            fontSize: Math.max(11, Math.round(baseFs * 0.30)), color: fg,
          }}>{sub}</span>
        </div>
      );
    }
    if (id === 8) {
      // Stencil block
      return (
        <div style={{
          fontFamily: 'Black Ops One, sans-serif', fontSize: Math.round(baseFs * 1.04),
          color: fg, letterSpacing: '0.03em', whiteSpace: 'nowrap',
        }}>{upper}</div>
      );
    }
    if (id === 9) {
      // Custom join: Horizontal razor cut through all letters
      return (
        <div style={{ position: 'relative', display: 'inline-block' }}>
          <div style={{
            fontFamily: 'Archivo Black, sans-serif', fontSize: Math.round(baseFs * 1.04),
            color: fg, letterSpacing: '-0.02em', lineHeight: 0.95, whiteSpace: 'nowrap',
          }}>{upper}</div>
          <div style={{
            position: 'absolute', left: -4, right: -4, top: '48%', height: Math.max(3, Math.round(baseFs * 0.08)),
            background: bg,
          }} />
        </div>
      );
    }
    if (id === 10) {
      // Custom join: Individual boxed letter tiles
      const tileFs = Math.round(baseFs * 0.78);
      return (
        <div style={{ display: 'flex', gap: Math.max(3, Math.round(rowH * 0.02)) }}>
          {chars.filter((ch) => ch !== ' ').map((ch, ci) => (
            <div key={ci} style={{
              background: acc,
              color: bg,
              width: Math.round(tileFs * 1.08),
              height: Math.round(tileFs * 1.12),
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              fontFamily: 'Space Grotesk, sans-serif',
              fontWeight: 700,
              fontSize: tileFs,
              lineHeight: 1.0,
            }}>{ch}</div>
          ))}
        </div>
      );
    }
    // 11: Monoton neon lines
    return (
      <div style={{
        fontFamily: 'Monoton, sans-serif', fontSize: Math.round(baseFs * 0.92),
        color: acc, letterSpacing: '0.05em', whiteSpace: 'nowrap',
      }}>{upper}</div>
    );
  };

  const rows = Array.from({ length: rowCount }, (_, i) => i);
  const cols = Array.from({ length: 8 }, (_, i) => i);

  const renderWallAt = (t) => {
    const localT = Math.max(0, t - beat.start / rate);
    return (
      <div style={{
        position: 'absolute',
        inset: 0,
        display: 'flex',
        flexDirection: 'column',
        justifyContent: 'space-between',
      }}>
        {rows.map((r) => {
          const dir = r % 2 === 0 ? -1 : 1;
          const pxPerSec = width * (0.28 + (r % 3) * 0.09) * beat.speed;
          const shift = dir * (localT * pxPerSec) - (r % 2 === 0 ? 0 : width * 0.65);
          return (
            <div key={r} style={{
              height: rowH,
              width: '100%',
              overflow: 'hidden',
              borderBottom: r < rowCount - 1 ? `2px solid color-mix(in srgb, ${beat.fg} 18%, transparent)` : 'none',
              display: 'flex',
              alignItems: 'center',
            }}>
              <div style={{
                display: 'flex',
                alignItems: 'center',
                gap: Math.round(rowH * 0.30),
                transform: `translateX(${shift.toFixed(1)}px)`,
                paddingLeft: Math.round(rowH * 0.2),
              }}>
                {cols.map((c) => (
                  <div key={c} style={{ flexShrink: 0, display: 'flex', alignItems: 'center' }}>
                    {renderTile(r, c, beat.fg, beat.bg, beat.acc)}
                  </div>
                ))}
              </div>
            </div>
          );
        })}
      </div>
    );
  };

  return (
    <div style={{ position: 'relative', width, height, background: beat.bg, overflow: 'hidden' }}>
      <svg width="0" height="0" style={{ position: 'absolute' }}>
        <defs>
          <filter id={grainId}>
            <feTurbulence type="fractalNoise" baseFrequency="0.72" numOctaves="2" seed={(beatIdx * 19 + C.seed) % 97} />
            <feColorMatrix type="saturate" values="0" />
          </filter>
        </defs>
      </svg>
      <MotionBlur time={time} fps={rate} shutter={140} samples={8} render={renderWallAt} />
      {beat.grain ? (
        <div style={{
          position: 'absolute',
          inset: 0,
          pointerEvents: 'none',
          opacity: beat.bg === BK ? 0.12 : 0.16,
          mixBlendMode: beat.bg === BK ? 'screen' : 'overlay',
          filter: `url(#${grainId})`,
          background: '#808080',
        }} />
      ) : null}
    </div>
  );
}
