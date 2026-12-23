// size: 1920x1080 or 1080x1920
// Centered mark: vertical rolling list or notification stack with the mark pinned pixel-exact at center.
// Modes: plain-list, notification-stack.
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height }) {
const CONFIG = {
  mode: 'plain-list', // 'plain-list' | 'notification-stack'
  bg: '', // optional override; defaults to accent in plain-list, #0a0b10 in notification-stack
  ink: '#ffffff',
  muted: '#cbd5e1', // secondary subtitle color in notification-stack
  accent: '#0F52C7',
  markFill: '#ffffff',
  markPath: 'M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z',
  itemsAbove: ['Import', 'Cut', 'Grade', 'Captions'],
  itemsBelow: ['Shaders', 'Audio', 'Render', 'Export'],
  notifications: [
    { title: 'Jump cuts', sub: 'Removed 14 dead-air pauses' },
    { title: 'Color match', sub: 'Matched grade across 8 clips' },
    { title: 'Render queue', sub: '60 fps Metal export active' },
    { title: 'Captions sync', sub: 'Word timings aligned cleanly' },
    { title: 'Final export', sub: 'Master ready at -14 LUFS' },
  ],
  font: 'Plus Jakarta Sans',
  fontScale: 0.064, // word height share of min(width, height)
  lineStepScale: 0.094, // row spacing share of min(width, height)
  minOpacity: 0.62, // keeps outermost rows crisp and readable
  scrollPx: 36,
  duration: 0.45,
};

const C = CONFIG;
const A = { position: 'absolute' };
const cx = width / 2;
const cy = height / 2;
const unit = Math.min(width, height);
const markSize = Math.round((unit * 0.118) / 2) * 2;
const dur = Math.max(0.05, C.duration);
const u = Math.max(0, Math.min(1, time / dur));
const easeOut = 1 - Math.pow(1 - u, 3);
const driftY = (1 - easeOut) * C.scrollPx;

const renderMark = (size, fill) => (
  <svg width={size} height={size} viewBox="0 0 100 100" style={{ display: 'block' }}>
    <path d={C.markPath} fill={fill} fillRule="evenodd" />
  </svg>
);

const lineStep = Math.round(unit * (C.lineStepScale || 0.094));
const allWords = [...(C.itemsAbove || []), ...(C.itemsBelow || [])];
const maxLen = allWords.reduce((m, w) => Math.max(m, String(w || '').length), 1);
const availListW = Math.max(120, width - (cx - markSize * 0.46) - width * 0.04);
const rawFontSize = Math.round(unit * (C.fontScale || 0.064));
const fontSize = maxLen * rawFontSize * 0.60 > availListW
  ? Math.max(22, Math.round(availListW / (maxLen * 0.60)))
  : rawFontSize;
const minOp = typeof C.minOpacity === 'number' ? C.minOpacity : 0.62;
const rowStep = Math.round(unit * 0.185);
const rootBg = C.bg || (C.mode === 'notification-stack' ? '#0a0b10' : C.accent);

return (
  <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: rootBg, fontFamily: `${C.font}, Inter, sans-serif` }}>
    {C.mode === 'plain-list' ? (
      <div style={{ ...A, inset: 0 }}>
        {C.itemsAbove.map((word, idx) => {
          const dist = C.itemsAbove.length - idx;
          const y = cy - markSize * 0.56 - dist * lineStep + driftY;
          const op = Math.max(minOp, 1 - (dist - 1) * 0.12);
          return (
            <div key={`ab-${idx}`} style={{
              ...A, left: cx - markSize * 0.46, top: y - fontSize * 0.56,
              color: C.ink,
              opacity: op,
              fontSize,
              fontWeight: dist === 1 ? 700 : 600,
              letterSpacing: '-0.025em',
              whiteSpace: 'nowrap',
            }}>{word}</div>
          );
        })}
        {C.itemsBelow.map((word, idx) => {
          const dist = idx + 1;
          const y = cy + markSize * 0.56 + dist * lineStep + driftY;
          const op = Math.max(minOp, 1 - (dist - 1) * 0.12);
          return (
            <div key={`bl-${idx}`} style={{
              ...A, left: cx - markSize * 0.46, top: y - fontSize * 0.56,
              color: C.ink,
              opacity: op,
              fontSize,
              fontWeight: dist === 1 ? 700 : 600,
              letterSpacing: '-0.025em',
              whiteSpace: 'nowrap',
            }}>{word}</div>
          );
        })}
      </div>
    ) : null}

    {C.mode === 'notification-stack' ? (
      <div style={{ ...A, inset: 0 }}>
        {C.notifications.map((n, idx) => {
          const rel = idx - 2; // idx 2 sits dead-center on the mark
          const y = cy + rel * rowStep + (rel === 0 ? 0 : driftY * 0.6);
          const isCenter = rel === 0;
          const padL = Math.round(markSize * 1.44);
          const padR = 24;
          const cardLeft = cx - markSize * 0.68;
          const cardW = Math.min(width * 0.46, unit * 0.68, Math.max(120, width - cardLeft - padL - padR - 32));
          const cardH = Math.round(markSize * 1.24);
          return (
            <div key={`nt-${idx}`} style={{
              ...A,
              left: cardLeft,
              top: y - cardH / 2,
              width: cardW,
              height: cardH,
              borderRadius: Math.round(cardH * 0.22),
              background: isCenter ? 'rgba(255,255,255,0.08)' : 'transparent',
              border: isCenter ? '1px solid rgba(255,255,255,0.12)' : 'none',
              display: 'flex',
              alignItems: 'center',
              paddingLeft: padL,
              paddingRight: padR,
              opacity: isCenter ? 1 : Math.max(0.54, 0.88 - Math.abs(rel) * 0.16),
            }}>
              {!isCenter ? (
                <div style={{
                  ...A,
                  left: Math.round(markSize * 0.18),
                  top: (cardH - markSize * 0.72) / 2,
                  width: Math.round(markSize * 0.72),
                  height: Math.round(markSize * 0.72),
                  borderRadius: '50%',
                  background: C.accent,
                  display: 'flex', alignItems: 'center', justifyContent: 'center',
                }}>
                  {renderMark(Math.round(markSize * 0.42), '#ffffff')}
                </div>
              ) : null}
              <div style={{ display: 'flex', flexDirection: 'column', gap: 4, minWidth: 0, flex: 1 }}>
                <div style={{ color: C.ink || '#f8fafc', fontSize: Math.round(unit * 0.032), fontWeight: 700, letterSpacing: '-0.01em', whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>{n.title}</div>
                <div style={{ color: C.muted || '#cbd5e1', fontSize: Math.round(unit * 0.023), fontWeight: 400, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>{n.sub}</div>
              </div>
            </div>
          );
        })}
      </div>
    ) : null}

    {/* Exact pixel-centered mark */}
    <div style={{
      ...A,
      left: cx - markSize / 2,
      top: cy - markSize / 2,
      width: markSize,
      height: markSize,
      zIndex: 10,
    }}>
      {renderMark(markSize, C.markFill)}
    </div>
  </div>
);
}
