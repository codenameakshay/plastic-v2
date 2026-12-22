// Motion design reel — Scene 08 (RHYTHM): eight hard-cut rhythmic beats locked to 160 BPM
// 8th notes around one constant center disc, ending on "GO" feeding into Scene 09.
// Works at 1920x1080 and 1080x1920. Edit CONFIG only.
export default function Graphic({ time, width, height }) {
  const CONFIG = {
    duration: 1.5,
    redColor: "#fe4a1d",
    blueColor: "#1b35f5",
    yellowColor: "#ffc928",
    pinkColor: "#feaec9",
    darkColor: "#0e0d10",
    paperColor: "#efe9dd",
    beats: 8,
    finalWord: "G",
    seed: 1,
  };

  const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
  const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -10 * clamp(x)));
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const hash = (n) => {
    let h = (n ^ (CONFIG.seed * 2654435761)) >>> 0;
    h = Math.imul(h ^ (h >>> 15), 2246822519) >>> 0;
    return ((h ^ (h >>> 13)) >>> 0) / 4294967295;
  };

  const D = Math.max(0.1, CONFIG.duration);
  const u = clamp(time / D);
  const minDim = Math.min(width, height);
  const cx = width * 0.5;
  const cy = height * 0.5;
  const discR = minDim * 0.092;
  const displayFont = '"Archivo Black", "Inter", sans-serif';

  const seq = ["rings", "burst", "eye", "dots", "orbit", "vinyl", "speed", "go"].slice(0, Math.max(4, Math.min(8, CONFIG.beats)));
  const beatF = u * seq.length;
  const beatIdx = Math.min(seq.length - 1, Math.floor(beatF));
  const local = clamp(beatF - beatIdx);
  const kind = seq[beatIdx];

  const bgMap = {
    rings: CONFIG.paperColor, burst: CONFIG.yellowColor, eye: CONFIG.pinkColor, dots: CONFIG.redColor,
    orbit: CONFIG.blueColor, vinyl: CONFIG.darkColor, speed: CONFIG.blueColor, go: CONFIG.paperColor,
  };
  const discColorMap = {
    rings: CONFIG.redColor, burst: CONFIG.redColor, eye: CONFIG.blueColor, dots: CONFIG.paperColor,
    orbit: CONFIG.paperColor, vinyl: CONFIG.redColor, speed: CONFIG.paperColor, go: CONFIG.redColor,
  };

  return (
    <div style={{ position: "relative", width, height, overflow: "hidden", background: bgMap[kind] }}>
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`}>
        {kind === "rings" && (
          <g>
            {Array.from({ length: 6 }, (_, i) => (
              <circle key={`rg-${i}`} cx={cx} cy={cy} r={discR * 1.9 + i * minDim * 0.138 + easeOutCubic(local) * minDim * 0.035} fill="none" stroke={CONFIG.darkColor}  style={{ strokeWidth: Math.max(10, minDim * 0.025) }} />
            ))}
            <circle cx={cx} cy={cy} r={discR} fill={discColorMap[kind]} />
          </g>
        )}

        {kind === "burst" && (
          <g transform={`translate(${cx} ${cy}) rotate(${(local * 18).toFixed(2)})`}>
            {Array.from({ length: 16 }, (_, i) => {
              const a = (i / 16) * Math.PI * 2;
              const inner = discR * 1.12;
              const outer = minDim * (i % 2 === 0 ? 0.47 : 0.36) * (0.78 + 0.25 * easeOutExpo(local));
              const sp = 0.115;
              const p1 = [Math.cos(a - sp) * inner, Math.sin(a - sp) * inner];
              const tip = [Math.cos(a) * outer, Math.sin(a) * outer];
              const p2 = [Math.cos(a + sp) * inner, Math.sin(a + sp) * inner];
              return <polygon key={`ray-${i}`} points={`${p1[0].toFixed(1)},${p1[1].toFixed(1)} ${tip[0].toFixed(1)},${tip[1].toFixed(1)} ${p2[0].toFixed(1)},${p2[1].toFixed(1)}`} fill={CONFIG.darkColor} />;
            })}
            <circle cx={0} cy={0} r={discR * 1.15} fill={CONFIG.yellowColor} />
            <circle cx={0} cy={0} r={discR} fill={discColorMap[kind]} />
          </g>
        )}

        {kind === "eye" && (() => {
          const open = 0.72 + 0.28 * easeOutExpo(local);
          const ew = minDim * 0.62, eh = minDim * 0.31 * open;
          return (
            <g>
              <path d={`M ${cx - ew} ${cy} Q ${cx} ${cy - eh * 1.85} ${cx + ew} ${cy} Q ${cx} ${cy + eh * 1.85} ${cx - ew} ${cy} Z`} fill={CONFIG.paperColor} stroke={CONFIG.darkColor}  style={{ strokeWidth: Math.max(6, minDim * 0.0085), strokeLinejoin: "round" }} />
              <circle cx={cx} cy={cy} r={discR * 1.72} fill={CONFIG.blueColor} />
              <circle cx={cx} cy={cy} r={discR * 0.78} fill={CONFIG.darkColor} />
            </g>
          );
        })()}

        {kind === "dots" && (() => {
          const cols = width >= height ? 11 : 7;
          const sp = width / (cols + 0.2);
          const rows = Math.max(7, Math.round(height / sp));
          const ox = (width - (cols - 1) * sp) * 0.5, oy = (height - (rows - 1) * sp) * 0.5;
          const els = [];
          for (let r = 0; r < rows; r++) {
            for (let c = 0; c < cols; c++) {
              const px = ox + c * sp, py = oy + r * sp;
              const dist = Math.hypot(px - cx, py - cy);
              if (dist < discR * 1.55) continue;
              const wave = Math.sin(dist / (minDim * 0.14) - local * Math.PI * 2.2);
              els.push(<circle key={`dm-${r}-${c}`} cx={px} cy={py} r={Math.max(3, sp * (0.14 + 0.19 * (wave * 0.5 + 0.5)))} fill={CONFIG.darkColor} />);
            }
          }
          return <g>{els}<circle cx={cx} cy={cy} r={discR} fill={discColorMap[kind]} /></g>;
        })()}

        {kind === "orbit" && (
          <g transform={`translate(${cx} ${cy}) rotate(-18)`}>
            {[
              { rx: minDim * 0.54, ry: minDim * 0.19, speed: 1.6, phase: 0.4, col: CONFIG.yellowColor },
              { rx: minDim * 0.34, ry: minDim * 0.11, speed: -2.2, phase: 2.3, col: CONFIG.pinkColor },
            ].map((orb, oi) => {
              const ang = orb.phase + local * orb.speed * Math.PI;
              const sx = Math.cos(ang) * orb.rx, sy = Math.sin(ang) * orb.ry;
              return (
                <g key={`orb-${oi}`}>
                  <ellipse cx={0} cy={0} rx={orb.rx} ry={orb.ry} fill="none" stroke={CONFIG.paperColor} opacity={0.7}  style={{ strokeWidth: Math.max(2, minDim * 0.0026) }} />
                  <circle cx={sx} cy={sy} r={discR * 0.42} fill={orb.col} opacity={0.32} />
                  <circle cx={sx} cy={sy} r={discR * 0.22} fill={orb.col} />
                </g>
              );
            })}
            <circle cx={0} cy={0} r={discR} fill={discColorMap[kind]} />
          </g>
        )}

        {kind === "vinyl" && (
          <g transform={`translate(${cx} ${cy}) rotate(${(local * 65).toFixed(2)})`}>
            <circle cx={0} cy={0} r={minDim * 0.43} fill="#1b1a1f" />
            {Array.from({ length: 7 }, (_, i) => (
              <circle key={`vn-${i}`} cx={0} cy={0} r={discR * 1.55 + i * minDim * 0.038} fill="none" stroke="#ffffff" opacity={0.11}  style={{ strokeWidth: 1.8 }} />
            ))}
            <path d={`M ${-minDim * 0.36} ${-minDim * 0.14} A ${minDim * 0.39} ${minDim * 0.39} 0 0 1 ${-minDim * 0.12} ${-minDim * 0.37}`} fill="none" stroke="#ffffff" opacity={0.09}  style={{ strokeWidth: minDim * 0.04, strokeLinecap: "round" }} />
            <circle cx={0} cy={0} r={discR} fill={discColorMap[kind]} />
            <circle cx={0} cy={0} r={discR * 0.22} fill={CONFIG.darkColor} />
          </g>
        )}

        {kind === "speed" && (
          <g>
            {Array.from({ length: 14 }, (_, i) => {
              const py = height * (0.08 + 0.84 * hash(i * 17 + 3));
              const len = width * (0.14 + 0.28 * hash(i * 31 + 9));
              const px = ((hash(i * 7 + 1) + local * (0.65 + 0.7 * hash(i * 11 + 5))) % 1.35) * width - len;
              return <rect key={`sp-${i}`} x={px} y={py} width={len} height={Math.max(4, minDim * (0.004 + 0.005 * hash(i * 23)))} rx={4} fill={i % 3 === 0 ? CONFIG.yellowColor : CONFIG.paperColor} opacity={0.92} />;
            })}
            <ellipse cx={cx} cy={cy} rx={discR * (1.28 + 0.16 * Math.sin(local * Math.PI))} ry={discR * 0.76} fill={discColorMap[kind]} />
          </g>
        )}

        {kind === "go" && (() => {
          const availLeft = Math.max(discR, cx - discR * 1.15 - width * 0.04);
          const wordSize = Math.min(discR * 2.65, availLeft / Math.max(0.85, CONFIG.finalWord.length * 0.85));
          const wordY = wordSize < discR * 2.65 ? cy + wordSize * 0.36 : cy + discR * 0.96;
          return (
            <g>
              <circle cx={cx} cy={cy} r={discR * (1.1 + 3.1 * easeOutExpo(local))} fill="none" stroke={CONFIG.darkColor} opacity={0.14 * (1 - local * 0.4)} style={{ strokeWidth: minDim * 0.035 * (1 - local * 0.65) }} />
              <text x={cx - discR * 1.15 - (1 - easeOutExpo(local / 0.45)) * width * 0.18} y={wordY} fill={CONFIG.darkColor} style={{ textAnchor: "end", fontFamily: displayFont, fontWeight: 900, fontSize: wordSize, letterSpacing: "-0.04em" }}>{CONFIG.finalWord}</text>
              <circle cx={cx} cy={cy} r={discR} fill={discColorMap[kind]} />
            </g>
          );
        })()}
      </svg>
    </div>
  );
}
