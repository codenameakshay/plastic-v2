// size: 1920x1080 or 1080x1920
// Living Catalogue — Scene 08: Two bright sunlit real Pexels rooms with uniform editorial daylight grading
// and moving sunlight shafts drifting over the furniture behind wide-tracked white capitals,
// followed by a silky feathered curved quarter-circle wipe (zero stair-stepping) into Scene 09.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, width, height, assets = {}, fps = 24 }) {
  const CONFIG = {
    font: 'DM Sans',
    palette: {
      primary: '#183B7A',
      paper: '#F4F3EF',
      deep: '#B84426',
      warm: '#E8B030',
    },
    // Shared daylight colour grade matching Scene 10's landing room so all 3 rooms feel shot on the same morning!
    roomGrade: 'contrast(1.03) saturate(1.04) brightness(1.02)',
    room1Words: [
      { text: 'SUNLIT', at: 0.12 },
      { text: 'ROOMS', at: 0.50 },
    ],
    room2Words: [
      { text: 'NEXT', at: 2.22 },
      { text: 'HOME', at: 2.48 },
    ],
    swapAt: 2.15,
    wipeStart: 3.36,
    wipeEnd: 3.75,
    duration: 3.75,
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

  const baseFontSize = isTall ? Math.round(width * 0.082) : Math.round(height * 0.068);
  const fitWordsFontSize = (wordList) => {
    const safeW = width * 0.84;
    if (isTall) {
      const longest = wordList.reduce((m, w) => Math.max(m, String(w.text || '').length), 1);
      return Math.max(28, Math.min(baseFontSize, Math.floor(safeW / (longest * 0.86))));
    }
    const totalChars = wordList.reduce((s, w) => s + String(w.text || '').length, 0);
    const totalUnits = totalChars * 0.86 + Math.max(0, wordList.length - 1) * 0.85;
    return Math.max(28, Math.min(baseFontSize, Math.floor(safeW / Math.max(1, totalUnits))));
  };
  const isWiping = time >= C.wipeStart - 0.04;

  const renderFrame = (t) => {
    const isSecond = t >= C.swapAt;
    const roomAsset = isSecond ? assets.room2 : assets.room1;
    const localT = isSecond ? t - C.swapAt : t;
    const localDur = isSecond ? C.duration - C.swapAt : C.swapAt;
    const pushScale = 1.00 + 0.075 * easeOutCubic(clamp(localT / Math.max(0.4, localDur)));
    const words = isSecond ? C.room2Words : C.room1Words;
    const fontSize = fitWordsFontSize(words);

    // Animated warm sunlight shaft drifting slowly across the furniture!
    const sunShift = -width * 0.16 + (localT / Math.max(0.4, localDur)) * width * 0.34;

    // Silky feathered quarter-circle wipe: velocity-matched soft radial rim eliminates discrete stair-step rings!
    const wipeRaw = clamp((t - C.wipeStart) / Math.max(0.10, C.wipeEnd - C.wipeStart));
    const wipeP = easeInOutCubic(wipeRaw);
    const maxDiag = Math.hypot(width, height) * 1.12;
    const featherPx = Math.round(height * 0.24 * Math.sin(wipeP * Math.PI));
    const coreR = maxDiag * wipeP;
    const outerR = coreR + featherPx;
    const innerStopPct = outerR > 1 ? Math.max(0, Math.min(100, (coreR / outerR) * 100)) : 100;

    return (
      <div style={{ position: 'relative', width, height, overflow: 'hidden', background: P.paper }}>
        {/* Full-bleed bright sunlit Pexels interior room with uniform daylight grade */}
        {roomAsset && roomAsset.url ? (
          <img
            src={roomAsset.url}
            style={{
              position: 'absolute',
              inset: 0,
              width: '100%',
              height: '100%',
              objectFit: 'cover',
              transform: `scale(${pushScale})`,
              filter: C.roomGrade,
            }}
          />
        ) : (
          <div
            style={{
              position: 'absolute',
              inset: 0,
              background: isSecond
                ? `linear-gradient(135deg, ${P.paper} 0%, color-mix(in srgb, ${P.warm} 28%, ${P.paper}) 100%)`
                : `linear-gradient(135deg, ${P.paper} 0%, color-mix(in srgb, ${P.primary} 22%, ${P.paper}) 100%)`,
            }}
          />
        )}

        {/* Moving sunlit window-light sweep gliding across the room furniture */}
        <div
          style={{
            position: 'absolute',
            inset: '-15%',
            background:
              'linear-gradient(112deg, rgba(255,250,236,0) 24%, rgba(255,250,234,0.34) 44%, rgba(255,252,240,0.46) 52%, rgba(255,250,234,0) 70%)',
            mixBlendMode: 'soft-light',
            transform: `translateX(${sunShift}px)`,
            pointerEvents: 'none',
            zIndex: 2,
          }}
        />

        {/* Soft centered darkening behind the words so white capitals read cleanly even across bright windows */}
        <div
          style={{
            position: 'absolute',
            inset: 0,
            background:
              'radial-gradient(ellipse 74% 38% at 50% 50%, rgba(10,16,26,0.56) 0%, rgba(10,16,26,0.34) 46%, rgba(10,16,26,0.12) 100%)',
            zIndex: 3,
          }}
        />

        {/* Wide-tracked centered uppercase white capitals */}
        <div
          style={{
            position: 'absolute',
            inset: 0,
            display: 'flex',
            flexDirection: isTall ? 'column' : 'row',
            alignItems: 'center',
            justifyContent: 'center',
            gap: isTall ? Math.round(fontSize * 0.24) : Math.round(fontSize * 0.85),
            padding: '0 8%',
            zIndex: 4,
          }}
        >
          {words.map((w, i) => {
            const p = easeOutCubic(clamp((t - w.at) / 0.26));
            return (
              <span
                key={`${isSecond ? 'b' : 'a'}${i}`}
                style={{
                  color: '#FFFFFF',
                  fontFamily: `"${C.font}", Inter, sans-serif`,
                  fontWeight: 600,
                  fontSize,
                  letterSpacing: '0.24em',
                  textShadow: '0 4px 26px rgba(8,12,20,0.72), 0 1px 6px rgba(8,12,20,0.52)',
                  opacity: p,
                  transform: `translateY(${(1 - p) * 18}px)`,
                  whiteSpace: 'nowrap',
                }}
              >
                {w.text}
              </span>
            );
          })}
        </div>

        {/* Smooth feathered chalk-paper quarter-circle wipe into Scene 09 (zero stair-stepping!) */}
        {wipeP > 0 ? (
          <div
            style={{
              position: 'absolute',
              right: -outerR,
              bottom: -outerR,
              width: outerR * 2,
              height: outerR * 2,
              borderRadius: '50%',
              background:
                featherPx > 2
                  ? `radial-gradient(circle, ${P.paper} ${innerStopPct.toFixed(2)}%, transparent 100%)`
                  : P.paper,
              zIndex: 10,
            }}
          />
        ) : null}
      </div>
    );
  };

  return (
    <div style={{ position: 'relative', width, height, overflow: 'hidden', background: P.paper }}>
      <MotionBlur
        time={time}
        fps={fps || 24}
        shutter={isWiping ? 90 : 0}
        samples={isWiping ? 32 : 1}
        render={renderFrame}
      />
    </div>
  );
}
