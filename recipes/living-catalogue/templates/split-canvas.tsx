// size: 1920x1080 or 1080x1920
// Living Catalogue — Scene 02: 50/50 split colour field with centered inverted split card and continuous line draw.
// Arrives from the right carrying S01's leftward momentum, draws a continuous deep-accent line across the seam,
// and exits via a deep-accent vertical shutter wipe on the right.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, width, height, fps = 24 }) {
  const CONFIG = {
    font: 'DM Sans',
    palette: {
      primary: '#183B7A',
      paper: '#F4F3EF',
      deep: '#B84426',
      warm: '#E8B030',
    },
    leftWords: [
      { text: 'strip', at: 0.22 },
      { text: 'worn', at: 0.54 },
      { text: 'lacquer', at: 0.78 },
    ],
    rightWords: [
      { text: 'tighten', at: 1.40 },
      { text: 'loose', at: 1.78 },
      { text: 'joints', at: 2.04 },
    ],
    enterDur: 0.28,
    lineStart: 0.08,
    lineEnd: 1.45,
    exitStart: 2.34,
    exitEnd: 2.542,
    duration: 2.542,
  };

  const C = CONFIG;
  const P = C.palette;
  const isTall = height > width;
  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const easeInOutCubic = (x) => {
    const t = clamp(x);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };
  const easeInCubic = (x) => {
    const t = clamp(x);
    return t * t * t;
  };

  const fontSize = isTall ? Math.round(width * 0.052) : Math.round(height * 0.040);
  const cardW = isTall ? Math.round(width * 0.36) : Math.round(width * 0.155);
  const cardH = isTall ? Math.round(height * 0.28) : Math.round(height * 0.46);

  const isFast = time <= C.enterDur + 0.04 || time >= C.exitStart - 0.04;

  const renderFrame = (t) => {
    const enterP = easeOutCubic(clamp(t / Math.max(0.08, C.enterDur)));
    const exitP = easeInCubic(clamp((t - C.exitStart) / Math.max(0.08, C.exitEnd - C.exitStart)));
    const seamX = width * (0.88 - 0.38 * enterP) - width * 0.12 * exitP;
    const cardLeft = seamX - cardW / 2;
    const cardTop = height / 2 - cardH / 2;

    const drawP = easeInOutCubic(clamp((t - C.lineStart) / Math.max(0.2, C.lineEnd - C.lineStart)));
    const pathLen = 420;
    const dashOffset = pathLen * (1 - drawP);
    const gentleSway = Math.sin(t * 1.8) * 1.4;
    const shutterW = width * 0.32 * exitP;

    return (
      <div style={{ position: 'relative', width, height, overflow: 'hidden', background: P.primary }}>
        {/* Right half: chalk paper */}
        <div
          style={{
            position: 'absolute',
            top: 0,
            left: seamX,
            width: Math.max(0, width - seamX + 4),
            height,
            background: P.paper,
          }}
        />

        {/* Centered inverted split card */}
        <div
          style={{
            position: 'absolute',
            left: cardLeft,
            top: cardTop,
            width: cardW,
            height: cardH,
            overflow: 'hidden',
            boxShadow: '0 14px 36px rgba(0,0,0,0.10)',
          }}
        >
          <div style={{ position: 'absolute', top: 0, left: 0, width: cardW / 2, height: cardH, background: P.paper }} />
          <div style={{ position: 'absolute', top: 0, left: cardW / 2, width: cardW / 2 + 1, height: cardH, background: P.primary }} />

          <svg
            width={cardW}
            height={cardH}
            viewBox="0 0 160 280"
            style={{ position: 'absolute', inset: 0, transform: `rotate(${gentleSway}deg)`, transformOrigin: '50% 60%' }}
          >
            <path
              d="M 52 280 C 60 232, 92 212, 114 198 C 136 184, 136 154, 108 152 C 78 150, 62 184, 72 210 C 80 230, 106 218, 92 178 C 76 132, 86 92, 112 58"
              fill="none"
              stroke={P.deep}
              strokeDasharray={pathLen}
              strokeDashoffset={dashOffset}
              style={{ strokeWidth: 3.8, strokeLinecap: 'round', strokeLinejoin: 'round' }}
            />
            {drawP > 0.72 ? (
              <circle
                cx={112}
                cy={46}
                r={4.5 * easeOutCubic((drawP - 0.72) / 0.28)}
                fill={P.warm}
              />
            ) : null}
          </svg>
        </div>

        {/* Left phrase on primary field */}
        <div
          style={{
            position: 'absolute',
            left: isTall ? width * 0.04 : width * 0.06,
            width: Math.max(80, cardLeft - (isTall ? width * 0.08 : width * 0.10)),
            top: isTall ? height * 0.24 : height * 0.50 - fontSize * 0.75,
            display: 'flex',
            flexWrap: 'wrap',
            alignItems: 'center',
            justifyContent: isTall ? 'center' : 'flex-end',
            gap: Math.round(fontSize * 0.32),
            paddingRight: isTall ? 0 : Math.round(width * 0.025),
          }}
        >
          {C.leftWords.map((w, i) => {
            const p = easeOutCubic(clamp((t - w.at) / 0.22));
            if (p <= 0) return null;
            return (
              <span
                key={i}
                style={{
                  color: P.paper,
                  fontFamily: `"${C.font}", Inter, sans-serif`,
                  fontWeight: 500,
                  fontSize,
                  letterSpacing: '-0.015em',
                  opacity: p,
                  transform: `translateY(${(1 - p) * 14}px)`,
                }}
              >
                {w.text}
              </span>
            );
          })}
        </div>

        {/* Right phrase on paper field */}
        <div
          style={{
            position: 'absolute',
            left: isTall ? width * 0.50 + width * 0.03 : cardLeft + cardW + width * 0.03,
            width: isTall ? width * 0.43 : Math.max(80, width - (cardLeft + cardW) - width * 0.08),
            top: isTall ? height * 0.72 : height * 0.50 - fontSize * 0.75,
            display: 'flex',
            flexWrap: 'wrap',
            alignItems: 'center',
            justifyContent: isTall ? 'center' : 'flex-start',
            gap: Math.round(fontSize * 0.32),
          }}
        >
          {C.rightWords.map((w, i) => {
            const p = easeOutCubic(clamp((t - w.at) / 0.22));
            if (p <= 0) return null;
            return (
              <span
                key={i}
                style={{
                  color: P.primary,
                  fontFamily: `"${C.font}", Inter, sans-serif`,
                  fontWeight: 500,
                  fontSize,
                  letterSpacing: '-0.015em',
                  opacity: p,
                  transform: `translateY(${(1 - p) * 14}px)`,
                }}
              >
                {w.text}
              </span>
            );
          })}
        </div>

        {/* Deep-accent right shutter wipe into Scene 03 */}
        {shutterW > 0 ? (
          <div
            style={{
              position: 'absolute',
              top: 0,
              right: 0,
              width: shutterW,
              height,
              background: P.deep,
            }}
          />
        ) : null}
      </div>
    );
  };

  return (
    <div style={{ position: 'relative', width, height, overflow: 'hidden', background: P.primary }}>
      <MotionBlur
        time={time}
        fps={fps || 24}
        shutter={isFast ? 180 : 0}
        samples={isFast ? 16 : 1}
        render={renderFrame}
      />
    </div>
  );
}
