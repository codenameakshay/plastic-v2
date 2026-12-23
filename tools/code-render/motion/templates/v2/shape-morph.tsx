export default function Graphic({ time, width, height }) {
  const { duration, params } = __MOTION_DATA__;
  const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
  const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -10 * clamp(x)));
  const easeInOutQuart = (x) => {
    const t = clamp(x);
    return t < 0.5 ? 8 * t * t * t * t : 1 - Math.pow(-2 * t + 2, 4) / 2;
  };
  const easeOutBack = (x) => {
    const t = clamp(x) - 1;
    const c = 1.4;
    return 1 + (c + 1) * t * t * t + c * t * t;
  };

  const u = clamp(time / Math.max(0.001, duration));
  const minDim = Math.min(width, height);
  const cx = width * 0.5;
  const cy = height * 0.5;
  const R = minDim * 0.215;
  const N = 96;
  const monoFont = '"JetBrains Mono", "Plastic Editorial Mono", monospace';

  // Generate uniform-angle 96-point closed shapes in unit radius [-1..1]
  const samplePolygon = (sides, rotOffset = 0, radiusScale = 1) => {
    const pts = [];
    for (let i = 0; i < N; i++) {
      const a = (i / N) * Math.PI * 2;
      const sector = (Math.PI * 2) / sides;
      const rel = (((a - rotOffset) % sector) + sector) % sector - sector * 0.5;
      const r = (Math.cos(sector * 0.5) / Math.max(0.25, Math.cos(rel))) * radiusScale;
      pts.push([Math.cos(a) * r, Math.sin(a) * r]);
    }
    return pts;
  };

  const sampleCircle = () => {
    const pts = [];
    for (let i = 0; i < N; i++) {
      const a = (i / N) * Math.PI * 2;
      pts.push([Math.cos(a), Math.sin(a)]);
    }
    return pts;
  };

  const sampleStar = (points = 12, inner = 0.62) => {
    const pts = [];
    const total = points * 2;
    for (let i = 0; i < N; i++) {
      const f = (i / N) * total;
      const idx = Math.floor(f);
      const frac = f - idx;
      const a0 = (idx / total) * Math.PI * 2 - Math.PI * 0.5;
      const a1 = ((idx + 1) / total) * Math.PI * 2 - Math.PI * 0.5;
      const r0 = idx % 2 === 0 ? 1.08 : inner;
      const r1 = (idx + 1) % 2 === 0 ? 1.08 : inner;
      const x0 = Math.cos(a0) * r0;
      const y0 = Math.sin(a0) * r0;
      const x1 = Math.cos(a1) * r1;
      const y1 = Math.sin(a1) * r1;
      pts.push([x0 + (x1 - x0) * frac, y0 + (y1 - y0) * frac]);
    }
    return pts;
  };

  const sampleCross = () => {
    const arm = 0.34;
    const verts = [
      [-arm, -1], [arm, -1], [arm, -arm], [1, -arm],
      [1, arm], [arm, arm], [arm, 1], [-arm, 1],
      [-arm, arm], [-1, arm], [-1, -arm], [-arm, -arm],
    ];
    const pts = [];
    for (let i = 0; i < N; i++) {
      const f = (i / N) * verts.length;
      const idx = Math.floor(f);
      const frac = f - idx;
      const v0 = verts[idx];
      const v1 = verts[(idx + 1) % verts.length];
      pts.push([v0[0] + (v1[0] - v0[0]) * frac, v0[1] + (v1[1] - v0[1]) * frac]);
    }
    return pts;
  };

  const sampleClover = () => {
    const pts = [];
    for (let i = 0; i < N; i++) {
      const a = (i / N) * Math.PI * 2;
      const r = 0.72 + 0.34 * Math.cos(4 * a);
      pts.push([Math.cos(a) * r, Math.sin(a) * r]);
    }
    return pts;
  };

  const allShapes = [
    { name: "CIRCLE", pts: sampleCircle(), rot: 0 },
    { name: "SQUARE", pts: samplePolygon(4, Math.PI * 0.25, 1.02), rot: 6 },
    { name: "TRIANGLE", pts: samplePolygon(3, -Math.PI * 0.5, 1.12), rot: 180 },
    { name: "STAR / 12", pts: sampleStar(12, 0.62), rot: 205 },
    { name: "POLYGON / 6", pts: samplePolygon(6, 0, 1.05), rot: 255 },
    { name: "CROSS", pts: sampleCross(), rot: 295 },
    { name: "CLOVER", pts: sampleClover(), rot: 340 },
  ];

  // Order for 7 matches reference: circle, square, triangle, cross, star, clover, hexagon
  const refOrder = [
    allShapes[0],
    allShapes[1],
    allShapes[2],
    allShapes[5],
    allShapes[3],
    allShapes[6],
    allShapes[4],
  ];
  const count = Math.max(3, Math.min(7, Math.round(params.shapes)));
  const seq = count <= 5 ? allShapes.slice(0, count) : refOrder.slice(0, count);

  const shapeAt = (tuRaw) => {
    const tu = clamp(tuRaw);
    const enterScale = easeOutBack(tu / 0.11);
    const exitScale = tu > 0.92 ? 1 - easeInOutQuart((tu - 0.92) / 0.08) * 0.85 : 1;
    const scale = Math.max(0.08, enterScale * exitScale);

    const morphU = clamp((tu - 0.08) / 0.84);
    const pos = morphU * (seq.length - 1);
    const i0 = Math.min(seq.length - 2, Math.floor(pos));
    const i1 = i0 + 1;
    const local = easeInOutQuart(pos - i0);

    const s0 = seq[i0];
    const s1 = seq[i1];
    const rotDeg = s0.rot + (s1.rot - s0.rot) * local + (params.seed % 11) * 0.5;
    const rad = (rotDeg * Math.PI) / 180;
    const cosR = Math.cos(rad);
    const sinR = Math.sin(rad);

    let minX = Infinity;
    let maxX = -Infinity;
    let minY = Infinity;
    let maxY = -Infinity;
    const pts = [];
    for (let i = 0; i < N; i++) {
      const ux = s0.pts[i][0] + (s1.pts[i][0] - s0.pts[i][0]) * local;
      const uy = s0.pts[i][1] + (s1.pts[i][1] - s0.pts[i][1]) * local;
      const rx = (ux * cosR - uy * sinR) * R * scale;
      const ry = (ux * sinR + uy * cosR) * R * scale;
      const px = cx + rx;
      const py = cy + ry;
      if (px < minX) minX = px;
      if (px > maxX) maxX = px;
      if (py < minY) minY = py;
      if (py > maxY) maxY = py;
      pts.push([px, py]);
    }
    const d =
      pts
        .map((p, idx) => `${idx === 0 ? "M" : "L"}${p[0].toFixed(1)},${p[1].toFixed(1)}`)
        .join(" ") + " Z";
    const label = local < 0.5 ? s0.name : s1.name;
    return { d, minX, maxX, minY, maxY, rotDeg, label, scale };
  };

  const main = shapeAt(u);
  const ghost1 = shapeAt(u - 0.032);
  const ghost2 = shapeAt(u - 0.062);

  // Subtle registration '+' grid
  const gridMarks = [];
  if (params.showGrid) {
    const cols = width >= height ? 12 : 7;
    const rows = height >= width ? 12 : 7;
    const stepX = width / (cols + 1);
    const stepY = height / (rows + 1);
    const crossR = Math.max(4, minDim * 0.0055);
    for (let r = 1; r <= rows; r++) {
      for (let c = 1; c <= cols; c++) {
        gridMarks.push({
          key: `g-${r}-${c}`,
          x: c * stepX,
          y: r * stepY,
          r: crossR,
        });
      }
    }
  }

  const padBox = minDim * 0.018;
  const bx = main.minX - padBox;
  const by = main.minY - padBox;
  const bw = Math.max(20, main.maxX - main.minX + padBox * 2);
  const bh = Math.max(20, main.maxY - main.minY + padBox * 2);
  const handle = Math.max(5, minDim * 0.0065);
  const boxAlpha = easeOutExpo(u / 0.14) * (u > 0.92 ? 1 - (u - 0.92) / 0.08 : 1);
  const labelSize = Math.max(5.5, minDim * 0.0145);
  const offsetA = minDim * 0.018;
  const offsetB = minDim * 0.034;

  const handles = [
    [bx, by],
    [bx + bw * 0.5, by],
    [bx + bw, by],
    [bx + bw, by + bh * 0.5],
    [bx + bw, by + bh],
    [bx + bw * 0.5, by + bh],
    [bx, by + bh],
    [bx, by + bh * 0.5],
  ];

  return (
    <div
      style={{
        position: "relative",
        width,
        height,
        overflow: "hidden",
        background: params.transparent ? "transparent" : params.background,
      }}
    >
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`}>
        {gridMarks.map((m) => (
          <g key={m.key} opacity={0.18 * boxAlpha} stroke={params.inkColor} style={{ strokeWidth: 1.2 }}>
            <line x1={m.x - m.r} y1={m.y} x2={m.x + m.r} y2={m.y} />
            <line x1={m.x} y1={m.y - m.r} x2={m.x} y2={m.y + m.r} />
          </g>
        ))}

        {/* Lagged offset color shadows (yellow furthest, blue middle, red hero) */}
        <g transform={`translate(${offsetB.toFixed(1)} ${(offsetB * 0.72).toFixed(1)})`}>
          <path d={ghost2.d} fill={params.shadowB} opacity={0.92} />
        </g>
        <g transform={`translate(${offsetA.toFixed(1)} ${(offsetA * 0.65).toFixed(1)})`}>
          <path d={ghost1.d} fill={params.shadowA} opacity={0.95} />
        </g>
        <path d={main.d} fill={params.shapeColor} />

        {/* Live bounding box + 8 handles + live measurements */}
        <g opacity={boxAlpha}>
          <rect
            x={bx}
            y={by}
            width={bw}
            height={bh}
            fill="none"
            stroke={params.inkColor}
            opacity={0.42}
           style={{ strokeWidth: 1.3 }} />
          {handles.map(([hx, hy], idx) => (
            <rect
              key={`h-${idx}`}
              x={hx - handle * 0.5}
              y={hy - handle * 0.5}
              width={handle}
              height={handle}
              fill={params.transparent ? params.shapeColor : params.background}
              stroke={params.inkColor}
              opacity={0.75}
             style={{ strokeWidth: 1.3 }} />
          ))}
          <text
            x={bx}
            y={by - labelSize * 0.65}
            fill={params.inkColor}
            opacity={0.7}
            style={{
              fontFamily: monoFont,
              fontSize: labelSize,
              fontWeight: 500,
              letterSpacing: "0.08em",
            }}
          >
            {main.label}
          </text>
          <text
            x={bx + bw}
            y={by + bh + labelSize * 1.45}
            fill={params.inkColor}
            opacity={0.7}
            style={{ textAnchor: "end",
              fontFamily: monoFont,
              fontSize: labelSize,
              fontWeight: 500,
              letterSpacing: "0.06em",
              fontVariantNumeric: "tabular-nums",
            }}
          >
            {`W ${Math.round(bw)}  H ${Math.round(bh)}  R ${Math.round(main.rotDeg % 360)}°`}
          </text>
        </g>
      </svg>
    </div>
  );
}
