// size: 1920x1080 (adapts to 1080x1920)
// Story Launch Film — Act 2 History Collage:
// Centered thesis line ("Oh, it evolved. Constantly.") on pure black while invented vintage
// software windows & history artifacts pop in around the margins with back-out easing.
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height }) {
  const CONFIG = {
    bg: '#000001',
    font: 'Plus Jakarta Sans',
    words: [
      { text: 'Oh,', at: 0.00 },
      { text: 'it', at: 0.31 },
      { text: 'evolved.', at: 0.48 },
      { text: 'Constantly.', at: 1.16 },
    ],
    cards: [
      { title: 'CutTape 1.0 (1986)', tag: 'TIMECODE 00:14:22:08', at: 0.36, x: 0.03, y: 0.05, rot: -6, theme: 'dos' },
      { title: 'LinearDeck 95', tag: '4 TRACKS · 320×240', at: 0.62, x: 0.28, y: 0.02, rot: 2, theme: 'win95' },
      { title: 'TrackPro 3.0', tag: 'DV PAL · RENDERING...', at: 0.88, x: 0.66, y: 0.04, rot: 5, theme: 'classic' },
      { title: 'StudioCut HD (2007)', tag: '24 TIMELINE LANES', at: 1.15, x: 0.04, y: 0.64, rot: 4, theme: 'grey' },
      { title: 'RenderSuite Pro', tag: 'EXPORT QUEUE: 64%', at: 1.38, x: 0.36, y: 0.68, rot: -3, theme: 'dark' },
      { title: 'EditMaster X', tag: '184 PLUG-INS LOADED', at: 1.62, x: 0.68, y: 0.62, rot: -5, theme: 'modern' },
    ],
    cardButtons: ['CUT', 'TRIM', 'FX', 'KEY', 'MIX'],
  };

  const C = CONFIG;
  const A = { position: 'absolute' };
  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const easeOut = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const backOut = (x) => {
    const t = clamp(x);
    const c1 = 1.5;
    const c3 = c1 + 1;
    return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2);
  };
  const s = Math.min(width / 1920, height / 1080);
  const isTall = height > width;
  const cardW = isTall ? width * 0.44 : width * 0.26;
  const cardH = isTall ? height * 0.16 : height * 0.27;
  const fontSize = Math.round((isTall ? 46 : 42) * s);

  return (
    <div style={{ ...A, inset: 0, width, height, background: C.bg, overflow: 'hidden' }}>
      {/* Scattered invented vintage software cards popping around the margins */}
      {C.cards.map((card, i) => {
        const u = clamp((time - card.at) / 0.28);
        if (u <= 0) return null;
        const sc = 0.72 + 0.28 * backOut(u);
        const drift = (time - card.at) * 8 * s;
        const isDark = card.theme === 'dos' || card.theme === 'dark' || card.theme === 'modern';
        const headerBg = card.theme === 'dos' ? '#15803d'
          : card.theme === 'win95' ? '#1d4ed8'
          : card.theme === 'classic' ? '#cbd5e1'
          : card.theme === 'dark' ? '#27272a'
          : card.theme === 'modern' ? '#1e293b'
          : '#94a3b8';
        const bodyBg = card.theme === 'dos' ? '#07150a'
          : isDark ? '#14151a'
          : '#ecebe4';
        const ink = card.theme === 'dos' ? '#4ade80' : isDark ? '#d4d4d8' : '#1f2937';

        const cx = isTall ? (i % 2 === 0 ? 0.04 : 0.52) : card.x;
        const cy = isTall ? (i < 3 ? 0.06 + i * 0.11 : 0.62 + (i - 3) * 0.11) : card.y;

        return (
          <div
            key={i}
            style={{
              ...A,
              left: width * cx,
              top: height * cy - drift * 0.35,
              width: cardW,
              height: cardH,
              opacity: easeOut(u),
              transform: `rotate(${card.rot}deg) scale(${sc})`,
              background: bodyBg,
              borderRadius: 6 * s,
              border: `${2 * s}px solid ${isDark ? '#3f3f46' : '#a1a1aa'}`,
              boxShadow: `0 ${20 * s}px ${50 * s}px rgba(0,0,0,0.8)`,
              overflow: 'hidden',
              fontFamily: 'JetBrains Mono, Inter, sans-serif',
            }}
          >
            {/* Window chrome bar */}
            <div style={{
              height: 30 * s,
              background: headerBg,
              color: card.theme === 'classic' ? '#111827' : '#ffffff',
              fontSize: 13 * s,
              fontWeight: 700,
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              padding: `0 ${12 * s}px`,
            }}>
              <span>{card.title}</span>
              <span style={{ opacity: 0.75 }}>— □ ×</span>
            </div>
            {/* Invented timeline/track lines inside each vintage NLE card */}
            <div style={{ padding: `${14 * s}px`, display: 'flex', flexDirection: 'column', gap: `${9 * s}px` }}>
              <div style={{ fontSize: 11 * s, color: ink, opacity: 0.8 }}>{card.tag}</div>
              {[0, 1, 2, 3].map((row) => (
                <div key={row} style={{ display: 'flex', gap: `${6 * s}px`, height: 18 * s }}>
                  <div style={{ width: '16%', background: isDark ? '#27272a' : '#d4d4d8', borderRadius: 2 * s }} />
                  <div style={{
                    width: `${28 + ((i * 17 + row * 23) % 34)}%`,
                    background: row === 0 ? '#3b82f6' : row === 1 ? '#10b981' : row === 2 ? '#f59e0b' : '#8b5cf6',
                    opacity: card.theme === 'dos' ? 0.55 : 0.85,
                    borderRadius: 2 * s,
                  }} />
                  <div style={{
                    width: `${20 + ((i * 11 + row * 19) % 24)}%`,
                    background: row % 2 === 0 ? '#6366f1' : '#ec4899',
                    opacity: card.theme === 'dos' ? 0.45 : 0.75,
                    borderRadius: 2 * s,
                  }} />
                </div>
              ))}
              {/* Tiny progress / button bar */}
              <div style={{ display: 'flex', gap: `${6 * s}px`, marginTop: `${6 * s}px` }}>
                {C.cardButtons.map((b) => (
                  <div key={b} style={{
                    fontSize: 9 * s,
                    padding: `${3 * s}px ${7 * s}px`,
                    background: isDark ? '#27272a' : '#d4d4d8',
                    color: ink,
                    borderRadius: 2 * s,
                  }}>{b}</div>
                ))}
              </div>
            </div>
          </div>
        );
      })}

      {/* Center white line */}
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
          gap: `${fontSize * 0.25}px`,
          fontFamily: `${C.font}, Inter, sans-serif`,
          fontSize,
          fontWeight: 500,
          letterSpacing: '-0.025em',
          color: '#f5f5f7',
          textShadow: '0 4px 28px rgba(0,0,0,0.9)',
        }}>
          {C.words.map((w, idx) => {
            const u = clamp((time - w.at) / 0.14);
            const e = easeOut(u);
            if (u <= 0) return null;
            return (
              <span key={idx} style={{ opacity: e, transform: `translateY(${(1 - e) * 8 * s}px)` }}>
                {w.text}
              </span>
            );
          })}
        </div>
      </div>
    </div>
  );
}
