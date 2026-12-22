// size: 1920x1280 (responsive to 16:9 and 9:16)
// Dark Orbit — Scene 7: Four round tokens tilt into dramatic 3D heavy display type whose trailing
// letters are replaced by cycling tokens before snapping cleanly to bold white letters on the beat.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, fps, width, height }) {
const CONFIG = {
  accent: '#1CF572',
  fontDisplay: 'Inter',
  prefix: 'CUT',
  replacedLetters: 'IT.',
  textColor: '#FFFFFF',
  tiltStart: 0.08,
  snapToLettersAt: 0.35,
  tokens: [
    { bg: '#E63B3B', fg: '#FFFFFF', icon: 'cut' },
    { bg: '#F4F5F7', fg: '#111216', icon: 'caption' },
    { bg: '#2B6BFF', fg: '#FFFFFF', icon: 'colour' },
    { bg: 'accent', fg: '#FFFFFF', icon: 'music' },
  ],
};

const C = CONFIG;
const A = { position: 'absolute' };
const tokBgOf = (tk) => (tk.bg === 'accent' ? C.accent : tk.bg);
const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -9 * x));
const easeOutBack = (x) => {
  const c1 = 1.25;
  const c3 = c1 + 1;
  return 1 + c3 * Math.pow(x - 1, 3) + c1 * Math.pow(x - 1, 2);
};

const renderIcon = (kind, color, sz) => {
  const st = { strokeWidth: 2.7, strokeLinecap: 'round', strokeLinejoin: 'round' };
  if (kind === 'cut') {
    return (
      <svg width={sz} height={sz} viewBox="0 0 24 24" fill="none">
        <circle cx="6.5" cy="7" r="2.6" stroke={color} style={st} />
        <circle cx="6.5" cy="17" r="2.6" stroke={color} style={st} />
        <path d="M9 8.5L20 17.5M9 15.5L20 6.5" stroke={color} style={st} />
      </svg>
    );
  }
  if (kind === 'music') {
    return (
      <svg width={sz} height={sz} viewBox="0 0 24 24" fill="none">
        <path d="M9 18V6.5L19 4.5V16" stroke={color} style={st} />
        <circle cx="6.5" cy="18" r="2.5" stroke={color} style={st} />
        <circle cx="16.5" cy="16" r="2.5" stroke={color} style={st} />
      </svg>
    );
  }
  if (kind === 'caption') {
    return (
      <svg width={sz} height={sz} viewBox="0 0 24 24" fill="none">
        <rect x="3" y="5" width="18" height="14" rx="3.5" stroke={color} style={st} />
        <path d="M7.5 11H12.5M7.5 14.5H16.5M15 11H16.5" stroke={color} style={st} />
      </svg>
    );
  }
  return (
    <svg width={sz} height={sz} viewBox="0 0 24 24" fill="none">
      <circle cx="12" cy="12" r="8" stroke={color} style={st} />
      <circle cx="12" cy="8.5" r="1.5" fill={color} />
      <circle cx="8.8" cy="13.8" r="1.5" fill={color} />
      <circle cx="15.2" cy="13.8" r="1.5" fill={color} />
    </svg>
  );
};

const base = Math.min(width, height);
const isPortrait = height > width;
const scale = (base / 1280) * (isPortrait ? 0.92 : 1.44);

