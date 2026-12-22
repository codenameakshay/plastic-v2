// size: 1920x1080 (adapts to 1080x1920)
// Story Launch Film — Act 1 Opening: Planet on pure black, light-ribbon wipe, then small centred thesis lines revealed word by word on voice onsets.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
// Assets (optional): planet = photo of Earth on black.

export default function Graphic({ time, width, height, assets }) {
  const CONFIG = {
    bg: '#000001',
    textColor: '#f5f5f7',
    font: 'Plus Jakarta Sans',
    planetEnd: 0.92,
    ribbonStart: 0.62,
    ribbonEnd: 0.96,
    lines: [
      {
        start: 0.80,
        end: 2.72,
        words: [
          { text: 'Everything', at: 0.83 },
          { text: 'we', at: 1.25 },
          { text: 'make', at: 1.41 },
          { text: 'evolves.', at: 1.64 },
        ],
      },
      {
        start: 2.85,
        end: 4.50,
        kineticExitAt: 4.18,
        words: [
          { text: "It's", at: 2.91 },
          { text: 'not', at: 3.18 },
          { text: 'a', at: 3.37 },
          { text: 'choice.', at: 3.47 },
        ],
      },
    ],
  };

  const C = CONFIG;
  const A = { position: 'absolute' };
  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const easeOut = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const easeInOut = (x) => {
    const t = clamp(x);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };
  const s = Math.min(width / 1920, height / 1080);
  const isTall = height > width;
  const planet = assets && assets.planet;

  // Planet phase (0 -> planetEnd)
  const pFade = time < C.ribbonStart ? 1 : 1 - easeInOut((time - C.ribbonStart) / (C.planetEnd - C.ribbonStart));
  const pScale = 0.96 + 0.14 * easeOut(time / C.planetEnd);
  const planetSize = (isTall ? width * 0.58 : height * 0.44);

  // Luminous light-ribbon sweep transitioning planet to thesis text
  const rU = clamp((time - C.ribbonStart) / (C.ribbonEnd - C.ribbonStart));
  const rAlpha = rU > 0 && rU < 1 ? Math.sin(rU * Math.PI) * 0.85 : 0;

  // Active thesis line
  let activeLine = null;
  for (let i = 0; i < C.lines.length; i++) {
    if (time >= C.lines[i].start && time < C.lines[i].end) {
      activeLine = C.lines[i];
      break;
    }
  }

  const fontSize = Math.round((isTall ? 62 : 60) * s);

  return (
    <div style={{ ...A, inset: 0, width, height, background: C.bg, overflow: 'hidden' }}>
      {/* Planet on pure black */}
      {pFade > 0.005 ? (
        <div style={{
          ...A,
          left: (width - planetSize) / 2,
          top: (height - planetSize) / 2,
          width: planetSize,
          height: planetSize,
          opacity: pFade,
          transform: `scale(${pScale})`,
          borderRadius: '50%',
          overflow: 'hidden',
          boxShadow: '0 0 90px rgba(90,150,255,0.18)',
        }}>
          {planet ? (
            <img
              src={planet.url}
              style={{
                width: '100%',
                height: '100%',
                objectFit: 'cover',
                transform: 'scale(1.18)',
                filter: 'contrast(1.12) brightness(0.96)',
              }}
            />
          ) : (
            <div style={{
              width: '100%',
              height: '100%',
              borderRadius: '50%',
              background: 'radial-gradient(circle at 38% 36%, #6fb3f2 0%, #245ca8 48%, #091326 85%, #000 100%)',
            }} />
          )}
        </div>
      ) : null}

      {/* Fluid light-ribbon wipe across center */}
      {rAlpha > 0.01 ? (
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0, opacity: rAlpha }}>
          <defs>
            <linearGradient id="rib" x1="0%" y1="0%" x2="100%" y2="0%">
              <stop offset="0%" stopColor="#ffffff" stopOpacity="0" />
              <stop offset="35%" stopColor="#e2e8ff" stopOpacity="0.95" />
              <stop offset="65%" stopColor="#ffffff" stopOpacity="0.85" />
              <stop offset="100%" stopColor="#ffffff" stopOpacity="0" />
            </linearGradient>
            <filter id="rblur"><feGaussianBlur stdDeviation={14 * s} /></filter>
          </defs>
          <path
            d={`M ${-width * 0.2 + rU * width * 0.9} ${height * 0.52} Q ${width * (0.25 + rU * 0.25)} ${height * (0.34 + 0.1 * Math.sin(rU * 4))}, ${width * (0.55 + rU * 0.35)} ${height * 0.54} T ${width * (1.1 + rU * 0.3)} ${height * 0.44}`}
            fill="none"
            stroke="url(#rib)"
            strokeWidth={34 * s}
            strokeLinecap="round"
            filter="url(#rblur)"
          />
          <path
            d={`M ${-width * 0.15 + rU * width * 0.85} ${height * 0.52} Q ${width * (0.25 + rU * 0.25)} ${height * (0.34 + 0.1 * Math.sin(rU * 4))}, ${width * (0.55 + rU * 0.35)} ${height * 0.54} T ${width * (1.1 + rU * 0.3)} ${height * 0.44}`}
            fill="none"
            stroke="#ffffff"
            strokeWidth={7 * s}
            strokeLinecap="round"
            opacity={0.75}
          />
        </svg>
      ) : null}

      {/* Centered thesis lines */}
      {activeLine ? (() => {
        const lineAge = time - activeLine.start;
        const microScale = 0.97 + 0.04 * easeOut(lineAge / (activeLine.end - activeLine.start));
        const exitU = activeLine.kineticExitAt ? clamp((time - activeLine.kineticExitAt) / (activeLine.end - activeLine.kineticExitAt)) : 0;
        return (
          <div style={{
            ...A,
            inset: 0,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            padding: `0 ${width * 0.08}px`,
          }}>
            <div style={{
              display: 'flex',
              flexWrap: 'wrap',
              justifyContent: 'center',
              gap: `${fontSize * 0.26}px`,
              fontFamily: `${C.font}, Inter, sans-serif`,
              fontSize,
              fontWeight: 500,
              letterSpacing: '-0.025em',
              color: C.textColor,
              transform: `scale(${microScale + exitU * 0.14})`,
            }}>
              {activeLine.words.map((w, idx) => {
                const wu = clamp((time - w.at) / 0.16);
                const we = easeOut(wu);
                if (wu <= 0) return null;
                // Subtle kinetic play on final beat right before montage cut (matches reference 5.0s)
                const kRot = exitU > 0 ? (idx % 2 === 0 ? -1 : 1) * (3 + idx * 2) * exitU : 0;
                const kY = exitU > 0 ? (idx === 2 ? 14 : idx === 1 ? -10 : 0) * s * exitU : (1 - we) * 10 * s;
                return (
                  <span
                    key={idx}
                    style={{
                      display: 'inline-block',
                      opacity: we,
                      transform: `translateY(${kY}px) rotate(${kRot}deg)`,
                      filter: we < 0.98 ? `blur(${(1 - we) * 4}px)` : 'none',
                    }}
                  >
                    {w.text}
                  </span>
                );
              })}
            </div>
          </div>
        );
      })() : null}
    </div>
  );
}
