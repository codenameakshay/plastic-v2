export default function Graphic({ time, width, height }) {
  const { duration, params } = __MOTION_DATA__;
  const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
  const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -10 * clamp(x)));
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x), 3);

  const hash = (n) => {
    let h = (n ^ (params.seed * 2654435761)) >>> 0;
    h = Math.imul(h ^ (h >>> 15), 2246822519) >>> 0;
    return ((h ^ (h >>> 13)) >>> 0) / 4294967295;
  };

  const u = clamp(time / Math.max(0.001, duration));
  const minDim = Math.min(width, height);
  const cx = width * 0.5;
  const cy = height * 0.5;
  const discR = minDim * 0.092;
  const displayFont = '"Archivo Black", "Inter", sans-serif';

  // Core 4 beats: burst, dot-matrix, orbit, speed-lines
  // Full 8 beats (matching reference): rings, burst, eye, dot-matrix, orbit, vinyl, speed-lines, go
  const beatCount = Math.max(4, Math.min(8, Math.round(params.beats)));
  const seq =
    beatCount === 4
      ? ["burst", "dots", "orbit", "speed"]
      : ["rings", "burst", "eye", "dots", "orbit", "vinyl", "speed", "go"].slice(0, beatCount);

  const beatF = u * seq.length;
  const beatIdx = Math.min(seq.length - 1, Math.floor(beatF));
  const local = clamp(beatF - beatIdx);
  const kind = seq[beatIdx];

  const bgMap = {
    rings: params.paperColor,
    burst: params.yellowColor,
    eye: params.pinkColor,
    dots: params.redColor,
    orbit: params.blueColor,
    vinyl: params.darkColor,
    speed: params.blueColor,
    go: params.paperColor,
  };
  const discColorMap = {
    rings: params.redColor,
    burst: params.redColor,
    eye: params.blueColor,
    dots: params.paperColor,
    orbit: params.paperColor,
    vinyl: params.redColor,
    speed: params.paperColor,
    go: params.redColor,
  };

  const bg = bgMap[kind];
  const discColor = discColorMap[kind];

  return (
    <div
      style={{
        position: "relative",
        width,
        height,
        overflow: "hidden",
        background: params.transparent ? "transparent" : bg,
      }}
    >
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`}>
        {/* BEAT: CONCENTRIC RINGS */}
        {kind === "rings" && (
          <g>
            {Array.from({ length: 6 }, (_, i) => {
              const r = discR * 1.9 + i * minDim * 0.138 + easeOutCubic(local) * minDim * 0.035;
              return (
                <circle
                  key={`rg-${i}`}
                  cx={cx}
                  cy={cy}
                  r={r}
                  fill="none"
                  stroke={params.darkColor}
                 style={{ strokeWidth: Math.max(10, minDim * 0.025) }} />
              );
            })}
            <circle cx={cx} cy={cy} r={discR} fill={discColor} />
          </g>
        )}

        {/* BEAT: SUNBURST */}
        {kind === "burst" && (
          <g transform={`translate(${cx} ${cy}) rotate(${(local * 18).toFixed(2)})`}>
            {Array.from({ length: 16 }, (_, i) => {
              const a = (i / 16) * Math.PI * 2;
              const inner = discR * 1.12;
              const outer =
                minDim *
                (i % 2 === 0 ? 0.47 : 0.36) *
                (0.78 + 0.25 * easeOutExpo(local));
              const spread = 0.115;
              const p1 = [Math.cos(a - spread) * inner, Math.sin(a - spread) * inner];
              const tip = [Math.cos(a) * outer, Math.sin(a) * outer];
              const p2 = [Math.cos(a + spread) * inner, Math.sin(a + spread) * inner];
              return (
                <polygon
                  key={`ray-${i}`}
                  points={`${p1[0].toFixed(1)},${p1[1].toFixed(1)} ${tip[0].toFixed(1)},${tip[1].toFixed(1)} ${p2[0].toFixed(1)},${p2[1].toFixed(1)}`}
                  fill={params.darkColor}
                />
              );
            })}
            <circle cx={0} cy={0} r={discR * 1.15} fill={params.yellowColor} />
            <circle cx={0} cy={0} r={discR} fill={discColor} />
          </g>
        )}

        {/* BEAT: EYE */}
        {kind === "eye" && (
          <g>
            {(() => {
              const open = 0.72 + 0.28 * easeOutExpo(local);
              const ew = minDim * 0.62;
              const eh = minDim * 0.31 * open;
              const d = `M ${cx - ew} ${cy} Q ${cx} ${cy - eh * 1.85} ${cx + ew} ${cy} Q ${cx} ${cy + eh * 1.85} ${cx - ew} ${cy} Z`;
              return (
                <g>
                  <path
                    d={d}
                    fill={params.paperColor}
                    stroke={params.darkColor}
                   style={{ strokeWidth: Math.max(6, minDim * 0.0085), strokeLinejoin: "round" }} />
                  <circle cx={cx} cy={cy} r={discR * 1.72} fill={params.blueColor} />
                  <circle cx={cx} cy={cy} r={discR * 0.78} fill={params.darkColor} />
                </g>
              );
            })()}
          </g>
        )}

        {/* BEAT: DOT MATRIX */}
        {kind === "dots" && (
          <g>
            {(() => {
              const cols = width >= height ? 11 : 7;
              const sp = width / (cols + 0.2);
              const rows = Math.max(7, Math.round(height / sp));
              const ox = (width - (cols - 1) * sp) * 0.5;
              const oy = (height - (rows - 1) * sp) * 0.5;
              const els = [];
              for (let r = 0; r < rows; r++) {
                for (let c = 0; c < cols; c++) {
                  const px = ox + c * sp;
                  const py = oy + r * sp;
                  const dist = Math.hypot(px - cx, py - cy);
                  if (dist < discR * 1.55) continue;
                  const wave = Math.sin(dist / (minDim * 0.14) - local * Math.PI * 2.2);
                  const rad = sp * (0.14 + 0.19 * (wave * 0.5 + 0.5));
                  els.push(
                    <circle
                      key={`dm-${r}-${c}`}
                      cx={px}
                      cy={py}
                      r={Math.max(3, rad)}
                      fill={params.darkColor}
                    />
                  );
                }
              }
              return els;
            })()}
            <circle cx={cx} cy={cy} r={discR} fill={discColor} />
          </g>
        )}

        {/* BEAT: ORBIT */}
        {kind === "orbit" && (
          <g transform={`translate(${cx} ${cy}) rotate(-18)`}>
            {[
              { rx: minDim * 0.54, ry: minDim * 0.19, speed: 1.6, phase: 0.4, col: params.yellowColor },
              { rx: minDim * 0.34, ry: minDim * 0.11, speed: -2.2, phase: 2.3, col: params.pinkColor },
            ].map((orb, oi) => {
              const ang = orb.phase + local * orb.speed * Math.PI;
              const sx = Math.cos(ang) * orb.rx;
              const sy = Math.sin(ang) * orb.ry;
              return (
                <g key={`orb-${oi}`}>
                  <ellipse
                    cx={0}
                    cy={0}
                    rx={orb.rx}
                    ry={orb.ry}
                    fill="none"
                    stroke={params.paperColor}
                    opacity={0.7}
                   style={{ strokeWidth: Math.max(2, minDim * 0.0026) }} />
                  <circle cx={sx} cy={sy} r={discR * 0.42} fill={orb.col} opacity={0.32} />
                  <circle cx={sx} cy={sy} r={discR * 0.22} fill={orb.col} />
                </g>
              );
            })}
            <circle cx={0} cy={0} r={discR} fill={discColor} />
          </g>
        )}

        {/* BEAT: VINYL */}
        {kind === "vinyl" && (
          <g transform={`translate(${cx} ${cy}) rotate(${(local * 65).toFixed(2)})`}>
            <circle cx={0} cy={0} r={minDim * 0.39} fill="#18171b" />
            {Array.from({ length: 7 }, (_, i) => (
              <circle
                key={`vn-${i}`}
                cx={0}
                cy={0}
                r={discR * 1.65 + i * minDim * 0.036}
                fill="none"
                stroke="#ffffff"
                opacity={0.09}
               style={{ strokeWidth: 1.5 }} />
            ))}
            <path
              d={`M ${-minDim * 0.34} ${-minDim * 0.14} A ${minDim * 0.37} ${minDim * 0.37} 0 0 1 ${-minDim * 0.12} ${-minDim * 0.35}`}
              fill="none"
              stroke="#ffffff"
              opacity={0.07}
             style={{ strokeWidth: minDim * 0.03, strokeLinecap: "round" }} />
            <circle cx={0} cy={0} r={discR} fill={discColor} />
            <circle cx={0} cy={0} r={discR * 0.22} fill={params.darkColor} />
          </g>
        )}

        {/* BEAT: SPEED LINES */}
        {kind === "speed" && (
          <g>
            {Array.from({ length: 14 }, (_, i) => {
              const py = height * (0.08 + 0.84 * hash(i * 17 + 3));
              const len = width * (0.14 + 0.28 * hash(i * 31 + 9));
              const speed = 0.65 + 0.7 * hash(i * 11 + 5);
              const px = ((hash(i * 7 + 1) + local * speed) % 1.35) * width - len;
              const col = i % 3 === 0 ? params.yellowColor : params.paperColor;
              return (
                <rect
                  key={`sp-${i}`}
                  x={px}
                  y={py}
                  width={len}
                  height={Math.max(4, minDim * (0.004 + 0.005 * hash(i * 23)))}
                  rx={4}
                  fill={col}
                  opacity={0.92}
                />
              );
            })}
            {/* Stretched center disc feeling the velocity */}
            <ellipse
              cx={cx}
              cy={cy}
              rx={discR * (1.28 + 0.16 * Math.sin(local * Math.PI))}
              ry={discR * 0.76}
              fill={discColor}
            />
          </g>
        )}

        {/* BEAT: GO! (leads into Title Lockup) */}
        {kind === "go" && (() => {
          const availLeft = Math.max(discR, cx - discR * 1.15 - width * 0.04);
          const wordSize = Math.min(discR * 2.65, availLeft / Math.max(0.85, params.finalWord.length * 0.85));
          const wordY = wordSize < discR * 2.65 ? cy + wordSize * 0.36 : cy + discR * 0.96;
          return (
            <g>
              <circle
                cx={cx}
                cy={cy}
                r={discR * (1.1 + 3.1 * easeOutExpo(local))}
                fill="none"
                stroke={params.darkColor}
                opacity={0.14 * (1 - local * 0.4)}
               style={{ strokeWidth: minDim * 0.035 * (1 - local * 0.65) }} />
              <text
                x={cx - discR * 1.15 - (1 - easeOutExpo(local / 0.45)) * width * 0.18}
                y={wordY}
                fill={params.darkColor}
                style={{ textAnchor: "end",
                  fontFamily: displayFont,
                  fontWeight: 900,
                  fontSize: wordSize,
                  letterSpacing: "-0.04em",
                }}
              >
                {params.finalWord}
              </text>
              <circle cx={cx} cy={cy} r={discR} fill={discColor} />
            </g>
          );
        })()}
      </svg>
    </div>
  );
}
