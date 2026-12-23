// size: 1920x1080 (adapts to 1080x1920)
// Story Launch Film — Act 1 Evolution Montage & Dock Zoom:
// Hard fast cuts of stock photos under one huge locked centred word per category (Rule 5 match cut),
// followed by a black beat, then a fast zoom-in onto a desktop dock highlighting the legacy tool icon ("And this?").
// Edit CONFIG only. Times are seconds from the start of THIS clip.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, width, height, assets }) {
  const CONFIG = {
    font: 'Plus Jakarta Sans',
    categories: [
      {
        word: 'Light',
        start: 0.0,
        end: 1.80,
        shots: [
          { asset: 'light1', at: 0.00, filter: 'contrast(1.1) saturate(1.15)' },
          { asset: 'light2', at: 0.45, filter: 'contrast(1.12) saturate(1.05)' },
          { asset: 'light3', at: 0.90, filter: 'contrast(1.15) brightness(0.95)' },
          { asset: 'light4', at: 1.35, filter: 'contrast(1.12) saturate(1.18)' },
        ],
      },
      {
        word: 'Maps',
        start: 1.80,
        end: 3.30,
        shots: [
          { asset: 'map1', at: 1.80, filter: 'grayscale(0.65) contrast(1.15)' },
          { asset: 'map2', at: 2.30, filter: 'contrast(1.08) saturate(1.1)' },
          { asset: 'map3', at: 2.80, collage: true, filter: 'contrast(1.12) saturate(1.15)' },
        ],
      },
      {
        word: 'Money',
        start: 3.30,
        end: 4.80,
        shots: [
          { asset: 'money1', at: 3.30, filter: 'grayscale(0.85) contrast(1.22)' },
          { asset: 'money2', at: 3.80, filter: 'grayscale(0.9) contrast(1.18) brightness(0.92)' },
          { asset: 'money3', at: 4.30, filter: 'contrast(1.08) brightness(0.9)' },
        ],
      },
      {
        word: 'Music',
        start: 4.80,
        end: 6.30,
        shots: [
          { asset: 'music1', at: 4.80, filter: 'contrast(1.15) brightness(0.95)' },
          { asset: 'music2', at: 5.30, filter: 'contrast(1.18) brightness(0.9)' },
          { asset: 'music3', at: 5.80, filter: 'contrast(1.15) brightness(0.95)' },
        ],
      },
      {
        word: 'Computers',
        start: 6.30,
        end: 8.30,
        shots: [
          { asset: 'comp1', at: 6.30, filter: 'grayscale(0.6) contrast(1.2)' },
          { asset: 'comp2', at: 6.80, filter: 'contrast(1.18) saturate(0.8)' },
          { asset: 'comp3', at: 7.30, filter: 'contrast(1.1) brightness(0.96)' },
          { asset: 'comp4', at: 7.80, hideWord: true, filter: 'contrast(1.08) brightness(0.96)' },
        ],
      },
    ],
    blackBeatStart: 8.30,
    dockStart: 8.80,
    dockZoomDur: 0.42,
    dockBadge: '7',
    legacyAppAccent: '#3b82f6',
  };

  const C = CONFIG;
  const A = { position: 'absolute' };
  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const easeOut = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const expoOut = (x) => (clamp(x) >= 1 ? 1 : 1 - Math.pow(2, -10 * clamp(x)));
  const s = Math.min(width / 1920, height / 1080);
  const isTall = height > width;

  // Phase 1: Hard-cut montage under locked giant word
  if (time < C.blackBeatStart) {
    let cat = C.categories[C.categories.length - 1];
    for (let i = 0; i < C.categories.length; i++) {
      if (time >= C.categories[i].start && time < C.categories[i].end) {
        cat = C.categories[i];
        break;
      }
    }
    let shotIdx = 0;
    for (let i = 0; i < cat.shots.length; i++) {
      if (time >= cat.shots[i].at) shotIdx = i;
    }
    const shot = cat.shots[shotIdx];
    const nextAt = shotIdx + 1 < cat.shots.length ? cat.shots[shotIdx + 1].at : cat.end;
    const shotU = clamp((time - shot.at) / Math.max(0.05, nextAt - shot.at));
    const punchScale = 1.07 - 0.05 * easeOut(shotU * 2.2) + 0.03 * shotU;
    const imgObj = assets && assets[shot.asset];
    const baseWordSize = isTall ? 156 : 216;
    const wordSize = Math.round(Math.min(baseWordSize, (isTall ? 920 : 1620) / Math.max(5, cat.word.length * 0.62)) * s);

    return (
      <div style={{ ...A, inset: 0, width, height, background: '#000001', overflow: 'hidden' }}>
        {shot.collage ? (
          // Staggered tiled map cards on black (matching reference Maps beat 3)
          <div style={{ ...A, inset: 0, background: '#000001' }}>
            {[
              { asset: 'map1', x: 0.10, y: 0.24, w: 0.27, rot: -5, delay: 0.0 },
              { asset: 'map2', x: 0.34, y: 0.20, w: 0.28, rot: 4, delay: 0.08 },
              { asset: 'map3', x: 0.59, y: 0.22, w: 0.29, rot: -3, delay: 0.16 },
            ].map((card, ci) => {
              const cu = clamp((time - (shot.at + card.delay)) / 0.14);
              const ce = easeOut(cu);
              const ca = assets && assets[card.asset];
              return (
                <div
                  key={ci}
                  style={{
                    ...A,
                    left: width * card.x,
                    top: height * card.y,
                    width: width * card.w,
                    height: height * 0.52,
                    opacity: ce,
                    transform: `rotate(${card.rot}deg) scale(${0.86 + 0.14 * ce})`,
                    boxShadow: '0 22px 60px rgba(0,0,0,0.65)',
                    overflow: 'hidden',
                    borderRadius: 6 * s,
                    background: '#1c1d21',
                  }}
                >
                  {ca ? <img src={ca.url} style={{ width: '100%', height: '100%', objectFit: 'cover' }} /> : null}
                </div>
              );
            })}
          </div>
        ) : imgObj ? (
          <img
            src={imgObj.url}
            style={{
              ...A,
              inset: 0,
              width,
              height,
              objectFit: 'cover',
              transform: `scale(${punchScale})`,
              filter: `${shot.filter || ''}`,
            }}
          />
        ) : (
          <div style={{ ...A, inset: 0, background: 'linear-gradient(135deg, #1b1e28, #0b0c10)' }} />
        )}

        {/* Subtle radial readability scrim behind center word */}
        {!shot.hideWord ? (
          <div style={{
            ...A,
            inset: 0,
            background: 'radial-gradient(ellipse 55% 42% at 50% 50%, rgba(0,0,0,0.42) 0%, rgba(0,0,0,0.08) 70%, rgba(0,0,0,0.28) 100%)',
          }} />
        ) : null}

        {/* Locked dead-center category word (Rule 5: word stays put while photos cut) */}
        {!shot.hideWord ? (
          <div style={{
            ...A,
            inset: 0,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
          }}>
            <div style={{
              fontFamily: `${C.font}, Inter, sans-serif`,
              fontSize: wordSize,
              fontWeight: 700,
              letterSpacing: '-0.035em',
              color: '#ffffff',
              textShadow: `0 ${6 * s}px ${32 * s}px rgba(0,0,0,0.52)`,
            }}>
              {cat.word}
            </div>
          </div>
        ) : null}
      </div>
    );
  }

  // Phase 2: Black beat
  if (time < C.dockStart) {
    return <div style={{ ...A, inset: 0, width, height, background: '#000001' }} />;
  }

  // Phase 3: Fast zoom onto macOS-style dock highlighting the invented legacy editor icon ("And this?")
  const renderDock = (t) => {
    const dt = Math.max(0, t - C.dockStart);
    const zU = expoOut(dt / C.dockZoomDur);
    const drift = 1 + 0.035 * clamp((dt - C.dockZoomDur) / 1.5);
    const zoom = (1.0 + 1.85 * zU) * drift;
    const shiftY = -height * 0.25 * zU;

    const iconSize = Math.round(92 * s);
    const gap = Math.round(24 * s);
    const icons = [
      { id: 'browser', bg: 'linear-gradient(180deg, #38bdf8, #1d4ed8)', glyph: 'compass' },
      { id: 'notes', bg: 'linear-gradient(180deg, #facc15, #eab308)', glyph: 'doc' },
      { id: 'legacy', bg: `linear-gradient(180deg, #60a5fa, ${C.legacyAppAccent}, #1d4ed8)`, glyph: 'film', badge: C.dockBadge, hero: true },
      { id: 'files', bg: 'linear-gradient(180deg, #4ade80, #16a34a)', glyph: 'folder' },
      { id: 'prefs', bg: 'linear-gradient(180deg, #e5e7eb, #9ca3af)', glyph: 'sliders' },
    ];

    return (
      <div style={{
        ...A,
        inset: 0,
        width,
        height,
        background: '#080510',
        overflow: 'hidden',
      }}>
        <div style={{
          ...A,
          inset: 0,
          transformOrigin: '50% 82%',
          transform: `translateY(${shiftY}px) scale(${zoom})`,
        }}>
          {/* Stylized dark neon-magenta architectural desktop wallpaper (matches reference) */}
          <div style={{
            ...A,
            inset: 0,
            background: 'radial-gradient(ellipse 80% 60% at 50% 35%, #5b1168 0%, #1d0626 52%, #07020c 100%)',
          }} />
          <div style={{
            ...A,
            left: width * 0.14,
            top: height * 0.10,
            width: width * 0.72,
            height: height * 0.64,
            border: `${3 * s}px solid rgba(232,121,249,0.38)`,
            boxShadow: `0 0 ${40 * s}px rgba(192,38,211,0.35), inset 0 0 ${32 * s}px rgba(192,38,211,0.22)`,
            display: 'grid',
            gridTemplateColumns: '1fr 1fr 1fr',
            gap: `${18 * s}px`,
            padding: `${18 * s}px`,
          }}>
            {[0, 1, 2, 3, 4, 5].map((cell) => (
              <div key={cell} style={{
                borderRadius: 6 * s,
                border: `${2 * s}px solid rgba(217,70,239,0.28)`,
                background: 'linear-gradient(180deg, rgba(162,28,175,0.18), rgba(20,4,32,0.72))',
              }} />
            ))}
          </div>

          {/* Translucent glass dock */}
          <div style={{
            ...A,
            left: '50%',
            bottom: height * 0.13,
            transform: 'translateX(-50%)',
            display: 'flex',
            alignItems: 'center',
            gap,
            padding: `${18 * s}px ${28 * s}px`,
            borderRadius: 30 * s,
            background: 'rgba(255,255,255,0.22)',
            border: `${1.5 * s}px solid rgba(255,255,255,0.34)`,
            boxShadow: `0 ${20 * s}px ${50 * s}px rgba(0,0,0,0.55)`,
          }}>
            {icons.map((ic) => (
              <div key={ic.id} style={{
                position: 'relative',
                width: iconSize,
                height: iconSize,
                borderRadius: Math.round(22 * s),
                background: ic.bg,
                boxShadow: ic.hero
                  ? `0 ${8 * s}px ${28 * s}px rgba(59,130,246,0.6), inset 0 ${2 * s}px ${3 * s}px rgba(255,255,255,0.45)`
                  : `0 ${6 * s}px ${16 * s}px rgba(0,0,0,0.4), inset 0 ${2 * s}px ${2 * s}px rgba(255,255,255,0.35)`,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
              }}>
                {/* Crisp neutral geometric SVG glyph (zero third-party logos) */}
                <svg width={iconSize * 0.56} height={iconSize * 0.56} viewBox="0 0 40 40">
                  {ic.glyph === 'film' ? (
                    <g fill="none" stroke="#ffffff" strokeWidth="2.8" strokeLinejoin="round">
                      <rect x="5" y="9" width="30" height="22" rx="4" fill="rgba(255,255,255,0.16)" />
                      <line x1="5" y1="15" x2="35" y2="15" />
                      <line x1="12" y1="9" x2="10" y2="15" />
                      <line x1="20" y1="9" x2="18" y2="15" />
                      <line x1="28" y1="9" x2="26" y2="15" />
                      <polygon points="17,19 26,23 17,27" fill="#ffffff" stroke="none" />
                    </g>
                  ) : ic.glyph === 'compass' ? (
                    <g fill="none" stroke="#ffffff" strokeWidth="2.6">
                      <circle cx="20" cy="20" r="13" />
                      <polygon points="20,10 24,20 20,30 16,20" fill="#ffffff" stroke="none" />
                    </g>
                  ) : ic.glyph === 'doc' ? (
                    <g fill="none" stroke="#1e293b" strokeWidth="2.6" strokeLinecap="round">
                      <rect x="8" y="6" width="24" height="28" rx="3" fill="#ffffff" stroke="none" />
                      <line x1="13" y1="14" x2="27" y2="14" />
                      <line x1="13" y1="20" x2="27" y2="20" />
                      <line x1="13" y1="26" x2="22" y2="26" />
                    </g>
                  ) : ic.glyph === 'folder' ? (
                    <path d="M6 12a3 3 0 0 1 3-3h7l3 3h12a3 3 0 0 1 3 3v14a3 3 0 0 1-3 3H9a3 3 0 0 1-3-3z" fill="#ffffff" />
                  ) : (
                    <g fill="none" stroke="#1f2937" strokeWidth="2.8" strokeLinecap="round">
                      <line x1="8" y1="13" x2="32" y2="13" />
                      <circle cx="15" cy="13" r="3.5" fill="#ffffff" />
                      <line x1="8" y1="27" x2="32" y2="27" />
                      <circle cx="26" cy="27" r="3.5" fill="#ffffff" />
                    </g>
                  )}
                </svg>
                {ic.badge ? (
                  <div style={{
                    ...A,
                    right: -8 * s,
                    top: -8 * s,
                    minWidth: 30 * s,
                    height: 30 * s,
                    borderRadius: 15 * s,
                    background: '#ef4444',
                    color: '#ffffff',
                    fontFamily: 'Inter, sans-serif',
                    fontSize: 17 * s,
                    fontWeight: 700,
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'center',
                    boxShadow: '0 4px 10px rgba(0,0,0,0.45)',
                  }}>
                    {ic.badge}
                  </div>
                ) : null}
              </div>
            ))}
          </div>
        </div>
      </div>
    );
  };

  const inFastZoom = time >= C.dockStart && time < C.dockStart + C.dockZoomDur + 0.04;
  return (
    <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: '#000001' }}>
      {inFastZoom ? <MotionBlur time={time} fps={60} samples={10} render={renderDock} /> : renderDock(time)}
    </div>
  );
}
