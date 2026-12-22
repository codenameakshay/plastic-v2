// size: 1920x1080 or 1080x1920
// Final Mark: pure black silence beat followed by one calm, centered architectural lockup (~60% frame width on 16:9, ~84% on 9:16), razor-clean with zero print or tape damage.
// Edit CONFIG only. Works for any brand name from 3 to 14 letters (1 or 2 words) at 16:9 and 9:16.

export default function Graphic({ time, frame, width, height, fps }) {
  const CONFIG = {
    name: 'Plastic',
    colours: {
      black: '#000000',
      white: '#F5F5F5',
      accent: '#F81420',
    },
    final_mark: {
      tag: 'VIDEO EDITOR',
      lowercase: true,
      showEmblem: true,
      // Plastic's clean geometric mark (exact 100x100 centered path; replace with any monochrome SVG path)
      emblemPath: 'M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z',
    },
    silenceFrames: 24, // 1.000 s of pure black silence before the calm reveal
    fps: 24,
    duration: 4.583333333, // 110 frames total: 24f silence + 86f calm hold
  };

  const C = CONFIG;
  const rate = fps || C.fps || 24;
  const f = typeof frame === 'number' ? frame : Math.round(time * rate);
  const unit = Math.min(width, height);
  const isPortrait = height > width;
  const pal = C.colours || {};
  const BK = pal.black || '#000000';
  const WH = pal.white || '#F5F5F5';
  const fm = C.final_mark || {};

  // Pure black silence hold before the reveal
  const silenceF = Math.max(0, C.silenceFrames != null ? C.silenceFrames : 24);
  if (f < silenceF) {
    return <div style={{ width, height, background: BK }} />;
  }

  // Calm arrival settle over first 6 frames (0.25 s), then rock-steady hold
  const postF = f - silenceF;
  const u = Math.min(1, postF / 6);
  const easeOut = 1 - Math.pow(1 - u, 3);
  const scale = 1.015 - 0.015 * easeOut;

  const rawName = String(C.name || 'Plastic').trim() || 'Plastic';
  const displayName = fm.lowercase ? rawName.toLowerCase() : rawName;
  const tagText = String(fm.tag || '').toUpperCase();

  // Weighted optical length so 3..14 letter names fit inside the 60%-wide line
  const weightedLen = (s) => {
    let sum = 0;
    for (let i = 0; i < s.length; i++) {
      const ch = s[i];
      if (ch === ' ') sum += 0.36;
      else if ('iIl1|!.,:;\''.includes(ch)) sum += 0.42;
      else if ('fjrtsJ'.includes(ch)) sum += 0.68;
      else if ('mwMW'.includes(ch)) sum += 1.28;
      else sum += 0.94;
    }
    return Math.max(2.4, sum);
  };

  // Match reference calm architectural presence: ~60% of 16:9 frame width (~84% on 9:16 portrait)
  const plaqueW = Math.round(width * (isPortrait ? 0.84 : 0.60));
  const padOuter = Math.max(10, Math.round(plaqueW * 0.018));
  const innerH = Math.round(plaqueW * (isPortrait ? 0.20 : 0.20));
  const hasTag = tagText.length > 0;
  const leftChamberW = Math.round((plaqueW - padOuter * 2) * (hasTag ? 0.60 : 1.0));
  const rightChamberW = Math.round((plaqueW - padOuter * 2) * 0.36);

  const emblemSz = fm.showEmblem && fm.emblemPath ? Math.round(innerH * 0.56) : 0;
  const chamberGap = Math.round(innerH * 0.16);
  const availNameW = Math.max(120, leftChamberW - (emblemSz > 0 ? emblemSz + chamberGap : 0));
  const wLen = weightedLen(displayName);
  const nameFs = Math.round(Math.max(28, Math.min(innerH * 0.66, availNameW / (wLen * 0.57))));

  const availTagW = Math.max(80, rightChamberW);
  const tagFs = Math.round(Math.max(18, Math.min(innerH * 0.20, availTagW / (Math.max(3, tagText.length) * 0.72))));
  const pillBorder = Math.max(3, Math.round(unit * 0.0042));

  return (
    <div style={{
      position: 'relative',
      width,
      height,
      background: BK,
      display: 'flex',
      alignItems: 'center',
      justifyContent: 'center',
      overflow: 'hidden',
    }}>
      {/* Mark, name and tag in one line at ~60% width, no damage */}
      <div style={{
        transform: `scale(${scale.toFixed(5)})`,
        transformOrigin: 'center center',
        width: plaqueW,
        padding: padOuter,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        gap: Math.round(padOuter * 1.4),
        boxSizing: 'border-box',
      }}>
        {/* Geometric mark (optional) and name */}
        <div style={{
          background: BK,
          height: innerH,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          gap: chamberGap,
          boxSizing: 'border-box',
          flexShrink: 0,
        }}>
          {emblemSz > 0 ? (
            <svg width={emblemSz} height={emblemSz} viewBox="0 0 100 100" style={{ display: 'block', flexShrink: 0 }}>
              <path d={fm.emblemPath} fill={WH} fillRule="evenodd" />
            </svg>
          ) : null}
          <span style={{
            fontFamily: 'Inter Tight, sans-serif',
            fontWeight: 800,
            fontSize: nameFs,
            color: WH,
            letterSpacing: '-0.025em',
            lineHeight: 1.0,
            whiteSpace: 'nowrap',
          }}>
            {displayName}
          </span>
        </div>

        {/* Tag behind a hairline rule */}
        {hasTag ? (
          <div style={{
            height: Math.round(innerH * 0.62),
            paddingLeft: Math.round(padOuter * 1.4),
            borderLeft: `${pillBorder}px solid ${WH}`,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            boxSizing: 'border-box',
          }}>
            <span style={{
              fontFamily: 'Space Grotesk, sans-serif',
              fontWeight: 600,
              fontSize: tagFs,
              color: WH,
              letterSpacing: '0.12em',
              lineHeight: 1.0,
              whiteSpace: 'nowrap',
            }}>
              {tagText}
            </span>
          </div>
        ) : null}
      </div>
    </div>
  );
}
