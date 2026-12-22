// size: 1920x1080 or 1080x1920
// Centered mark: repeating texture walls (dot grid, mini-mark wallpaper, accent ASCII data columns, kinetic broken-letter tile wall).
// Modes: dot-grid, mark-wallpaper, ascii-matrix, token-tiles.
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height }) {
const CONFIG = {
  mode: 'token-tiles', // 'dot-grid' | 'mark-wallpaper' | 'ascii-matrix' | 'token-tiles'
  bg: '', // optional override; defaults to accent when empty
  accent: '#0F52C7',
  secondary: '#93979d',
  darkBg: '#000000',
  dotColor: '#45433b',
  markFill: '#ffffff',
  markBadge: '#0a0b10', // optional pill/circle behind mark in busy walls
  markPath: 'M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z',
  tokens: ['plastic', 'timeline', 'grade', 'frame', 'render', 'metal', 'shaders', 'export', 'cut', 'track', 'keyframe', 'audio'],
  matrixChars: '01█▓▒░│┼═', // combined with tokens[0] uppercase in ascii-matrix
  wallpaperColors: ['#e53935', '#f58220', '#f0c419', '#5cb85c', '#1e88e5', '#8e44ad'],
  flipAt: 0.23, // token-tiles: second phase switches to dark high-contrast flicker
  vivid: false, // ascii-matrix: bright electric accent mode
  font: 'JetBrains Mono',
  duration: 0.5,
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
const cx = width / 2;
const cy = height / 2;
const unit = Math.min(width, height);
const markSize = Math.round((unit * 0.118) / 2) * 2;
const hash = (n) => {
  const x = Math.sin(n * 127.1 + 311.7) * 43758.5453;
  return x - Math.floor(x);
};

// Break user words into irregular 1-3 character letter fragments & punctuation (tokenizer-block feel)
const buildFragments = (words) => {
  const out = [];
  const src = (words && words.length ? words : ['frame', 'cut', 'grade', 'render', 'export']);
  for (let i = 0; i < src.length; i++) {
    const w = String(src[i]).toLowerCase();
    let p = 0;
    while (p < w.length) {
      const len = ((i + p) % 3 === 0) ? 1 : (((i + p) % 3 === 1) ? 2 : 3);
      out.push(w.slice(p, p + len));
      p += len;
    }
    if (i % 3 === 0) out.push('.');
    if (i % 5 === 2) out.push('◆');
  }
  return out;
};
const fragments = buildFragments(C.tokens);

const renderMark = (size, fill) => (
  <svg width={size} height={size} viewBox="0 0 100 100" style={{ display: 'block' }}>
    <path d={C.markPath} fill={fill} fillRule="evenodd" />
  </svg>
);

const isDarkTilePhase = C.mode === 'token-tiles' && time >= C.flipAt;
const rootBg = isDarkTilePhase ? C.darkBg : (C.bg || C.accent);

// Center mark (optional crisp dark ring only if requested)
const badgePad = C.markBadge ? Math.round((markSize * 0.16) / 2) * 2 : 0;
const badgeSize = markSize + badgePad;

// Generate wildly varied block widths (slivers, tight single-letter tiles, medium blocks, and giant wide spans)
const buildPhase1Rows = () => {
  const rowCount = 5;
  const rowH = height / rowCount;
  const step = Math.floor(time * 12);
  // Hand-tuned rhythmic width patterns (as shares of frame width) shuffled by step for erratic tokenizer energy
  const templates = [
    [0.34, 0.055, 0.025, 0.06, 0.055, 0.025, 0.085, 0.055, 0.16, 0.14],
    [0.075, 0.065, 0.08, 0.035, 0.025, 0.04, 0.06, 0.025, 0.035, 0.42, 0.06, 0.08],
    [0.74, 0.045, 0.055, 0.035, 0.025, 0.065, 0.035],
    [0.78, 0.22],
    [0.055, 0.05, 0.05, 0.05, 0.045, 0.08, 0.055, 0.16, 0.455],
  ];
  return Array.from({ length: rowCount }).map((_, r) => {
    const pat = templates[(r + step) % templates.length];
    const insetRow = (r === rowCount - 1);
    const cells = [];
    let x = 0;
    for (let c = 0; c < pat.length; c++) {
      const wFrac = pat[(c + step) % pat.length];
      const cw = c === pat.length - 1 ? Math.max(40, width - x) : Math.round(wFrac * width);
      const seed = r * 53 + c * 19 + step * 7;
      const rv = hash(seed);
      const isSliver = wFrac <= 0.032;
      const isWide = wFrac >= 0.30;
      const isBlue = isSliver || (r === 3 && c === 0) || (r === 0 && (c === 3 || c === 4)) || rv > 0.78;
      const bg = isBlue ? C.accent : C.secondary;
      const rawFrag = fragments[(r * 11 + c * 3 + step) % fragments.length];
      const frag = isSliver ? '' : (isWide && rv > 0.85 ? '' : (cw < rowH * 0.72 ? rawFrag.slice(0, 1) : rawFrag));
      cells.push({ x, w: cw, bg, frag, isSliver, isWide, inset: insetRow && c < 7 });
      x += cw;
    }
    return { r, y: r * rowH, h: Math.ceil(rowH), cells, insetRow };
  });
};

const buildPhase2Rows = () => {
  const rowCount = 7;
  const rowH = height / rowCount;
  const tick = Math.floor((time - C.flipAt) * 18);
  return Array.from({ length: rowCount }).map((_, r) => {
    const cells = [];
    let x = 0;
    let c = 0;
    while (x < width) {
      const seed = r * 71 + c * 29 + tick * 13;
      const rv = hash(seed);
      const wv = hash(seed + 41);
      // Very unequal widths: narrow 4-8% slivers, medium 12-22% blocks, or giant 32-52% spans
      const frac = wv < 0.30 ? (0.045 + wv * 0.14) : (wv < 0.68 ? (0.14 + (wv - 0.30) * 0.32) : (0.32 + (wv - 0.68) * 0.62));
      const cw = Math.min(width - x, Math.max(48, Math.round(frac * width)));
      // Left side favors large brand-blue blocks, right side favors stark black voids + crisp grey chunks
      const leftBias = x < width * 0.46;
      let bg = '#000000';
      let fg = '#b0b6c0';
      if (leftBias && rv < 0.72) { bg = C.accent; fg = '#05070c'; }
      else if (rv > 0.74) { bg = '#93979d'; fg = '#080a0f'; }
      else if (rv > 0.56) { bg = '#484b52'; fg = '#05070c'; }
      else { bg = '#000000'; fg = '#b8bec8'; }

      // Build broken loosely spaced fragment string scaled to block width
      const showTxt = hash(seed + 97) > 0.28;
      let txt = '';
      if (showTxt) {
        const count = cw > width * 0.32 ? 3 : (cw > width * 0.16 ? 2 : 1);
        const parts = [];
        for (let k = 0; k < count; k++) {
          parts.push(fragments[(r * 13 + c * 5 + k * 7 + tick) % fragments.length]);
        }
        txt = parts.join('   ');
      }
      cells.push({ x, w: cw, bg, fg, txt, align: hash(seed + 19) > 0.5 ? 'flex-start' : 'center' });
      x += cw;
      c++;
    }
    return { r, y: r * rowH, h: Math.ceil(rowH), cells };
  });
};

return (
  <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: rootBg, fontFamily: `${C.font}, Inter, sans-serif` }}>
    {C.mode === 'dot-grid' ? (
      <div style={{
        ...A, inset: -40,
        backgroundImage: `radial-gradient(${C.dotColor} 2.6px, transparent 2.6px), radial-gradient(${C.dotColor} 2.6px, transparent 2.6px)`,
        backgroundSize: '36px 36px',
        backgroundPosition: `${(time * 40) % 36}px ${(time * 24) % 36}px, ${(18 + time * 40) % 36}px ${(18 + time * 24) % 36}px`,
        opacity: 0.72,
      }} />
    ) : null}

    {C.mode === 'mark-wallpaper' ? (
      <div style={{ ...A, inset: 0 }}>
        {Array.from({ length: 7 }).map((_, row) => {
          const cols = (C.wallpaperColors && C.wallpaperColors.length)
            ? C.wallpaperColors
            : ['#e53935', '#f58220', '#f0c419', '#5cb85c', '#1e88e5', '#8e44ad'];
          const y = (row + 0.5) * (height / 7);
          const count = width > height ? 11 : 7;
          return Array.from({ length: count }).map((__, col) => {
            const x = ((col + (row % 2) * 0.5) * (width / count) + time * 85) % (width + 120) - 60;
            if (Math.hypot(x - cx, y - cy) < markSize * 1.1) return null;
            const colHex = cols[(row * 3 + col) % cols.length];
            const ms = Math.round(unit * 0.026);
            return (
              <div key={`mw-${row}-${col}`} style={{ ...A, left: x - ms / 2, top: y - ms / 2, opacity: 0.9 }}>
                {renderMark(ms, colHex)}
              </div>
            );
          });
        })}
      </div>
    ) : null}

    {C.mode === 'ascii-matrix' ? (
      <div style={{ ...A, inset: 0 }}>
        <div style={{
          ...A, inset: 0,
          background: C.vivid
            ? `linear-gradient(90deg, ${mixHex(C.accent, '#000000', 0.88)} 0%, ${C.accent} 46%, ${mixHex(C.accent, '#ffffff', 0.72)} 54%, ${mixHex(C.accent, '#000000', 0.90)} 100%)`
            : `linear-gradient(90deg, ${mixHex(C.accent, '#000000', 0.42)} 0%, ${mixHex(C.accent, '#000000', 0.60)} 52%, ${mixHex(C.accent, '#000000', 0.76)} 58%, ${mixHex(C.accent, '#000000', 0.42)} 100%)`,
        }} />
        <div style={{
          ...A, inset: 0,
          display: 'grid',
          gridTemplateColumns: 'repeat(36, 1fr)',
          fontSize: Math.round(unit * 0.017),
          lineHeight: 1.15,
          color: C.vivid ? rgba(mixHex(C.accent, '#ffffff', 0.14), 0.62) : rgba(mixHex(C.accent, '#ffffff', 0.34), 0.34),
          overflow: 'hidden',
          letterSpacing: '0.08em',
        }}>
          {Array.from({ length: 36 }).map((_, col) => {
            const brightBand = col >= 17 && col <= 23;
            const step = Math.floor(time * 24 + col * 3);
            const brandChars = C.tokens && C.tokens[0] ? String(C.tokens[0]).toUpperCase() : '';
            const chars = (C.matrixChars || '01█▓▒░│┼═') + brandChars;
            let txt = '';
            for (let r = 0; r < 58; r++) {
              const idx = Math.floor(hash(col * 91 + r * 17 + step) * chars.length);
              txt += chars[idx] + '\n';
            }
            return (
              <pre key={`am-${col}`} style={{
                margin: 0,
                textAlign: 'center',
                color: brightBand ? rgba(mixHex(C.accent, '#ffffff', 0.08), 0.78) : undefined,
                background: brightBand ? rgba(mixHex(C.accent, '#ffffff', 0.48), 0.14) : 'transparent',
              }}>{txt}</pre>
            );
          })}
        </div>
      </div>
    ) : null}

    {C.mode === 'token-tiles' && !isDarkTilePhase ? (
      <div style={{ ...A, inset: 0, fontFamily: 'Plus Jakarta Sans, Inter, sans-serif' }}>
        {buildPhase1Rows().map((row) => (
          <div key={`p1r-${row.r}`} style={{
            ...A, left: 0, top: row.y, width, height: row.h,
            background: row.insetRow ? C.accent : C.secondary,
          }}>
            {row.cells.map((cell, ci) => (
              <div key={`p1c-${row.r}-${ci}`} style={{
                ...A,
                left: cell.x,
                top: cell.inset ? Math.round(row.h * 0.14) : 0,
                width: cell.w,
                height: cell.inset ? Math.round(row.h * 0.72) : row.h,
                boxSizing: 'border-box',
                background: cell.inset ? C.secondary : cell.bg,
                border: '4px solid #080a0f',
                color: '#05070b',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                fontSize: Math.max(18, Math.min(Math.round(row.h * (cell.inset ? 0.56 : 0.64)), Math.round(unit * 0.13), Math.round(Math.max(24, cell.w - 14) / Math.max(1, cell.frag.length * 0.62)))),
                fontWeight: 500,
                letterSpacing: '-0.03em',
                overflow: 'hidden',
                whiteSpace: 'nowrap',
              }}>
                {cell.frag}
              </div>
            ))}
          </div>
        ))}
      </div>
    ) : null}

    {C.mode === 'token-tiles' && isDarkTilePhase ? (
      <div style={{ ...A, inset: 0, fontFamily: `${C.font}, Inter, sans-serif` }}>
        {buildPhase2Rows().map((row) => (
          <div key={`p2r-${row.r}`} style={{ ...A, left: 0, top: row.y, width, height: row.h }}>
            {row.cells.map((cell, ci) => {
              const padX = cell.w < 130 ? 8 : 22;
              const maxByW = Math.round(Math.max(16, cell.w - padX * 2) / Math.max(1, cell.txt.length * 0.65));
              const p2Fs = Math.max(14, Math.min(Math.round(row.h * 0.52), Math.round(unit * 0.082), maxByW));
              return (
              <div key={`p2c-${row.r}-${ci}`} style={{
                ...A,
                left: cell.x,
                top: 0,
                width: cell.w,
                height: row.h,
                boxSizing: 'border-box',
                background: cell.bg,
                color: cell.fg,
                display: 'flex',
                alignItems: 'center',
                justifyContent: cell.align,
                padding: `0 ${padX}px`,
                fontSize: p2Fs,
                fontWeight: 500,
                letterSpacing: '0.04em',
                overflow: 'hidden',
                whiteSpace: 'nowrap',
              }}>
                {cell.txt}
              </div>
              );
            })}
          </div>
        ))}
      </div>
    ) : null}

    {/* Exact pixel-centered mark */}
    <div style={{
      ...A,
      left: cx - badgeSize / 2,
      top: cy - badgeSize / 2,
      width: badgeSize,
      height: badgeSize,
      borderRadius: C.markBadge ? '50%' : 0,
      background: C.markBadge || 'transparent',
      display: 'flex',
      alignItems: 'center',
      justifyContent: 'center',
      filter: C.mode === 'token-tiles' && !C.markBadge ? 'drop-shadow(0 0 12px rgba(0,0,0,0.65))' : 'none',
      zIndex: 10,
    }}>
      {renderMark(markSize, C.markFill)}
    </div>
  </div>
);
}
