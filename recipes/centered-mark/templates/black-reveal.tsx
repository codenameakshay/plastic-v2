// size: 1920x1080 or 1080x1920
// Centered mark: final blackout reveal.
// Modes:
// - 'hold': pure black with the white mark alone held rock-solid at exact center for the full beat.
// - 'write-out': mark holds alone at exact center for holdDuration, then glides left while the brand name writes out letter-by-letter from the mark.
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height }) {
const CONFIG = {
  mode: 'write-out', // 'hold' | 'write-out'
  bg: '#0a0b10',
  markFill: '#ffffff',
  textColor: '#ffffff',
  markPath: 'M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z',
  name: 'plastic',
  font: 'Plus Jakarta Sans',
  holdDuration: 0.267, // seconds the mark holds alone at exact center before writing out
  writeDuration: 0.30, // seconds for the mark glide + letter-by-letter name reveal
  duration: 1.133,
};

const C = CONFIG;
const A = { position: 'absolute' };
const cx = width / 2;
const cy = height / 2;
const unit = Math.min(width, height);
const markSize = Math.round((unit * 0.118) / 2) * 2;
const baseFontSize = Math.round(unit * 0.088);
const gap = Math.round(markSize * 0.22);

// Scale font down cleanly for long names so [mark] [name] never clips on 16:9 or 9:16
const charFactor = C.name && C.name === C.name.toUpperCase() ? 0.68 : 0.56;
const maxTextW = Math.max(markSize * 1.2, width * 0.84 - markSize - gap);
const rawWordW = Math.max(1, C.name.length) * baseFontSize * charFactor;
const fontSize = rawWordW > maxTextW
  ? Math.max(24, Math.round(baseFontSize * (maxTextW / rawWordW)))
  : baseFontSize;
const estWordW = Math.round(C.name.length * fontSize * charFactor);
const targetShiftX = Math.min(
  Math.round((estWordW + gap) / 2),
  Math.round(cx - markSize / 2 - width * 0.06),
);

const rawU = C.mode === 'write-out'
  ? Math.max(0, Math.min(1, (time - C.holdDuration) / Math.max(0.05, C.writeDuration)))
  : 0;
const easeOut = 1 - Math.pow(1 - rawU, 3);

const shiftX = C.mode === 'write-out' ? targetShiftX * easeOut : 0;
const markLeft = cx - markSize / 2 - shiftX;
const visibleCount = C.mode === 'write-out' && rawU > 0.02
  ? Math.min(C.name.length, Math.max(1, Math.ceil(rawU * C.name.length)))
  : 0;
const shownName = C.name.slice(0, visibleCount);

const renderMark = (size, fill) => (
  <svg width={size} height={size} viewBox="0 0 100 100" style={{ display: 'block' }}>
    <path d={C.markPath} fill={fill} fillRule="evenodd" />
  </svg>
);

return (
  <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: C.bg, fontFamily: `${C.font}, Inter, sans-serif` }}>
    {/* Exact pixel-centered mark (holds at exact cx, cy for holdDuration; stays at exact cx, cy in 'hold' mode) */}
    <div style={{
      ...A,
      left: markLeft,
      top: cy - markSize / 2,
      width: markSize,
      height: markSize,
      zIndex: 10,
    }}>
      {renderMark(markSize, C.markFill)}
    </div>

    {C.mode === 'write-out' && shownName.length > 0 ? (
      <div style={{
        ...A,
        left: markLeft + markSize + gap,
        top: cy - fontSize * 0.62,
        height: fontSize * 1.24,
        display: 'flex',
        alignItems: 'center',
        color: C.textColor,
        fontSize,
        fontWeight: 800,
        letterSpacing: '-0.035em',
        whiteSpace: 'nowrap',
      }}>
        <span>{shownName}</span>
        {rawU < 0.98 ? (
          <span style={{
            display: 'inline-block',
            width: Math.max(3, Math.round(fontSize * 0.045)),
            height: Math.round(fontSize * 0.88),
            background: C.textColor,
            marginLeft: Math.round(fontSize * 0.06),
            opacity: 0.85,
          }} />
        ) : null}
      </div>
    ) : null}
  </div>
);
}
