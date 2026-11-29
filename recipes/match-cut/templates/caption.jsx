// size: 1440x1080
// Match-Cut SFX Edit: a spoken line in small bold capitals beside the speaker, words popping on one at a time.
// Props: { words: [{ text, at }], at: [x, y], align: "left" | "right" }
export default function Caption({ time, width, height }) {
  const P = __PROPS__;
  const words = (Array.isArray(P.words) ? P.words : [])
    .map(w => ({ text: String(w.text || '').toUpperCase().trim(), at: Math.max(0, Number(w.at) || 0) }))
    .filter(w => w.text.length > 0);
  const k = height / 1080;
  const size = 40 * k;
  const maxWidth = 440 * k;
  const align = P.align === 'right' ? 'right' : 'left';
  const ax = Array.isArray(P.at) ? Number(P.at[0]) : 0.62;
  const ay = Array.isArray(P.at) ? Number(P.at[1]) : 0.5;
  // Rough Inter Bold capital widths keep the wrap stable without measuring text.
  const est = s => s.length * size * 0.66;
  const lines = [];
  let cur = [];
  for (const w of words) {
    const next = cur.concat([w]);
    if (cur.length > 0 && est(next.map(x => x.text).join(' ')) > maxWidth && lines.length < 2) {
      lines.push(cur);
      cur = [w];
    } else {
      cur = next;
    }
  }
  if (cur.length > 0) lines.push(cur);
  const shown = lines.map(ln => ln.filter(w => time >= w.at).map(w => w.text).join(' ')).filter(s => s.length > 0);
  const blockW = Math.min(maxWidth, Math.max(...lines.map(ln => est(ln.map(x => x.text).join(' '))), 0));
  const blockH = lines.length * size * 1.05;
  let left = align === 'left' ? ax * width : ax * width - blockW;
  left = Math.max(40 * k, Math.min(width - 40 * k - blockW, left));
  const top = Math.max(40 * k, Math.min(height - 40 * k - blockH, ay * height - blockH / 2));
  return (
    <div style={{ width, height, position: 'relative' }}>
      <div
        style={{
          position: 'absolute',
          left,
          top,
          width: blockW + 8 * k,
          textAlign: align,
          fontFamily: 'Inter, sans-serif',
          fontWeight: 700,
          fontSize: size,
          lineHeight: 1.05,
          letterSpacing: '-0.01em',
          color: '#ffffff',
          textShadow: `0 ${1 * k}px ${3 * k}px rgba(0,0,0,0.55)`,
          whiteSpace: 'pre',
        }}
      >
        {shown.map((s, i) => (
          <div key={i}>{s}</div>
        ))}
      </div>
    </div>
  );
}
