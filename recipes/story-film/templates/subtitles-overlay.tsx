// size: 1920x1080 (adapts to 1080x1920)
// Story Launch Film — Documentary Yellow Subtitles Overlay (Act 2 & Act 4):
// Renders crisp yellow (#f9ec06) subtitles centred near the bottom edge on exact voice word onsets,
// matching the reference film's editorial subtitle placement in Act 2 and Act 4.
// Edit CONFIG only. Times are global timeline seconds from 0.

export default function Graphic({ time, width, height }) {
  const CONFIG = {
    font: 'Inter',
    color: '#f9ec06',
    bottomPct: 0.052,
    cues: [
      // Act 1->2 pivot ("And this?")
      { start: 13.30, end: 14.95, text: 'and this?' },
      // Act 2 macro screen (4K, 100 tracks, buttons)
      { start: 17.80, end: 19.95, text: 'It learned to cut in 4K.' },
      { start: 19.95, end: 21.85, text: 'To stack a hundred tracks.' },
      { start: 21.85, end: 24.55, text: 'To pack every menu with another button.' },
      // Act 2 badge counter -> raining buttons
      { start: 24.70, end: 26.62, text: 'Every one of those steps gave editors' },
      // Act 2 archival B&W office
      { start: 28.45, end: 29.70, text: 'Not one in forty years' },
      { start: 29.70, end: 31.65, text: 'made getting started any easier.' },
      // Act 2 purple desktop notifications
      { start: 31.80, end: 33.65, text: 'Your editor watches the raw footage' },
      { start: 33.65, end: 35.00, text: 'pile up all day.' },
      // Act 2 macro screen highlighter brief
      { start: 35.15, end: 36.60, text: 'It holds every clip,' },
      { start: 36.60, end: 37.45, text: 'every cut,' },
      { start: 37.45, end: 38.45, text: 'every note.' },
      { start: 38.45, end: 40.65, text: 'And it waits for you anyway.' },
      // Act 4 3D Museum callback
      { start: 65.80, end: 68.35, text: 'Everything we make finds its next form.' },
      { start: 68.50, end: 70.55, text: 'Half of editing took forty years.' },
      { start: 70.55, end: 71.15, text: 'The other half' },
      { start: 71.15, end: 71.78, text: 'starts today.' },
    ],
  };

  const C = CONFIG;
  const s = Math.min(width / 1920, height / 1080);
  const isTall = height > width;

  let active = null;
  for (let i = 0; i < C.cues.length; i++) {
    if (time >= C.cues[i].start && time < C.cues[i].end) {
      active = C.cues[i];
      break;
    }
  }

  return (
    <div style={{ position: 'absolute', inset: 0, width, height, pointerEvents: 'none', overflow: 'hidden' }}>
      {active ? (
        <div style={{
          position: 'absolute',
          left: width * 0.08,
          right: width * 0.08,
          bottom: height * C.bottomPct,
          textAlign: 'center',
          fontFamily: `${C.font}, sans-serif`,
          fontSize: Math.round((isTall ? 40 : 38) * s),
          fontWeight: 500,
          letterSpacing: '-0.01em',
          color: C.color,
          textShadow: `0 ${2 * s}px ${10 * s}px rgba(0,0,0,0.88), 0 0 ${3 * s}px rgba(0,0,0,0.95)`,
        }}>
          {active.text}
        </div>
      ) : null}
    </div>
  );
}
