// size: 1920x1080 (adapts to 1080x1920)
// Story Launch Film — Act 2 Archival Frame & Stacking Desktop Notifications:
// Part 1: Archival B&W photo framed 4:3 inside pure black — opens clean, then executes a decisive documentary
//         push-in reframe that lands squarely on the key spoken word before cutting tightly to Part 2.
// Part 2: Deep purple desktop (#3d024f) as macOS-style alert notifications slide in and stack rapidly from top-right with MotionBlur.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
// Assets (optional): archive = archival B&W office/desk photo.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, width, height, assets }) {
  const CONFIG = {
    // Part 1 documentary push-in move: starts on "made" (1.20s), lands dead on "easier." (2.28s), cuts tightly at 3.00s!
    pushMoveStart: 1.20,
    pushMoveEnd: 2.28,
    notifsCutAt: 3.00,
    purpleGlow: '#6e088c',
    purpleDark: '#0b0112',
    statusBarItems: ['Wi-Fi', '98%'],
    statusBarTime: 'Tue Oct 14  9:41 AM',
    notifTimeLabel: 'now',
    notifications: [
      { at: 3.50, app: 'CutStudio Pro', title: 'Render Queue — 47 min remaining', body: 'Proxy transcoding 18 clips in background. Playback may stutter.' },
      { at: 3.92, app: 'CutStudio Pro', title: 'Media Offline — 14 clips missing', body: 'Reconnect external drive before exporting sequence v14.' },
      { at: 4.35, app: 'Plugin Manager', title: '32 Effects require re-indexing', body: 'Audio units and third-party transitions disabled until restart.' },
      { at: 4.82, app: 'Scratch Disk', title: 'Cache volume 94% full (118 GB)', body: 'Clear render files or assign another volume to continue editing.' },
      { at: 5.30, app: 'Export Queue', title: 'Export failed — Error -50', body: 'Unexpected frame drop at 00:14:22:08. Retry with software encode.' },
    ],
  };

  const C = CONFIG;
  const A = { position: 'absolute' };
  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const easeInOut = (x) => {
    const t = clamp(x);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };
  const expoOut = (x) => (clamp(x) >= 1 ? 1 : 1 - Math.pow(2, -10 * clamp(x)));
  const s = Math.min(width / 1920, height / 1080);
  const isTall = height > width;
  const archive = assets && assets.archive;

  // Part 1: Archival B&W 4:3 frame on pure black with decisive documentary push-in landing squarely on "easier."
  if (time < C.notifsCutAt) {
    const gentleDrift = clamp(time / C.pushMoveStart) * 0.05;
    const punchU = easeInOut((time - C.pushMoveStart) / (C.pushMoveEnd - C.pushMoveStart));
    // Img scales decisively from 1.00 -> 1.05 -> 1.48 and reframes onto the subject, stopping cleanly at pushMoveEnd
    const imgScale = 1.00 + gentleDrift + 0.43 * punchU;
    const imgShiftX = -3.5 * punchU;
    const imgShiftY = -4.5 * punchU;
    // Frame matte expands slightly during the punch-in to heighten the emphasis
    const frameW = (isTall ? width * 0.84 : height * 0.86) * (1 + 0.14 * punchU);
    const frameH = frameW * 0.74;

    return (
      <div style={{ ...A, inset: 0, width, height, background: '#000001', display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
        <div style={{
          width: frameW,
          height: frameH,
          overflow: 'hidden',
          borderRadius: 4 * s,
          background: '#161618',
          boxShadow: `0 0 ${80 * s}px rgba(255,255,255,0.07)`,
          position: 'relative',
        }}>
          {archive ? (
            <img
              src={archive.url}
              style={{
                width: '100%',
                height: '100%',
                objectFit: 'cover',
                transform: `translate(${imgShiftX}%, ${imgShiftY}%) scale(${imgScale})`,
                filter: `grayscale(1) contrast(${(1.18 + 0.10 * punchU).toFixed(2)}) brightness(0.92)`,
              }}
            />
          ) : (
            <div style={{ width: '100%', height: '100%', background: 'linear-gradient(135deg, #2a2a2e, #121215)' }} />
          )}
          {/* Subtle vintage vignette inside 4:3 window */}
          <div style={{ ...A, inset: 0, background: 'radial-gradient(ellipse at center, transparent 52%, rgba(0,0,0,0.54) 100%)' }} />
        </div>
      </div>
    );
  }

  // Part 2: Deep purple desktop with stacking notifications
  const renderDesktop = (t) => {
    const dt = t - C.notifsCutAt;
    const cardW = isTall ? width * 0.84 : 620 * s;
    const cardH = 114 * s;
    const gap = 18 * s;
    const rightMargin = isTall ? width * 0.08 : 88 * s;
    const topStart = 92 * s;

    return (
      <div style={{
        ...A,
        inset: 0,
        width,
        height,
        background: `radial-gradient(ellipse 75% 85% at 15% 58%, ${C.purpleGlow} 0%, #2a0238 42%, ${C.purpleDark} 88%)`,
        overflow: 'hidden',
        fontFamily: 'Inter, sans-serif',
      }}>
        {/* Subtle translucent top menu bar */}
        <div style={{
          ...A,
          top: 0,
          left: 0,
          right: 0,
          height: 44 * s,
          background: 'rgba(12, 6, 18, 0.58)',
          borderBottom: `${1 * s}px solid rgba(255,255,255,0.08)`,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'flex-end',
          padding: `0 ${36 * s}px`,
          color: 'rgba(255,255,255,0.82)',
          fontSize: 18 * s,
          fontWeight: 500,
          gap: `${22 * s}px`,
        }}>
          {C.statusBarItems.map((item, si) => <span key={si}>{item}</span>)}
          <span>{C.statusBarTime}</span>
        </div>

        {/* Stacking notification banners sliding in from right */}
        {C.notifications.map((n, idx) => {
          const local = t - n.at;
          if (local < 0) return null;
          const slide = expoOut(local / 0.28);
          const xOff = (1 - slide) * (cardW + 120 * s);
          const yPos = topStart + idx * (cardH + gap);

          return (
            <div
              key={idx}
              style={{
                ...A,
                right: rightMargin,
                top: yPos,
                width: cardW,
                height: cardH,
                boxSizing: 'border-box',
                transform: `translateX(${xOff}px) scale(${0.96 + 0.04 * slide})`,
                opacity: clamp(local / 0.12),
                borderRadius: 22 * s,
                background: 'rgba(242, 240, 248, 0.88)',
                border: `${1.5 * s}px solid rgba(255,255,255,0.62)`,
                boxShadow: `0 ${16 * s}px ${38 * s}px rgba(0,0,0,0.48)`,
                padding: `${16 * s}px ${22 * s}px`,
                display: 'flex',
                alignItems: 'center',
                gap: `${18 * s}px`,
                color: '#111116',
              }}
            >
              {/* Small invented legacy blue icon */}
              <div style={{
                width: 58 * s,
                height: 58 * s,
                minWidth: 58 * s,
                borderRadius: 14 * s,
                background: 'linear-gradient(180deg, #60a5fa, #2563eb)',
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
              }}>
                <svg width={32 * s} height={32 * s} viewBox="0 0 40 40" fill="none" stroke="#fff" strokeWidth="3">
                  <rect x="6" y="10" width="28" height="20" rx="3" />
                  <polygon points="17,15 26,20 17,25" fill="#fff" stroke="none" />
                </svg>
              </div>
              <div style={{ flex: 1, overflow: 'hidden' }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 15 * s, fontWeight: 600, color: '#52525b', marginBottom: 4 * s }}>
                  <span>{n.app}</span>
                  <span>{C.notifTimeLabel}</span>
                </div>
                <div style={{ fontSize: 21 * s, fontWeight: 700, letterSpacing: '-0.015em', whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>
                  {n.title}
                </div>
                <div style={{ fontSize: 16 * s, color: '#3f3f46', marginTop: 3 * s, whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>
                  {n.body}
                </div>
              </div>
            </div>
          );
        })}

        {/* Subtle slow ambient camera drift vignette */}
        <div style={{
          ...A,
          inset: 0,
          pointerEvents: 'none',
          opacity: 0.45 + 0.08 * Math.sin(dt * 1.5),
          background: 'radial-gradient(ellipse 80% 80% at 65% 45%, transparent 45%, rgba(6,0,12,0.55) 100%)',
        }} />
      </div>
    );
  };

  // Only enable MotionBlur during active notification slide-in windows (fast motion!)
  let slidingNow = false;
  for (let i = 0; i < C.notifications.length; i++) {
    const d = time - C.notifications[i].at;
    if (d >= 0 && d <= 0.28) {
      slidingNow = true;
      break;
    }
  }

  return (
    <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: C.purpleDark }}>
      {slidingNow ? <MotionBlur time={time} fps={60} samples={12} render={renderDesktop} /> : renderDesktop(time)}
    </div>
  );
}
