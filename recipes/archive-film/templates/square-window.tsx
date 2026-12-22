// size: 1920x1080 or 1080x1920
// Archive Launch Film — Picture Shrinks to Centered Small Square on White, Rapid-Cuts Inside, Then Grows Back to Full Frame.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
// Assets: sq0..sq3 = archival clips inside the square; sky = full-frame clip revealed when the square grows back.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, fps, width, height, assets }) {
  const CONFIG = {
    paperBg: '#FDFDFA',
    textColor: '#FFFFFF',
    font: 'Inter',
    shrinkDuration: 0.36, // 0 -> 0.36s shrinks from full frame to centered square on white
    growAt: 3.10, // when the square grows back to full frame
    growDuration: 0.46,
    squareFraction: 0.63, // square side as share of min(width, height)
    squareClips: [
      { start: 0.0, end: 0.90, asset: 'sq0' },
      { start: 0.90, end: 1.65, asset: 'sq1' },
      { start: 1.65, end: 2.38, asset: 'sq2' },
      { start: 2.38, end: 3.10, asset: 'sq3' },
    ],
    skyAsset: 'sky',
    squareLine: {
      start: 0.20,
      end: 3.05,
      litWindow: 3,
      words: [
        { text: 'When', at: 0.22 },
        { text: 'every', at: 0.50 },
        { text: 'cut', at: 0.84 },
        { text: 'still', at: 1.15 },
        { text: 'takes', at: 1.48 },
        { text: 'a', at: 1.82 },
        { text: 'hundred', at: 1.98 },
        { text: 'clicks,', at: 2.36 },
      ],
    },
    skyLine: {
      start: 3.35,
      end: 5.75,
      peelAt: 5.05,
      litWindow: 3,
      words: [
        { text: 'you', at: 3.40 },
        { text: 'should', at: 3.60 },
        { text: 'just', at: 3.88 },
        { text: 'be', at: 4.14 },
        { text: 'able', at: 4.35 },
        { text: 'to', at: 4.55 },
        { text: 'speak.', at: 4.72 },
      ],
    },
  };

  const C = CONFIG;
  const A = { position: 'absolute' };
  const safeFps = fps || 24;
  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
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
  const sqSize = Math.round(unit * C.squareFraction);

  const inShrink = time < C.shrinkDuration;
  const inGrow = time >= C.growAt && time < C.growAt + C.growDuration;
  const isMoving = inShrink || inGrow;

  const getBoxRect = (t) => {
    let w = sqSize;
    let h = sqSize;
    if (t < C.shrinkDuration) {
      const p = expoOut(clamp(t / Math.max(0.05, C.shrinkDuration)));
      w = width + (sqSize - width) * p;
      h = height + (sqSize - height) * p;
    } else if (t >= C.growAt) {
      const p = easeInOut(clamp((t - C.growAt) / Math.max(0.05, C.growDuration)));
      w = sqSize + (width - sqSize) * p;
      h = sqSize + (height - sqSize) * p;
    }
    return {
      left: (width - w) / 2,
      top: (height - h) / 2,
      w,
      h,
    };
  };

  const renderFrameWindow = (t) => {
    const rect = getBoxRect(t);
    const showSky = t >= C.growAt;
    let activeMedia = null;
    if (showSky) {
      activeMedia = assets && assets[C.skyAsset];
    } else {
      let clip = C.squareClips[C.squareClips.length - 1];
      for (let i = 0; i < C.squareClips.length; i++) {
        if (t >= C.squareClips[i].start && t < C.squareClips[i].end) {
          clip = C.squareClips[i];
          break;
        }
      }
      activeMedia = assets && assets[clip.asset];
    }

    const skyAge = showSky ? clamp((t - C.growAt) / 3.0) : 0;
    const mediaScale = showSky ? 1.03 + 0.07 * skyAge : 1.06 + 0.04 * clamp(t / Math.max(0.5, C.growAt));

    return (
      <div style={{
        ...A,
        left: rect.left,
        top: rect.top,
        width: rect.w,
        height: rect.h,
        overflow: 'hidden',
        background: showSky ? '#0A162C' : '#0B2432',
      }}>
        {activeMedia ? (
          <img
            src={activeMedia.url}
            style={{
              ...A,
              inset: 0,
              width: '100%',
              height: '100%',
              objectFit: 'cover',
              transform: `scale(${mediaScale.toFixed(4)})`,
              filter: showSky
                ? 'contrast(1.36) saturate(0.90) brightness(0.84) hue-rotate(8deg)'
                : 'saturate(0.95) contrast(1.38) brightness(0.92) hue-rotate(-12deg)',
            }}
          />
        ) : null}

        {/* Era cyan archival wash inside square; rich indigo documentary contrast after grow */}
        {!showSky ? (
          <div style={{
            ...A, inset: 0,
            background: 'linear-gradient(180deg, rgba(22,132,168,0.28), rgba(8,42,68,0.44))',
            mixBlendMode: 'multiply',
          }} />
        ) : (
          <div style={{
            ...A, inset: 0,
            background: 'radial-gradient(ellipse at 50% 48%, rgba(10,24,54,0.24) 0%, rgba(4,10,24,0.58) 100%)',
          }} />
        )}

        {/* Fine archival film grain */}
        <div style={{
          ...A, inset: 0, opacity: 0.16, mixBlendMode: 'overlay', pointerEvents: 'none',
          backgroundImage: 'radial-gradient(rgba(255,255,255,0.6) 0.9px, transparent 0.9px)',
          backgroundSize: '4px 4px',
        }} />
      </div>
    );
  };

  // Centered bold white narration line (~4% height, readable dimmed words, soft dark scrim behind text on both square & expand shots!)
  const activeLine = time < C.growAt ? C.squareLine : C.skyLine;
  const renderLine = () => {
    if (!activeLine || time < activeLine.start || time >= activeLine.end) return null;
    const words = activeLine.words || [];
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

    const visibleWords = words.slice(peelStartIdx, latestIdx + 1);
    if (!visibleWords.length) return null;

    const litWindow = activeLine.litWindow || 3;
    const inSquare = time < C.growAt;
    const fontSize = Math.round(isTall ? width * (inSquare ? 0.054 : 0.064) : height * (inSquare ? 0.041 : 0.045));
    const maxW = inSquare ? sqSize * 0.92 : width * 0.82;

    return (
      <div style={{
        ...A,
        inset: 0,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        pointerEvents: 'none',
        zIndex: 20,
      }}>
        {/* Soft dark elliptical scrim clipped neatly inside square during square phase, wide during full-frame phase */}
        <div style={{
          ...A,
          left: '50%',
          top: '50%',
          width: inSquare ? sqSize : (isTall ? '96%' : '82%'),
          height: inSquare ? Math.round(sqSize * 0.56) : Math.round(fontSize * 3.8),
          transform: 'translate(-50%, -50%)',
          background: inSquare
            ? 'radial-gradient(ellipse 76% 62% at 50% 50%, rgba(2,10,18,0.68) 0%, rgba(2,10,18,0.34) 55%, rgba(2,10,18,0) 100%)'
            : 'radial-gradient(ellipse 68% 60% at 50% 50%, rgba(2,8,18,0.60) 0%, rgba(2,8,18,0.28) 55%, rgba(2,8,18,0) 100%)',
        }} />
        <div style={{
          position: 'relative',
          maxWidth: Math.round(maxW),
          display: 'flex',
          flexWrap: 'wrap',
          justifyContent: 'center',
          columnGap: `${Math.round(fontSize * 0.25)}px`,
          rowGap: `${Math.round(fontSize * 0.16)}px`,
          fontFamily: `${C.font}, sans-serif`,
          fontSize,
          fontWeight: 700,
          letterSpacing: '-0.025em',
          lineHeight: 1.22,
          textAlign: 'center',
        }}>
          {visibleWords.map((w, localIdx) => {
            const globalIdx = peelStartIdx + localIdx;
            const age = clamp((time - w.at) / 0.10);
            const isLit = globalIdx > latestIdx - litWindow;
            return (
              <span
                key={`sw-${globalIdx}`}
                style={{
                  display: 'inline-block',
                  color: C.textColor,
                  opacity: expoOut(age) * (isLit ? 1.0 : 0.78),
                  textShadow: isLit
                    ? '0 2px 16px rgba(0,0,0,0.95), 0 0 6px rgba(0,0,0,0.92)'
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

  return (
    <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: C.paperBg }}>
      {isMoving ? (
        <MotionBlur time={time} fps={safeFps} shutter={180} samples={24} render={renderFrameWindow} />
      ) : (
        renderFrameWindow(time)
      )}
      {renderLine()}
    </div>
  );
}
