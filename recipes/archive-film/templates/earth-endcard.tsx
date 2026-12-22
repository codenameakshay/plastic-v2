// size: 1920x1080 or 1080x1920
// Archive Launch Film — Orbital Earth Closing Line + Quiet End Over Curved Earth Limb and Flat Brand Mark.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
// Assets: earthFull = full orbital Earth photo; earthLimb = curved Earth horizon photo on black space.

export default function Graphic({ time, width, height, assets }) {
  const CONFIG = {
    bg: '#010102',
    accent: '#5BE0D4',
    textColor: '#FFFFFF',
    font: 'Plus Jakarta Sans',
    captionFont: 'Inter',
    brandName: 'PLASTIC',
    tagline: '', // optional clean short subtitle below brandName (never invent a web address!)
    markPath: 'M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z',
    duration: 9.5,
    limbAt: 3.8, // crossfade from full orbital Earth to curved Earth horizon limb + mark
    markInAt: 4.35, // mark fades in calmly above Earth limb
    earthDimStart: 6.5, // Earth limb dims into pure black, leaving crisp white mark alone
    earthDimEnd: 8.35,
    fadeOutStart: 9.0, // gentle final fade to black
    closingLine: {
      start: 0.25,
      end: 3.65,
      peelAt: 3.05,
      litWindow: 3,
      words: [
        { text: 'Still', at: 0.30 },
        { text: 'your', at: 0.60 },
        { text: 'film.', at: 0.88 },
        { text: 'Just', at: 1.45 },
        { text: 'no', at: 1.72 },
        { text: 'longer', at: 1.95 },
        { text: 'one', at: 2.30 },
        { text: 'cut', at: 2.52 },
        { text: 'at', at: 2.74 },
        { text: 'a', at: 2.86 },
        { text: 'time.', at: 2.98 },
      ],
    },
  };

  const C = CONFIG;
  const A = { position: 'absolute' };
  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const easeOut = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const easeInOut = (x) => {
    const t = clamp(x);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };
  const hexToRgb = (hex) => {
    const h = String(hex || '#5BE0D4').replace('#', '');
    const f = h.length === 3 ? h.split('').map((c) => c + c).join('') : h.slice(0, 6);
    const n = parseInt(f, 16) || 0;
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  const rgba = (hex, a) => {
    const [r, g, b] = hexToRgb(hex);
    return `rgba(${r},${g},${b},${a})`;
  };

  const isTall = height > width;
  const unit = Math.min(width, height);
  const s = unit / 1080;

  const earthFull = assets && assets.earthFull;
  const earthLimb = assets && assets.earthLimb;

  // Phase 1: Full orbital Earth opacity (crossfades smoothly into Phase 2 at limbAt)
  const crossU = clamp((time - (C.limbAt - 0.55)) / 0.85);
  const fullEarthAlpha = 1 - easeInOut(crossU);
  const fullScale = 1.04 + 0.08 * easeInOut(clamp(time / Math.max(1, C.limbAt)));

  // Phase 2: Curved Earth limb rising along bottom ~24% of black frame, then dimming into pure space
  const limbIn = easeInOut(clamp((time - (C.limbAt - 0.35)) / 0.75));
  const limbDim = 1 - 0.96 * easeInOut(clamp((time - C.earthDimStart) / Math.max(0.4, C.earthDimEnd - C.earthDimStart)));
  const limbAlpha = limbIn * limbDim;
  const limbDrift = easeInOut(clamp((time - C.limbAt) / Math.max(1, C.duration - C.limbAt)));

  // Mark + Wordmark fade in cleanly above Earth limb
  const markAlpha = easeOut(clamp((time - C.markInAt) / 0.90));
  const markScale = 0.97 + 0.03 * easeOut(clamp((time - C.markInAt) / 1.1));
  const masterFadeOut = 1 - easeInOut(clamp((time - C.fadeOutStart) / Math.max(0.15, C.duration - C.fadeOutStart)));

  // Auto-size wordmark cleanly for 3-letter to 14-letter brand names (works on 16:9 and 9:16!)
  const nameStr = String(C.brandName || '').trim();
  const nameLen = Math.max(1, nameStr.length);
  const baseWordSize = isTall ? width * 0.092 : height * 0.096;
  const fitFactor = nameLen > 8 ? Math.max(0.50, 7.8 / nameLen) : 1.0;
  const wordSize = Math.round(baseWordSize * fitFactor);
  const markSize = Math.round(wordSize * 0.96);

  // Closing narration line over full Earth (bold ~4.2% height, readable dimmed words, soft dark radial scrim)
  const renderClosingLine = () => {
    const line = C.closingLine;
    if (!line || time < line.start || time >= line.end) return null;
    const words = line.words || [];
    let latestIdx = -1;
    for (let i = 0; i < words.length; i++) {
      if (time >= words[i].at) latestIdx = i;
    }
    if (latestIdx < 0) return null;

    let fadeOutMul = 1;
    if (typeof line.peelAt === 'number' && time >= line.peelAt) {
      fadeOutMul = 1 - easeInOut(clamp((time - line.peelAt) / Math.max(0.2, line.end - line.peelAt)));
    }
    const litWindow = line.litWindow || 3;
    const fontSize = Math.round(isTall ? width * 0.064 : height * 0.045);

    return (
      <div style={{
        ...A,
        inset: 0,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        padding: `0 ${Math.round(width * 0.10)}px`,
        opacity: fadeOutMul,
        zIndex: 15,
      }}>
        <div style={{
          ...A,
          left: '50%',
          top: '50%',
          width: isTall ? '96%' : '82%',
          height: Math.round(fontSize * 4.0),
          transform: 'translate(-50%, -50%)',
          background: 'radial-gradient(ellipse 68% 60% at 50% 50%, rgba(0,0,0,0.56) 0%, rgba(0,0,0,0.26) 55%, rgba(0,0,0,0) 100%)',
        }} />
        <div style={{
          position: 'relative',
          display: 'flex',
          flexWrap: 'wrap',
          justifyContent: 'center',
          columnGap: `${Math.round(fontSize * 0.26)}px`,
          rowGap: `${Math.round(fontSize * 0.16)}px`,
          fontFamily: `${C.captionFont}, sans-serif`,
          fontSize,
          fontWeight: 700,
          letterSpacing: '-0.025em',
          lineHeight: 1.22,
          textAlign: 'center',
        }}>
          {words.slice(0, latestIdx + 1).map((w, idx) => {
            const age = clamp((time - w.at) / 0.14);
            const isLit = idx > latestIdx - litWindow;
            return (
              <span
                key={`ew-${idx}`}
                style={{
                  display: 'inline-block',
                  color: C.textColor,
                  opacity: easeOut(age) * (isLit ? 1.0 : 0.78),
                  textShadow: isLit
                    ? '0 2px 16px rgba(0,0,0,0.94), 0 0 6px rgba(0,0,0,0.92)'
                    : '0 2px 14px rgba(0,0,0,0.88), 0 0 4px rgba(0,0,0,0.84)',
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

  // Curved Earth limb geometry (wide curved horizon dome along the bottom 22% of frame)
  const limbDiam = isTall ? width * 2.55 : width * 1.95;
  const limbTop = height * (isTall ? 0.80 : 0.785) + limbDrift * 22 * s;

  return (
    <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: C.bg }}>
      <div style={{ ...A, inset: 0, opacity: masterFadeOut }}>
        {/* Phase 1: Full dark orbital Earth */}
        {fullEarthAlpha > 0.004 ? (
          <div style={{ ...A, inset: 0, opacity: fullEarthAlpha, overflow: 'hidden' }}>
            {earthFull ? (
              <img
                src={earthFull.url}
                style={{
                  ...A, inset: 0, width: '100%', height: '100%', objectFit: 'cover',
                  objectPosition: '76% 36%',
                  transformOrigin: '76% 36%',
                  transform: `scale(${(2.65 + 0.16 * (fullScale - 1.04) / 0.08).toFixed(4)})`,
                  filter: 'contrast(1.16) brightness(1.06) saturate(0.92)',
                }}
              />
            ) : (
              <div style={{
                ...A, inset: 0,
                background: 'radial-gradient(circle at 50% 52%, #2B4B72 0%, #0E1B2B 52%, #020306 88%)',
              }} />
            )}
            <div style={{
              ...A, inset: 0,
              background: 'radial-gradient(ellipse at 50% 50%, rgba(0,0,0,0.08) 0%, rgba(1,2,4,0.74) 100%)',
            }} />
          </div>
        ) : null}

        {renderClosingLine()}

        {/* Phase 2: Curved Earth Horizon Limb along bottom ~22% on pure black */}
        {limbAlpha > 0.004 ? (
          <div style={{ ...A, inset: 0, opacity: limbAlpha, pointerEvents: 'none', overflow: 'hidden' }}>
            {earthLimb ? (
              <img
                src={earthLimb.url}
                style={{
                  ...A,
                  left: '50%',
                  top: `${(height * (isTall ? 0.585 : 0.265) + limbDrift * 20 * s).toFixed(1)}px`,
                  width: `${Math.round((isTall ? width * 5.6 : width * 4.35))}px`,
                  height: 'auto',
                  transform: 'translateX(-50%)',
                  filter: 'contrast(1.15) brightness(1.08) saturate(1.04)',
                }}
              />
            ) : (
              <div style={{
                ...A,
                left: (width - limbDiam) / 2,
                top: limbTop,
                width: limbDiam,
                height: limbDiam,
                borderRadius: '50%',
                background: 'radial-gradient(circle at 50% 6%, #88BCE8 0%, #264873 14%, #0B1424 32%, #010204 55%)',
                boxShadow: `0 -10px 44px rgba(130, 186, 245, 0.36), 0 -2px 14px ${rgba(C.accent, 0.22)}`,
              }} />
            )}
          </div>
        ) : null}

        {/* Crisp white geometric Brand Mark + Wordmark centered above the Earth limb */}
        {markAlpha > 0.004 ? (
          <div style={{
            ...A,
            left: 0,
            right: 0,
            top: 0,
            bottom: height * 0.10,
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            justifyContent: 'center',
            padding: `0 ${Math.round(width * 0.08)}px`,
            opacity: markAlpha,
            transform: `scale(${markScale.toFixed(4)})`,
            zIndex: 20,
          }}>
            <div style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              gap: `${Math.round(wordSize * 0.28)}px`,
            }}>
              <svg width={markSize} height={markSize} viewBox="0 0 100 100" style={{ display: 'block', flexShrink: 0 }}>
                <path d={C.markPath} fill={C.textColor} fillRule="evenodd" />
              </svg>
              {nameStr ? (
                <div style={{
                  fontFamily: `${C.font}, Inter, sans-serif`,
                  fontSize: wordSize,
                  fontWeight: 800,
                  letterSpacing: '0.08em',
                  color: C.textColor,
                  lineHeight: 1,
                  whiteSpace: 'nowrap',
                }}>
                  {nameStr}
                </div>
              ) : null}
            </div>
            {C.tagline ? (
              <div style={{
                marginTop: Math.round(wordSize * 0.28),
                fontFamily: `${C.captionFont}, sans-serif`,
                fontSize: Math.round(Math.max(18, wordSize * 0.26)),
                fontWeight: 500,
                letterSpacing: '0.20em',
                color: 'rgba(255,255,255,0.72)',
                textTransform: 'uppercase',
                textAlign: 'center',
              }}>
                {C.tagline}
              </div>
            ) : null}
          </div>
        ) : null}
      </div>
    </div>
  );
}