const renderScene = (t) => {
  const cx = width * 0.5;
  const cy = height * 0.5;

  if (t < C.tiltStart) {
    const popU = clamp(t / C.tiltStart);
    return (
      <div style={{ ...A, inset: 0, background: '#000000', overflow: 'hidden' }}>
        <div
          style={{
            ...A,
            left: cx,
            top: cy,
            transform: `translate(-50%, -50%) scale(${0.92 + 0.08 * easeOutExpo(popU)})`,
            display: 'flex',
            gap: 18 * scale,
          }}
        >
          {C.tokens.map((tk, i) => (
            <div
              key={`row-${i}`}
              style={{
                width: 78 * scale,
                height: 78 * scale,
                borderRadius: '50%',
                background: `radial-gradient(circle at 30% 25%, rgba(255,255,255,0.28), rgba(255,255,255,0) 52%), ${tokBgOf(tk)}`,
                border: `${2 * scale}px solid rgba(255,255,255,0.25)`,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
              }}
            >
              {renderIcon(tk.icon, tk.fg, 36 * scale)}
            </div>
          ))}
        </div>
      </div>
    );
  }

  const tiltU = clamp((t - C.tiltStart) / 0.22);
  const tiltE = easeOutExpo(tiltU);
  const holdU = clamp((t - C.snapToLettersAt) / 0.70);
  const lettersSnapped = t >= C.snapToLettersAt;
  const snapPop = lettersSnapped ? easeOutBack(clamp((t - C.snapToLettersAt) / 0.14)) : 1;

  const rotX = 28 - 2 * holdU;
  const rotZ = -30 + 1.5 * holdU;
  const stageScale = (0.84 + 0.16 * tiltE) * (1 + 0.04 * holdU);
  const totalChars = Math.max(1, String(C.prefix || '').length + String(C.replacedLetters || '').length);
  const fitFactor = totalChars > 6 ? Math.max(0.36, 6 / totalChars) : 1;
  const fontSize = 228 * scale * fitFactor;
  const slotSize = 152 * scale * fitFactor;

  const cycleStep = Math.floor(Math.max(0, t - C.tiltStart) / 0.075);
  const slotA = C.tokens[cycleStep % C.tokens.length];
  const slotB = C.tokens[(cycleStep + 2) % C.tokens.length];

  return (
    <div style={{ ...A, inset: 0, background: '#000000', overflow: 'hidden' }}>
      <div
        style={{
          ...A,
          left: cx,
          top: cy,
          transform: `translate(-50%, -50%) perspective(${1000 * scale}px) scale(${stageScale}) rotateX(${rotX}deg) rotateZ(${rotZ}deg) skewX(-10deg)`,
          display: 'flex',
          alignItems: 'center',
          gap: 16 * scale * fitFactor,
          whiteSpace: 'nowrap',
        }}
      >
        <span
          style={{
            fontFamily: `${C.fontDisplay}, Inter, sans-serif`,
            fontWeight: 900,
            fontSize,
            lineHeight: 0.9,
            letterSpacing: '-0.05em',
            color: C.textColor,
            textShadow: `0 ${6 * scale}px ${16 * scale}px rgba(255,255,255,0.06)`,
          }}
        >
          {C.prefix}
        </span>

        {!lettersSnapped ? (
          <div style={{ display: 'inline-flex', alignItems: 'center', gap: 14 * scale * fitFactor, marginLeft: 4 * scale * fitFactor }}>
            {[slotA, slotB].map((tk, i) => {
              const tbg = tokBgOf(tk);
              return (
              <div
                key={`sl-${i}`}
                style={{
                  width: slotSize,
                  height: slotSize,
                  borderRadius: '50%',
                  background: `radial-gradient(circle at 30% 25%, rgba(255,255,255,0.32), rgba(255,255,255,0) 52%), ${tbg}`,
                  border: `${2.8 * scale}px solid rgba(255,255,255,0.28)`,
                  boxShadow: `0 0 ${12 * scale}px ${tbg}26`,
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'center',
                  transform: `rotate(${(t - C.tiltStart) * (i === 0 ? 180 : -220)}deg)`,
                }}
              >
                {renderIcon(tk.icon, tk.fg, slotSize * 0.49)}
              </div>
              );
            })}
          </div>
        ) : (
          <span
            style={{
              fontFamily: `${C.fontDisplay}, Inter, sans-serif`,
              fontWeight: 900,
              fontSize,
              lineHeight: 0.9,
              letterSpacing: '-0.05em',
              color: C.textColor,
              transform: `scale(${0.92 + 0.08 * snapPop})`,
              display: 'inline-block',
              textShadow: `0 ${6 * scale}px ${16 * scale}px rgba(255,255,255,0.07)`,
            }}
          >
            {C.replacedLetters}
          </span>
        )}
      </div>
    </div>
  );
};

const useBlur = time >= C.tiltStart && time <= C.snapToLettersAt + 0.06;
return (
  <div style={{ ...A, left: 0, top: 0, width, height, overflow: 'hidden', background: '#000000' }}>
    {useBlur ? (
      <MotionBlur time={time} fps={fps || 60} samples={8} shutter={180} render={renderScene} />
    ) : (
      renderScene(time)
    )}
  </div>
);
}
