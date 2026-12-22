// size: 1920x1080 or 1080x1920
// Archive Launch Film — Multi-Era Found-Footage Montage + Centered Bold Lit-Word Typography.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
// Assets: bind stock videos/photos as clip0, clip1, ... matching CONFIG.shots[].asset and collage[].asset.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, fps, width, height, assets }) {
  const CONFIG = {
    accent: '#5BE0D4',
    paperBg: '#FDFDFA',
    textColor: '#FFFFFF',
    font: 'Inter',
    monoFont: 'JetBrains Mono',
    openSlit: true, // crisp white screen with horizontal slit snapping open vertically
    openSlitDuration: 0.28,
    shots: [
      {
        start: 0.0,
        end: 5.0,
        asset: 'clip0',
        era: 'printout-16mm', // 'printout-16mm' | 'bw-16mm' | 'sepia-16mm' | 'vhs-80s' | 'blueprint-crt' | 'cyan-archive' | 'optics-red' | 'night-vision' | 'patent-diagram'
        zoomStart: 1.02,
        zoomEnd: 1.09,
        panX: 0.0,
        panY: -0.02,
        printoutColumns: [
          '01895  16  003500  00102',
          '01912  18  003500  00108',
          '01924  24  002400  00124',
          '01936  24  003500  00210',
          '01948  24  003500  00288',
          '01956  30  005250  00400',
          '01971  30  006000  00600',
          '01989  24  010800  00890',
        ],
        collage: [
          { at: 2.8, asset: 'clip1', cell: 4, era: 'bw-16mm' },
          { at: 3.1, asset: 'clip2', cell: 1, era: 'sepia-16mm' },
          { at: 3.4, asset: 'clip3', cell: 3, era: 'vhs-80s' },
          { at: 3.7, asset: 'clip1', cell: 7, era: 'bw-16mm' },
          { at: 4.0, asset: 'clip2', cell: 5, era: 'cyan-archive' },
          { at: 4.3, asset: 'clip3', cell: 2, era: 'bw-16mm' },
          { at: 4.6, asset: 'clip1', cell: 8, era: 'vhs-80s' },
        ],
      },
    ],
    lines: [
      {
        start: 0.35,
        end: 4.9,
        peelAt: 4.15,
        litWindow: 3, // 2 or 3 newest words stay 100% bright white; earlier words stay readable at ~72%
        words: [
          { text: 'For', at: 0.35 },
          { text: 'over', at: 0.55 },
          { text: 'a', at: 0.80 },
          { text: 'century,', at: 0.92 },
          { text: 'every', at: 1.55 },
          { text: 'film', at: 1.88 },
          { text: 'was', at: 2.18 },
          { text: 'built', at: 2.40 },
          { text: 'one', at: 3.05 },
          { text: 'cut', at: 3.30 },
          { text: 'at', at: 3.55 },
          { text: 'a', at: 3.70 },
          { text: 'time.', at: 3.85 },
        ],
      },
    ],
  };

  const C = CONFIG;
  const A = { position: 'absolute' };
  const safeFps = fps || 24;
  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const easeOut = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const expoOut = (x) => {
    const t = clamp(x);
    return t >= 1 ? 1 : 1 - Math.pow(2, -10 * t);
  };
  const easeInOut = (x) => {
    const t = clamp(x);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };
  const isTall = height > width;
  const unit = Math.min(width, height);
  const s = unit / 1080;

  // Deterministic pseudo-noise from integer frame for 16mm grain & gate weave
  const fIdx = Math.floor(time * safeFps);
  const hash = (n) => {
    const x = Math.sin(n * 127.1 + 311.7) * 43758.5453123;
    return x - Math.floor(x);
  };
  const grainShiftX = Math.round((hash(fIdx * 1.7) - 0.5) * 48);
  const grainShiftY = Math.round((hash(fIdx * 2.3 + 19) - 0.5) * 48);

  // High-contrast era filters so 0-6s and every archival clip match rich documentary stock (never flat pale gray!)
  const eraFilter = (era) => {
    if (era === 'printout-16mm') return 'grayscale(0.86) sepia(0.18) contrast(1.52) brightness(0.94)';
    if (era === 'bw-16mm') return 'grayscale(1) contrast(1.62) brightness(0.95)';
    if (era === 'sepia-16mm') return 'grayscale(0.76) sepia(0.32) contrast(1.54) brightness(0.94)';
    if (era === 'vhs-80s') return 'saturate(1.22) contrast(1.34) sepia(0.14) hue-rotate(-6deg) brightness(0.94)';
    if (era === 'blueprint-crt') return 'grayscale(1) contrast(1.52) brightness(0.72)';
    if (era === 'cyan-archive') return 'saturate(0.92) contrast(1.42) brightness(0.86) hue-rotate(-14deg)';
    if (era === 'optics-red') return 'contrast(1.44) saturate(1.28) brightness(0.90)';
    if (era === 'night-vision') return 'grayscale(1) contrast(1.66) brightness(0.92)';
    if (era === 'patent-diagram') return 'grayscale(1) contrast(1.38) brightness(1.02) sepia(0.12)';
    return 'contrast(1.24) saturate(0.92)';
  };

  // Find active shot
  let shot = C.shots[C.shots.length - 1];
  for (let i = 0; i < C.shots.length; i++) {
    if (time >= C.shots[i].start && time < C.shots[i].end) {
      shot = C.shots[i];
      break;
    }
  }
  const shotDur = Math.max(0.05, shot.end - shot.start);
  const shotU = clamp((time - shot.start) / shotDur);
  const shotEase = easeInOut(shotU);
  const zoom = (shot.zoomStart || 1.02) + ((shot.zoomEnd || 1.08) - (shot.zoomStart || 1.02)) * shotEase;
  const panX = (shot.panX || 0) * width * (shotEase - 0.5);
  const panY = (shot.panY || 0) * height * (shotEase - 0.5);
  const weaveX = (shot.era === 'bw-16mm' || shot.era === 'sepia-16mm' || shot.era === 'printout-16mm') ? (hash(fIdx * 3.1) - 0.5) * 2.2 * s : 0;
  const weaveY = (shot.era === 'bw-16mm' || shot.era === 'sepia-16mm' || shot.era === 'printout-16mm') ? (hash(fIdx * 4.7 + 7) - 0.5) * 2.2 * s : 0;

  const isLightShot = (shot.era === 'printout-16mm' && Boolean(shot.printoutColumns)) || shot.era === 'patent-diagram';

  const renderEraMedia = (assetName, era, zVal, px, py, extraSpec) => {
    const media = assets && assetName ? assets[assetName] : null;
    const isCRT = era === 'blueprint-crt';
    const isPatent = era === 'patent-diagram';
    const isNV = era === 'night-vision';
    const isCyan = era === 'cyan-archive';
    const isVHS = era === 'vhs-80s';
    const isRed = era === 'optics-red';
    const isBW = era === 'bw-16mm' || era === 'sepia-16mm';

    return (
      <div style={{ ...A, inset: 0, overflow: 'hidden', background: isCRT ? '#112EB8' : isPatent ? '#D8D5CA' : '#060709' }}>
        {/* Base photo/video */}
        {media && !(extraSpec && extraSpec.printoutColumns) ? (
          <img
            src={media.url}
            style={{
              ...A,
              inset: 0,
              width: '100%',
              height: '100%',
              objectFit: 'cover',
              transform: `translate(${(px + weaveX).toFixed(2)}px, ${(py + weaveY).toFixed(2)}px) scale(${zVal.toFixed(4)})`,
              filter: eraFilter(era),
            }}
          />
        ) : null}

        {/* High-contrast 16mm scrolling archival data printout (luminous warm paper + dark bold numerals, matching ref 0-4s!) */}
        {extraSpec && extraSpec.printoutColumns ? (() => {
          const rows = extraSpec.printoutColumns;
          const scrollPx = (time - shot.start) * 62 * s;
          const rowH = Math.round((isTall ? 66 : 62) * s);
          const totalRows = 26;
          return (
            <div style={{
              ...A,
              inset: 0,
              background: '#D5D2C7',
              overflow: 'hidden',
            }}>
              {/* Very subtle dark mechanical grain texture underneath so paper stays crisp, never muddy flat gray */}
              {media ? (
                <img
                  src={media.url}
                  style={{
                    ...A, inset: 0, width: '100%', height: '100%', objectFit: 'cover',
                    opacity: 0.12, filter: 'grayscale(1) contrast(1.85) brightness(0.95)', mixBlendMode: 'multiply',
                  }}
                />
              ) : null}
              <div style={{
                ...A,
                left: 0, right: 0, top: -rowH * 2,
                transform: `translate(${weaveX.toFixed(2)}px, ${(-scrollPx % (rowH * rows.length) + weaveY).toFixed(2)}px)`,
                display: 'flex',
                flexDirection: 'column',
                alignItems: 'center',
                gap: `${Math.round(8 * s)}px`,
                fontFamily: `${C.monoFont}, monospace`,
                fontSize: Math.round((isTall ? 40 : 48) * s),
                fontWeight: 600,
                letterSpacing: '0.10em',
                color: '#191815',
                opacity: 0.88,
                lineHeight: 1.2,
                whiteSpace: 'pre',
                filter: 'blur(0.45px)',
              }}>
                {Array.from({ length: totalRows }).map((_, rIdx) => {
                  const base = rows[rIdx % rows.length];
                  const colStr = isTall ? base : `${base}     ${rows[(rIdx + 3) % rows.length]}`;
                  return (
                    <div key={`pr-${rIdx}`} style={{ height: rowH, display: 'flex', alignItems: 'center' }}>
                      {colStr}
                    </div>
                  );
                })}
              </div>
              {/* Authentic 16mm photographic lamp vignette: bright warm center, dark aged corners */}
              <div style={{
                ...A, inset: 0,
                background: 'radial-gradient(ellipse at 54% 48%, rgba(255,252,242,0.14) 0%, rgba(160,156,144,0.06) 46%, rgba(16,14,11,0.58) 100%)',
              }} />
            </div>
          );
        })() : null}

        {/* Era-specific colour & optical ageing */}
        {isCRT ? (
          <div style={{ ...A, inset: 0 }}>
            <div style={{ ...A, inset: 0, background: 'rgba(18, 52, 204, 0.84)', mixBlendMode: 'color' }} />
            <div style={{ ...A, inset: 0, background: 'linear-gradient(180deg, rgba(14,42,188,0.72), rgba(10,30,152,0.84))' }} />
            {extraSpec && extraSpec.crtRows ? (
              <div style={{
                ...A,
                inset: `${Math.round((isTall ? 140 : 76) * s)}px ${Math.round((isTall ? 64 : 136) * s)}px`,
                transform: `perspective(${Math.round(1100 * s)}px) rotateY(-3deg) rotateX(1.5deg) scale(${(1.0 + shotEase * 0.03).toFixed(4)})`,
                fontFamily: `${C.monoFont}, monospace`,
                color: '#E6F2FF',
                textShadow: '0 0 12px rgba(140,190,255,0.72)',
                display: 'flex',
                flexDirection: 'column',
                justifyContent: 'space-between',
                padding: `${Math.round(36 * s)}px 0`,
                opacity: 0.84,
              }}>
                <div style={{
                  fontSize: Math.round((isTall ? 24 : 26) * s),
                  fontWeight: 700,
                  letterSpacing: '0.12em',
                  borderBottom: `${Math.max(2, Math.round(3 * s))}px solid rgba(220,238,255,0.52)`,
                  paddingBottom: Math.round(12 * s),
                  display: 'flex',
                  justifyContent: 'space-between',
                }}>
                  <span>{extraSpec.crtHeaderLeft || 'REEL INDEX'}</span>
                  <span>{extraSpec.crtHeaderRight || 'TIMECODE'}</span>
                </div>
                {extraSpec.crtRows.map((row, idx) => {
                  const mid = Math.ceil(extraSpec.crtRows.length / 2);
                  return (
                    <div key={`crt-${idx}`} style={{
                      display: 'flex',
                      justifyContent: 'space-between',
                      fontSize: Math.round((isTall ? 24 : 33) * s),
                      fontWeight: 600,
                      letterSpacing: '0.04em',
                      opacity: 0.88,
                      marginTop: idx === mid ? Math.round((isTall ? 160 : 132) * s) : 0,
                    }}>
                      <span>{row[0]}</span>
                      <span>{row[1]}</span>
                    </div>
                  );
                })}
              </div>
            ) : null}
            <div style={{
              ...A, inset: 0,
              backgroundImage: 'repeating-linear-gradient(180deg, rgba(0,8,40,0.34) 0px, rgba(0,8,40,0.34) 2px, transparent 2px, transparent 6px)',
            }} />
            <div style={{ ...A, inset: 0, background: 'radial-gradient(ellipse at 50% 50%, transparent 45%, rgba(2,6,26,0.74) 100%)' }} />
          </div>
        ) : null}

        {isPatent ? (
          <div style={{ ...A, inset: 0, background: '#CCC8BC' }}>
            <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0 }}>
              <g transform={`translate(${width * 0.5}, ${height * 0.5}) scale(${(0.95 + shotEase * 0.08).toFixed(4)}) translate(${-width * 0.5}, ${-height * 0.5})`}>
                <text
                  x={width * 0.72}
                  y={height * 0.24}
                  fill="#161512"
                  style={{ fontFamily: `${C.monoFont}, monospace`, fontSize: Math.round(34 * s), fontWeight: 700, letterSpacing: '0.08em' }}
                >
                  {extraSpec && extraSpec.blueprintTitle ? extraSpec.blueprintTitle : 'FIG. 2'}
                </text>
                <rect x={width * 0.14} y={height * 0.30} width={width * 0.72} height={height * 0.40} fill="none" stroke="#181714" style={{ strokeWidth: 3.2 * s }} />
                {Array.from({ length: 14 }).map((_, k) => (
                  <g key={`sp-${k}`}>
                    <rect x={width * 0.16 + k * width * 0.049} y={height * 0.325} width={width * 0.024} height={height * 0.032} fill="none" stroke="#181714" style={{ strokeWidth: 2.2 * s }} />
                    <rect x={width * 0.16 + k * width * 0.049} y={height * 0.643} width={width * 0.024} height={height * 0.032} fill="none" stroke="#181714" style={{ strokeWidth: 2.2 * s }} />
                  </g>
                ))}
                <circle cx={width * 0.30} cy={height * 0.50} r={unit * 0.13} fill="none" stroke="#181714" style={{ strokeWidth: 3.2 * s }} />
                <circle cx={width * 0.30} cy={height * 0.50} r={unit * 0.055} fill="none" stroke="#181714" style={{ strokeWidth: 2.4 * s }} />
                <circle cx={width * 0.68} cy={height * 0.50} r={unit * 0.13} fill="none" stroke="#181714" style={{ strokeWidth: 3.2 * s }} />
                <circle cx={width * 0.68} cy={height * 0.50} r={unit * 0.055} fill="none" stroke="#181714" style={{ strokeWidth: 2.4 * s }} />
                <line x1={width * 0.49} y1={height * 0.18} x2={width * 0.49} y2={height * 0.82} stroke="#181714" style={{ strokeWidth: 2.6 * s, strokeDasharray: `${12 * s} ${8 * s}` }} />
                <line x1={width * 0.10} y1={height * 0.50} x2={width * 0.90} y2={height * 0.50} stroke="#181714" style={{ strokeWidth: 1.8 * s, strokeDasharray: `${8 * s} ${6 * s}` }} />
                <text x={width * 0.16} y={height * 0.24} fill="#24231F" style={{ fontFamily: `${C.monoFont}, monospace`, fontSize: Math.round(22 * s), fontWeight: 600 }}>
                  {extraSpec && extraSpec.blueprintSubtitle ? extraSpec.blueprintSubtitle : 'OPTICAL GATE / SPLICE AXIS'}
                </text>
              </g>
            </svg>
            <div style={{ ...A, inset: 0, background: 'radial-gradient(ellipse at 50% 50%, transparent 45%, rgba(30,26,20,0.42) 100%)' }} />
          </div>
        ) : null}

        {isNV ? (
          <div style={{ ...A, inset: 0 }}>
            <div style={{ ...A, inset: 0, background: '#1EE83B', mixBlendMode: 'multiply', opacity: 0.92 }} />
            <div style={{ ...A, inset: 0, background: 'radial-gradient(circle at 50% 50%, rgba(56,240,80,0.22) 0%, rgba(4,16,6,0.55) 68%, rgba(2,6,3,0.92) 100%)' }} />
            <div style={{
              ...A, inset: 0, opacity: 0.30,
              backgroundImage: 'repeating-linear-gradient(180deg, rgba(0,22,4,0.45) 0px, rgba(0,22,4,0.45) 2px, transparent 2px, transparent 5px)',
            }} />
          </div>
        ) : null}

        {isCyan ? (
          <div style={{ ...A, inset: 0 }}>
            <div style={{ ...A, inset: 0, background: 'linear-gradient(180deg, rgba(14,56,78,0.36), rgba(5,20,34,0.56))', mixBlendMode: 'multiply' }} />
            <div style={{ ...A, inset: 0, background: 'rgba(56,168,200,0.16)', mixBlendMode: 'screen' }} />
            <div style={{ ...A, inset: 0, background: 'radial-gradient(ellipse at 50% 50%, transparent 40%, rgba(2,8,14,0.72) 100%)' }} />
          </div>
        ) : null}

        {isVHS ? (
          <div style={{ ...A, inset: 0 }}>
            <div style={{ ...A, inset: 0, background: 'linear-gradient(135deg, rgba(130,36,88,0.14), rgba(24,42,88,0.12))', mixBlendMode: 'screen' }} />
            <div style={{
              ...A, inset: 0, opacity: 0.24,
              backgroundImage: 'repeating-linear-gradient(180deg, rgba(0,0,0,0.42) 0px, rgba(0,0,0,0.42) 1px, transparent 1px, transparent 4px)',
            }} />
            <div style={{
              ...A, left: 0, right: 0, bottom: 0, height: Math.max(4, Math.round(7 * s)),
              background: 'repeating-linear-gradient(90deg, rgba(255,255,255,0.22) 0px, rgba(40,40,40,0.5) 14px, rgba(200,190,220,0.18) 28px)',
              transform: `translateX(${((fIdx * 37) % 40) - 20}px)`,
            }} />
            <div style={{ ...A, inset: 0, background: 'radial-gradient(ellipse at 50% 50%, transparent 48%, rgba(8,4,10,0.62) 100%)' }} />
          </div>
        ) : null}

        {isRed ? (
          <div style={{ ...A, inset: 0 }}>
            <div style={{ ...A, inset: 0, background: 'radial-gradient(circle at 52% 48%, rgba(210,36,24,0.28) 0%, rgba(70,8,8,0.28) 55%, rgba(4,2,2,0.80) 100%)' }} />
          </div>
        ) : null}

        {isBW ? (
          <div style={{ ...A, inset: 0 }}>
            <div style={{ ...A, inset: 0, background: 'radial-gradient(ellipse at 50% 50%, transparent 44%, rgba(5,5,4,0.68) 100%)' }} />
            {hash(fIdx * 9.1) > 0.72 ? (
              <div style={{
                ...A,
                top: 0, bottom: 0,
                left: `${Math.round(15 + hash(fIdx * 5.3) * 70)}%`,
                width: Math.max(1, Math.round(1.5 * s)),
                background: 'rgba(245,244,238,0.20)',
              }} />
            ) : null}
          </div>
        ) : null}

        {/* Dynamic frame-by-frame fine film grain */}
        <div style={{
          ...A,
          inset: -60,
          opacity: isBW || isNV ? 0.24 : 0.16,
          pointerEvents: 'none',
          mixBlendMode: 'overlay',
          transform: `translate(${grainShiftX}px, ${grainShiftY}px)`,
          backgroundImage: 'radial-gradient(rgba(255,255,255,0.65) 0.9px, transparent 0.9px), radial-gradient(rgba(0,0,0,0.55) 0.9px, transparent 0.9px)',
          backgroundSize: '5px 5px',
          backgroundPosition: '0 0, 2.5px 2.5px',
        }} />
      </div>
    );
  };

  // Optional 3x3 mosaic collage pop-ins on active shot (high-contrast silver-gelatin tiles matching ref 03.2-05.4s!)
  const renderCollage = () => {
    if (!shot.collage || !shot.collage.length) return null;
    const cols = 3;
    const rows = 3;
    const cellW = width / cols;
    const cellH = height / rows;
    return (
      <div style={{ ...A, inset: 0 }}>
        {shot.collage.map((tile, idx) => {
          if (time < tile.at) return null;
          const age = clamp((time - tile.at) / 0.14);
          const pop = 0.93 + 0.07 * expoOut(age);
          const col = tile.cell % cols;
          const row = Math.floor(tile.cell / cols);
          const m = assets && assets[tile.asset];
          return (
            <div
              key={`col-${idx}`}
              style={{
                ...A,
                left: Math.round(col * cellW),
                top: Math.round(row * cellH),
                width: Math.ceil(cellW) + 1,
                height: Math.ceil(cellH) + 1,
                overflow: 'hidden',
                background: '#08090B',
                transform: `scale(${pop.toFixed(4)})`,
                opacity: clamp(age * 4),
              }}
            >
              {m ? (
                <img
                  src={m.url}
                  style={{
                    ...A, inset: 0, width: '100%', height: '100%', objectFit: 'cover',
                    objectPosition: tile.pos || '50% 50%',
                    transform: `scale(${(tile.zoom || 1.05).toFixed(3)})`,
                    filter: eraFilter(tile.era || 'bw-16mm'),
                  }}
                />
              ) : null}
              <div style={{ ...A, inset: 0, background: 'radial-gradient(ellipse at 50% 50%, transparent 40%, rgba(0,0,0,0.52) 100%)' }} />
            </div>
          );
        })}
      </div>
    );
  };

  // Active centered bold lit-word narration line (~4.2% frame height, readable dimmed words, soft dark scrim on light footage!)
  let activeLine = null;
  for (let i = 0; i < C.lines.length; i++) {
    if (time >= C.lines[i].start && time < C.lines[i].end) {
      activeLine = C.lines[i];
      break;
    }
  }

  const renderLine = () => {
    if (!activeLine || !activeLine.words || !activeLine.words.length) return null;
    const words = activeLine.words;
    const litWindow = activeLine.litWindow || 3;
    let latestIdx = -1;
    for (let i = 0; i < words.length; i++) {
      if (time >= words[i].at) latestIdx = i;
    }
    if (latestIdx < 0) return null;

    let peelStartIdx = 0;
    if (typeof activeLine.peelAt === 'number' && time >= activeLine.peelAt) {
      const peelDur = Math.max(0.15, activeLine.end - activeLine.peelAt);
      const peelU = clamp((time - activeLine.peelAt) / peelDur);
      peelStartIdx = Math.floor(peelU * (words.length + 1));
    }

    const maxVisible = isTall ? 5 : 8;
    const windowStart = Math.max(peelStartIdx, latestIdx - maxVisible + 1);
    const visibleWords = words.slice(windowStart, latestIdx + 1);
    if (!visibleWords.length) return null;

    const fontSize = Math.round(isTall ? width * 0.064 : height * 0.045);
    // Soft dark radial halo behind text (stronger on light paper/patent shots so bold & dimmed words stay razor-clear!)
    const scrimPeak = isLightShot ? 0.68 : 0.42;
    const scrimMid = isLightShot ? 0.38 : 0.20;

    return (
      <div style={{
        ...A,
        inset: 0,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        padding: `0 ${Math.round(width * (isTall ? 0.08 : 0.10))}px`,
        pointerEvents: 'none',
        zIndex: 20,
      }}>
        {/* Soft borderless dark scrim behind captions */}
        <div style={{
          ...A,
          left: '50%',
          top: '50%',
          width: isTall ? '96%' : '82%',
          height: isTall ? Math.round(fontSize * 5.2) : Math.round(fontSize * 3.8),
          transform: 'translate(-50%, -50%)',
          background: `radial-gradient(ellipse 68% 60% at 50% 50%, rgba(0,0,0,${scrimPeak}) 0%, rgba(0,0,0,${scrimMid}) 52%, rgba(0,0,0,0) 100%)`,
        }} />
        <div style={{
          position: 'relative',
          display: 'flex',
          flexWrap: 'wrap',
          justifyContent: 'center',
          alignItems: 'baseline',
          columnGap: `${Math.round(fontSize * 0.27)}px`,
          rowGap: `${Math.round(fontSize * 0.18)}px`,
          fontFamily: `${C.font}, sans-serif`,
          fontSize,
          fontWeight: 700,
          letterSpacing: '-0.025em',
          lineHeight: 1.22,
          textAlign: 'center',
        }}>
          {visibleWords.map((w, localIdx) => {
            const globalIdx = windowStart + localIdx;
            const age = clamp((time - w.at) / 0.10);
            const isLit = globalIdx > latestIdx - litWindow;
            const opacity = easeOut(age) * (isLit ? 1.0 : 0.78);
            return (
              <span
                key={`w-${globalIdx}`}
                style={{
                  display: 'inline-block',
                  color: C.textColor,
                  opacity,
                  textShadow: isLit
                    ? '0 2px 16px rgba(0,0,0,0.94), 0 0 6px rgba(0,0,0,0.92)'
                    : '0 2px 14px rgba(0,0,0,0.88), 0 0 4px rgba(0,0,0,0.82)',
                }}
              >
                {w.text}
              </span>
            );
          })}
        </div>
      </div>
    );
  };

  // Opening crisp white slit reveal (0.0 -> openSlitDuration)
  const inSlit = C.openSlit && time < C.openSlitDuration;
  const renderSlitMask = (t) => {
    const raw = clamp(t / Math.max(0.05, C.openSlitDuration));
    const u = raw < 0.35 ? Math.pow(raw / 0.35, 2) * 0.04 : 0.04 + 0.96 * easeInOut((raw - 0.35) / 0.65);
    const halfOpen = Math.max(1.5, u * (height * 0.52));
    const topH = Math.max(0, height * 0.5 - halfOpen);
    return (
      <div style={{ ...A, inset: 0, pointerEvents: 'none', zIndex: 30 }}>
        <div style={{ ...A, left: 0, right: 0, top: 0, height: topH, background: C.paperBg }} />
        <div style={{ ...A, left: 0, right: 0, bottom: 0, height: topH, background: C.paperBg }} />
      </div>
    );
  };

  return (
    <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: '#050608' }}>
      {renderEraMedia(shot.asset, shot.era, zoom, panX, panY, shot)}
      {renderCollage()}
      {renderLine()}
      {inSlit ? (
        <MotionBlur time={time} fps={safeFps} shutter={180} samples={20} render={renderSlitMask} />
      ) : null}
    </div>
  );
}
