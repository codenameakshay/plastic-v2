// Motion design reel — Scene 06 (FLOW): three striped tubular ribbons weaving over and under
// each other with contact shadows and MotionBlur-softened moving tips, exiting in reference order
// (blue first, yellow second, red last) into a soft-blurred warm-paper circle wipe (toggle knob).
// Works at 1920x1080 and 1080x1920. Edit CONFIG only.
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, width, height, fps = 60 }) {
  const CONFIG = {
    duration: 1.5,
    background: "#0e0d10",
    ribbonA: "#fe4a1d",
    ribbonB: "#1b35f5",
    ribbonC: "#ffc928",
    stripeLight: "#efe9dd",
    stripePink: "#feaec9",
    knobWipeExit: true,
    seed: 1,
  };

  const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const easeInCubic = (x) => Math.pow(clamp(x), 3);
  const hash = (n) => {
    let h = (n ^ (CONFIG.seed * 1664525 + 1013904223)) >>> 0;
    h = Math.imul(h ^ (h >>> 15), 2246822507) >>> 0;
    return ((h ^ (h >>> 13)) >>> 0) / 4294967295;
  };

  const D = Math.max(0.1, CONFIG.duration);
  const u = clamp(time / D);
  const minDim = Math.min(width, height);
  const tubeW = minDim * 0.124;

  const evalSpline = (knots, t) => {
    const segCount = Math.floor((knots.length - 1) / 3);
    const f = clamp(t) * segCount;
    const i = Math.min(segCount - 1, Math.floor(f));
    const s = f - i;
    const p0 = knots[i * 3], p1 = knots[i * 3 + 1], p2 = knots[i * 3 + 2], p3 = knots[i * 3 + 3];
    const m = 1 - s;
    return [
      (m * m * m * p0[0] + 3 * m * m * s * p1[0] + 3 * m * s * s * p2[0] + s * s * s * p3[0]) * width,
      (m * m * m * p0[1] + 3 * m * m * s * p1[1] + 3 * m * s * s * p2[1] + s * s * s * p3[1]) * height,
    ];
  };

  const buildPath = (knots, a0, a1, steps = 72) => {
    const pts = [];
    for (let k = 0; k <= steps; k++) {
      const p = evalSpline(knots, a0 + ((a1 - a0) * k) / steps);
      pts.push(`${k === 0 ? "M" : "L"}${p[0].toFixed(1)},${p[1].toFixed(1)}`);
    }
    return pts.join(" ");
  };

  const j = (idx) => (hash(idx) - 0.5) * 0.025;

  // Entry order: Red (1st) -> Blue (2nd) -> Yellow (3rd).
  // Reference exit order: Blue leaves 1st (endU 0.77), Yellow leaves 2nd (endU 0.89), Red leaves LAST (endU 0.96)!
  const ribbonDefs = [
    {
      id: "r0",
      bands: [CONFIG.ribbonA, CONFIG.stripePink, CONFIG.stripeLight],
      startU: -0.05,
      endU: 0.96,
      headSpan: 0.54,
      tailStart: 0.44,
      knots: [
        [-0.08, 0.74 + j(1)], [0.16, 0.72], [0.34, 0.20], [0.56, 0.18 + j(2)],
        [0.78, 0.16], [0.84, 0.56], [0.64, 0.62], [0.44, 0.68],
        [0.36, 0.34], [0.56, 0.26], [0.76, 0.18], [0.92, 0.76], [1.14, 0.62],
      ],
      overpasses: [[0.46, 0.66]],
    },
    {
      id: "r1",
      bands: [CONFIG.ribbonB, CONFIG.stripeLight, CONFIG.ribbonB],
      startU: 0.12,
      endU: 0.77,
      headSpan: 0.56,
      tailStart: 0.46,
      knots: [
        [0.16, 1.12], [0.12, 0.76], [0.20, 0.40], [0.38, 0.44 + j(3)],
        [0.54, 0.48], [0.56, 0.84], [0.74, 0.86], [0.92, 0.84],
        [0.98, 0.52], [0.88, 0.24], [0.82, 0.06], [0.76, -0.02], [0.72, -0.14],
      ],
      overpasses: [[0.14, 0.34], [0.72, 0.92]],
    },
    {
      id: "r2",
      bands: [CONFIG.ribbonC, CONFIG.background, CONFIG.ribbonC],
      startU: 0.24,
      endU: 0.89,
      headSpan: 0.55,
      tailStart: 0.46,
      knots: [
        [1.10, 0.54], [0.88, 0.56], [0.64, 0.42], [0.48, 0.22 + j(4)],
        [0.34, 0.06], [0.12, 0.28], [0.14, 0.58], [0.16, 0.82],
        [0.26, 0.94], [0.42, 1.12],
      ],
      overpasses: [[0.20, 0.46], [0.58, 0.78]],
    },
  ];

  const renderRibbon = (key, d, bands, cap) => (
    <g key={key}>
      <path d={d} fill="none" stroke="#000000" opacity={0.36} style={{ strokeWidth: tubeW * 1.18, strokeLinecap: cap, strokeLinejoin: "round" }} />
      <path d={d} fill="none" stroke={bands[0]} style={{ strokeWidth: tubeW, strokeLinecap: cap, strokeLinejoin: "round" }} />
      <path d={d} fill="none" stroke={bands[1]} style={{ strokeWidth: tubeW * 0.66, strokeLinecap: cap, strokeLinejoin: "round" }} />
      <path d={d} fill="none" stroke={bands[2]} style={{ strokeWidth: tubeW * 0.30, strokeLinecap: cap, strokeLinejoin: "round" }} />
    </g>
  );

  const maxDiag = Math.hypot(width, height) * 1.24;

  const renderFrame = (tSec) => {
    const tu = clamp(tSec / D);
    const active = [];
    for (let i = 0; i < ribbonDefs.length; i++) {
      const def = ribbonDefs[i];
      const localU = (tu - def.startU) / Math.max(0.01, def.endU - def.startU);
      if (localU <= 0 || localU >= 1) continue;
      const head = easeOutCubic(localU / def.headSpan);
      const tail = easeInCubic((localU - def.tailStart) / (1 - def.tailStart));
      if (head <= tail + 0.004) continue;
      active.push({ def, head, tail });
    }
    const knobWipeU = CONFIG.knobWipeExit ? easeInCubic((tu - 0.82) / 0.18) : 0;

    return (
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", inset: 0 }}>
        {active.map(({ def, head, tail }) =>
          renderRibbon(`${def.id}-base`, buildPath(def.knots, tail, head, 84), def.bands, "round")
        )}
        {active.map(({ def, head, tail }) =>
          def.overpasses.map(([s0, s1], oi) => {
            const a0 = Math.max(tail, s0), a1 = Math.min(head, s1);
            if (a1 <= a0 + 0.01) return null;
            return renderRibbon(`${def.id}-ov-${oi}`, buildPath(def.knots, a0, a1, 24), def.bands, "butt");
          })
        )}
        {knobWipeU > 0.005 && (
          <circle cx={width * 0.08} cy={height * 0.84} r={knobWipeU * maxDiag} fill={CONFIG.stripeLight} />
        )}
      </svg>
    );
  };

  // Real shutter MotionBlur keeps stationary ribbon bodies crisp while smoothly softening every moving tip and the knob wipe
  const fullPaperEnd = CONFIG.knobWipeExit && u > 0.992;
  const samples = u > 0.82 ? 22 : 16;
  const shutter = u > 0.82 ? 220 : 210;

  return (
    <div style={{ position: "relative", width, height, overflow: "hidden", background: fullPaperEnd ? CONFIG.stripeLight : CONFIG.background }}>
      {!fullPaperEnd && (
        <MotionBlur time={time} fps={fps} shutter={shutter} samples={samples} render={renderFrame} />
      )}
    </div>
  );
}
