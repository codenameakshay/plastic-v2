// size: 1920x1080 (adapts to 1080x1920)
// Story Launch Film — Act 2 Badge Counter & Gravity Icon Pile-Up:
// Starts on black with the legacy app icon as its red badge ticks rapidly (8 -> 52 -> 99+),
// then hard-cuts on the voice beat to bright sky blue (#318fdd) as dozens of tool icons rain down and pile up under gravity.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, width, height }) {
  const CONFIG = {
    font: 'Plus Jakarta Sans',
    skyCutAt: 1.95, // cut from black badge counter to blue sky raining icons
    skyHeadline: 'more buttons.',
    skyTop: '#2d91dd',
    skyBottom: '#57b0eb',
    legacyAppAccent: '#3b82f6',
    badgeTicks: [
      { at: 0.00, label: '8' },
      { at: 0.45, label: '36' },
      { at: 0.95, label: '52' },
      { at: 1.45, label: '99+' },
    ],
    iconCount: 50,
  };

  const C = CONFIG;
  const A = { position: 'absolute' };
  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const easeOut = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const s = Math.min(width / 1920, height / 1080);

  // Phase 1: Legacy icon on black with rapidly ticking red badge
  if (time < C.skyCutAt) {
    let tickIdx = 0;
    for (let i = 0; i < C.badgeTicks.length; i++) {
      if (time >= C.badgeTicks[i].at) tickIdx = i;
    }
    const tick = C.badgeTicks[tickIdx];
    const age = time - tick.at;
    const pop = 1 + 0.16 * Math.exp(-age * 16);
    const tile = Math.round(244 * s);
    const driftScale = 0.96 + 0.14 * (time / C.skyCutAt);

    return (
      <div style={{ ...A, inset: 0, width, height, background: '#000001', display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
        <div style={{
          position: 'relative',
          width: tile,
          height: tile,
          borderRadius: Math.round(38 * s),
          background: `linear-gradient(180deg, #60a5fa, ${C.legacyAppAccent}, #1d4ed8)`,
          transform: `scale(${driftScale})`,
          boxShadow: `0 ${20 * s}px ${60 * s}px rgba(59,130,246,0.35), inset 0 ${3 * s}px ${4 * s}px rgba(255,255,255,0.45)`,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
        }}>
          <svg width={tile * 0.56} height={tile * 0.56} viewBox="0 0 40 40">
            <g fill="none" stroke="#ffffff" strokeWidth="2.8" strokeLinejoin="round">
              <rect x="5" y="9" width="30" height="22" rx="4" fill="rgba(255,255,255,0.18)" />
              <line x1="5" y1="15" x2="35" y2="15" />
              <line x1="12" y1="9" x2="10" y2="15" />
              <line x1="20" y1="9" x2="18" y2="15" />
              <line x1="28" y1="9" x2="26" y2="15" />
              <polygon points="17,19 26,23 17,27" fill="#ffffff" stroke="none" />
            </g>
          </svg>
          <div style={{
            ...A,
            right: -18 * s,
            top: -18 * s,
            minWidth: 56 * s,
            height: 56 * s,
            padding: `0 ${14 * s}px`,
            borderRadius: 28 * s,
            background: '#ef4444',
            color: '#ffffff',
            fontFamily: 'Inter, sans-serif',
            fontSize: 28 * s,
            fontWeight: 700,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            transform: `scale(${pop})`,
            boxShadow: '0 8px 20px rgba(0,0,0,0.55)',
          }}>
            {tick.label}
          </div>
        </div>
      </div>
    );
  }

  // Phase 2: Bright sky blue with deterministic gravity-falling tool buttons piling up
  const hash = (n) => {
    const v = Math.sin(n * 127.1 + 311.7) * 43758.5453;
    return v - Math.floor(v);
  };

  const renderRain = (t) => {
    const rt = Math.max(0, t - C.skyCutAt);
    const tileSz = Math.round(134 * s);
    const cols = Math.max(6, Math.floor(width / (tileSz * 1.05)));
    const glyphs = ['blade', 'key', 'slider', 'gear', 'fx', 'crop', 'audio', 'export'];

    return (
      <div style={{
        ...A,
        inset: 0,
        width,
        height,
        background: `linear-gradient(180deg, ${C.skyTop} 0%, ${C.skyBottom} 100%)`,
        overflow: 'hidden',
      }}>
        {/* Centered crisp white header */}
        <div style={{
          ...A,
          top: height * 0.14,
          left: 0,
          right: 0,
          textAlign: 'center',
          fontFamily: `${C.font}, Inter, sans-serif`,
          fontSize: Math.round(54 * s),
          fontWeight: 600,
          letterSpacing: '-0.025em',
          color: '#ffffff',
          zIndex: 4,
          textShadow: `0 ${4 * s}px ${18 * s}px rgba(15,65,120,0.32)`,
          opacity: easeOut(rt / 0.22),
          transform: `translateY(${(1 - easeOut(rt / 0.22)) * 18 * s}px)`,
        }}>
          {C.skyHeadline}
        </div>

        {/* Deterministic gravity pile-up (shuffled spawn order so icons shower evenly across width and pack bottom 45%) */}
        {Array.from({ length: C.iconCount }).map((_, i) => {
          const spawnAt = hash(i * 19 + 7) * 0.58;
          const local = rt - spawnAt;
          if (local < 0) return null;

          const col = i % cols;
          const row = Math.floor(i / cols);
          const jitterX = (hash(i * 3 + 1) - 0.5) * tileSz * 0.65;
          const x = ((col + 0.5) / cols) * width - tileSz / 2 + jitterX;
          const restY = height - tileSz * (0.78 + row * 0.62) - hash(i * 5 + 2) * tileSz * 0.24;
          const startY = -tileSz * 1.3 - hash(i * 7 + 3) * 140 * s;

          // Gravity acceleration + damped bounce on landing
          const g = 5200 * s;
          const fallDist = Math.max(40, restY - startY);
          const fallTime = Math.sqrt((2 * fallDist) / g);
          let y = startY + 0.5 * g * local * local;
          if (local > fallTime) {
            const over = local - fallTime;
            const bounce = Math.abs(Math.sin(over * 14)) * Math.exp(-over * 7.5) * 38 * s;
            y = restY - bounce;
          }
          const baseRot = (hash(i * 11 + 4) - 0.5) * 44;
          const spinRot = local < fallTime ? baseRot + (fallTime - local) * 90 * (i % 2 === 0 ? 1 : -1) : baseRot;
          const glyph = glyphs[i % glyphs.length];

          return (
            <div
              key={i}
              style={{
                ...A,
                left: x,
                top: y,
                width: tileSz,
                height: tileSz,
                borderRadius: Math.round(18 * s),
                background: 'linear-gradient(180deg, #ffffff 0%, #e5eef7 100%)',
                border: `${2 * s}px solid rgba(255,255,255,0.92)`,
                boxShadow: `0 ${10 * s}px ${22 * s}px rgba(15,60,115,0.28)`,
                transform: `rotate(${spinRot}deg)`,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
              }}
            >
              <svg width={tileSz * 0.52} height={tileSz * 0.52} viewBox="0 0 36 36" fill="none" stroke="#2563eb" strokeWidth="2.6" strokeLinecap="round" strokeLinejoin="round">
                {glyph === 'blade' ? (
                  <g><line x1="6" y1="30" x2="30" y2="6" /><rect x="10" y="10" width="16" height="16" rx="2" /></g>
                ) : glyph === 'key' ? (
                  <polygon points="18,5 31,18 18,31 5,18" fill="rgba(37,99,235,0.16)" />
                ) : glyph === 'slider' ? (
                  <g><line x1="6" y1="12" x2="30" y2="12" /><circle cx="14" cy="12" r="3" fill="#fff" /><line x1="6" y1="24" x2="30" y2="24" /><circle cx="24" cy="24" r="3" fill="#fff" /></g>
                ) : glyph === 'gear' ? (
                  <g><circle cx="18" cy="18" r="7" /><circle cx="18" cy="18" r="12" strokeDasharray="4 4" /></g>
                ) : glyph === 'fx' ? (
                  <path d="M18 5 L21 15 L31 18 L21 21 L18 31 L15 21 L5 18 L15 15 Z" fill="rgba(37,99,235,0.16)" />
                ) : glyph === 'crop' ? (
                  <g><path d="M10 6 V26 H30" /><path d="M6 10 H26 V30" /></g>
                ) : glyph === 'audio' ? (
                  <g><line x1="9" y1="14" x2="9" y2="22" /><line x1="15" y1="9" x2="15" y2="27" /><line x1="21" y1="12" x2="21" y2="24" /><line x1="27" y1="7" x2="27" y2="29" /></g>
                ) : (
                  <g><path d="M18 24 V8" /><polyline points="11,15 18,8 25,15" /><path d="M8 28 H28" /></g>
                )}
              </svg>
            </div>
          );
        })}
      </div>
    );
  };

  const inFall = time >= C.skyCutAt && time < C.skyCutAt + 1.55;
  return (
    <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: C.skyTop }}>
      {inFall ? <MotionBlur time={time} fps={60} samples={8} render={renderRain} /> : renderRain(time)}
    </div>
  );
}
