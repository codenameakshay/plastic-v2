// size: 1080x1920 (9:16 default) or 1920x1080 (16:9) — adapts cleanly to any aspect ratio.
// Endless Zoom Engine v4 — Rigid Contour + Real Extended Photo Geometry (ZERO mirrors, ZERO soft rectangles, ZERO pops).
// How it works:
//   1. Every host world defines a real physical contour `hole` ({ type: "ellipse", cx, cy, rx, ry },
//      { type: "superellipse", cx, cy, rx, ry, power }, or { type: "polygon", points: [[x,y], ...] })
//      in normalized [0..1, 0..1] host coordinates.
//   2. The next world is clipped RIGIDLY to that exact contour (with 2-4 px edge softness + subtle rim shadow)
//      from the first frame to the last — the clip NEVER changes shape, NEVER opens, NEVER feathers wide.
//   3. The next world's REST CROP (what fills the screen when it becomes current) is automatically computed
//      as the largest W:H-proportioned rectangle strictly inside `hole`.
//   4. Each world asset may supply `extRect: [x, y, w, h]` (in its own rest [0..1, 0..1] coordinates) pointing
//      to its full landscape/wide original photo (or plain-background edge-extended frame, NEVER mirrored).
//      Because the exact same `extRect` renders both when nested inside the host hole AND when current,
//      handover is mathematically pixel-identical with zero repeated subjects and zero CSS blur memory overhead.
//   5. Zoom speed is strictly constant in log(scale) across all worlds (tiny beat breathing <= 20%, zero stalls).
//   6. Supports `globalOffset` + `totalDuration` so long films split cleanly into 3-4 memory-lean <code> items.
// Edit CONFIG only.

export default function Graphic({ time, width, height, fps = 30, assets }) {
  const CONFIG = {
    globalOffset: 0.0,
    totalDuration: 30.0,
    // Optional end mark card (<= 2.0 s, fades out before totalDuration when loop: true). null = off.
    // Shape: { svg: "<path .../>", viewBox: "0 0 120 40", name: "BRAND", tagline: "One short line", duration: 1.8, leadOut: 0.15, font: "Plus Jakarta Sans" }
    endMark: null,
    accent: "#F5B971",
    mood: "evening",
    loop: true,
    bpm: 120,
    beatPulse: 0.05,
    showLabels: false,
    labelColor: "#F6F3EC",
    labelFont: "Plus Jakarta Sans",
    grain: 0.018,
    vignette: 0.28,
    rimShadow: 0.42,
    inscribeMargin: 0.94,
    // Debug toggle: draw host `hole` contour in bright magenta to prove it exits viewport before handover.
    debugContour: false,
    worlds: [
      {
        id: "city",
        asset: "w01",
        extRect: [-0.36, -0.1199, 1.72, 1.2398],
        label: "CITY",
        hole: { type: "polygon", points: [[0.065, 0.318], [0.402, 0.318], [0.402, 0.440], [0.065, 0.440]] },
        life: "lights",
        lifeColor: "#FFD79A",
        lifeIntensity: 0.56,
        fallbackColor: "#141D2E",
      },
      {
        id: "terrace",
        asset: "w02",
        extRect: [-0.9997, -0.0503, 2.9994, 1.1006],
        label: "TERRACE",
        // Glowing foreground rooftop restaurant table polygon.
        hole: { type: "polygon", points: [[0.130, 0.590], [0.475, 0.565], [0.515, 0.700], [0.145, 0.725]] },
        life: "bokeh",
        lifeColor: "#FFE2AA",
        lifeIntensity: 0.52,
        fallbackColor: "#1F2B3E",
      },
      {
        id: "table",
        asset: "w03",
        extRect: [-1.13958, -0.20032, 3.27889, 1.40064],
        label: "TABLE",
        // Ornate center round platter ellipse.
        hole: { type: "ellipse", cx: 0.478, cy: 0.296, rx: 0.310, ry: 0.168 },
        life: "candle",
        lifeColor: "#FFB866",
        lifeIntensity: 0.58,
        fallbackColor: "#241913",
      },
      {
        id: "plate",
        asset: "w04",
        extRect: [-0.8002, -0.1101, 2.6007, 1.2203],
        label: "PLATE",
        // Fluted white ceramic plate inner recess ellipse.
        hole: { type: "ellipse", cx: 0.540, cy: 0.478, rx: 0.335, ry: 0.188 },
        life: "dust",
        lifeColor: "#FFE9D6",
        lifeIntensity: 0.24,
        fallbackColor: "#1A1B1E",
      },
      {
        id: "coffee",
        asset: "w05",
        extRect: [-0.6098, -0.1299, 2.2196, 1.2598],
        label: "ESPRESSO",
        // Dark glossy espresso cup rim ellipse.
        hole: { type: "ellipse", cx: 0.502, cy: 0.498, rx: 0.186, ry: 0.104 },
        reflectMode: "coffee",
        life: "steam",
        lifeColor: "#FFF5EA",
        lifeIntensity: 0.72,
        fallbackColor: "#2B1910",
      },
      {
        id: "phone",
        asset: "w06",
        extRect: [-0.6247, -0.125, 2.2495, 1.25],
        label: "PHONE",
        // Exact 4-corner white smartphone LCD screen bezel polygon (pixel-measured).
        hole: { type: "polygon", points: [[0.427, 0.544], [0.681, 0.544], [0.681, 0.799], [0.427, 0.799]] },
        screenSharp: true,
        life: "glare",
        lifeColor: "#FFFFFF",
        lifeIntensity: 0.38,
        fallbackColor: "#171C24",
      },
      {
        id: "app-screen",
        asset: "w07",
        extRect: [-0.06019, -0.0599, 1.12037, 1.11979],
        label: "APP",
        // Featured photo region strictly above the card caption inside the 1206x2622 portrait capture.
        hole: { type: "polygon", points: [[0.140, 0.214], [0.860, 0.214], [0.860, 0.595], [0.140, 0.595]] },
        screenSharp: true,
        screenHold: 0.60,
        life: "none",
        fallbackColor: "#0C0F16",
      },
      {
        id: "street",
        asset: "w08",
        extRect: [-0.57556, -0.06, 2.15111, 1.12],
        label: "PUDDLE",
        // Sign-free glowing crimson wet-stone puddle contour ellipse.
        hole: { type: "ellipse", cx: 0.490, cy: 0.450, rx: 0.240, ry: 0.120 },
        reflectMode: "puddle",
        life: "rain",
        lifeColor: "#FFC6D2",
        lifeIntensity: 0.62,
        fallbackColor: "#1D131C",
      },
      {
        id: "pool",
        asset: "w09",
        extRect: [-0.8248, -0.1005, 2.6496, 1.2009],
        label: "POOL",
        // Unbranded aerial turquoise swimming pool interior flush with real concrete coping.
        hole: { type: "polygon", points: [[0.005, 0.025], [0.995, 0.025], [0.995, 0.538], [0.005, 0.538]] },
        life: "water",
        lifeColor: "#B7F9FF",
        lifeIntensity: 0.66,
        fallbackColor: "#0E3C47",
      },
      {
        id: "window",
        asset: "w10",
        extRect: [-0.7755, -0.0599, 2.551, 1.1197],
        label: "WINDOW",
        // Glowing amber shuttered window glass tucked strictly inside wooden mullions (9:16 match!).
        hole: { type: "polygon", points: [[0.340, 0.382], [0.745, 0.382], [0.745, 0.798], [0.340, 0.798]] },
        life: "candle",
        lifeColor: "#FFD186",
        lifeIntensity: 0.52,
        fallbackColor: "#1B1612",
      },
      {
        id: "eye",
        asset: "w11",
        extRect: [-0.0753, -0.0499, 1.1505, 1.0997],
        label: "IRIS",
        // Centered pitch-black pupil ellipse.
        hole: { type: "ellipse", cx: 0.538, cy: 0.515, rx: 0.102, ry: 0.057 },
        life: "iris",
        lifeColor: "#A6EEFF",
        lifeIntensity: 0.62,
        fallbackColor: "#101E20",
      },
      {
        id: "porthole",
        asset: "w12",
        extRect: [-0.6253, -0.1298, 2.2505, 1.2597],
        label: "WINDOW",
        // Rounded-oval airplane cabin window glass opening (superellipse).
        hole: { type: "superellipse", cx: 0.525, cy: 0.478, rx: 0.395, ry: 0.285, power: 2.8 },
        life: "glare",
        lifeColor: "#DCEEFF",
        lifeIntensity: 0.30,
        fallbackColor: "#0D0E10",
      },
    ],
  };

  // --- Helpers (strictly inside Graphic per Plastic lint rules) ---
  const C = CONFIG;
  const W = width;
  const H = height;
  const N = C.worlds.length;
  if (N === 0) return <div style={{ width, height, background: "#07090F" }} />;
  const D = Math.max(0.01, C.totalDuration ?? 30.0);
  const gTime = (C.globalOffset ?? 0) + time;
  const frameNum = Math.round(gTime * fps);
  const unit = Math.min(W, H);
  const isPortrait = H >= W;

  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const smoothstep = (e0, e1, x) => {
    const u = clamp((x - e0) / (e1 - e0 || 1e-6), 0, 1);
    return u * u * (3 - 2 * u);
  };
  const hash = (n) => {
    const x = Math.sin(n * 127.1 + 311.7) * 43758.5453123;
    return x - Math.floor(x);
  };
  const hexToRgb = (hex) => {
    const s = String(hex || "#F5B971").replace("#", "");
    const f = s.length === 3 ? s.split("").map((c) => c + c).join("") : s.slice(0, 6);
    const n = parseInt(f, 16) || 0;
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  const rgba = (hex, a) => {
    const [r, g, b] = hexToRgb(hex);
    return `rgba(${r},${g},${b},${clamp(a, 0, 1).toFixed(3)})`;
  };

  const pointInPoly = (px, py, pts) => {
    let inside = false;
    for (let i = 0, j = pts.length - 1; i < pts.length; j = i++) {
      const xi = pts[i][0];
      const yi = pts[i][1];
      const xj = pts[j][0];
      const yj = pts[j][1];
      const inter = ((yi > py) !== (yj > py)) && (px < ((xj - xi) * (py - yi)) / (yj - yi || 1e-9) + xi);
      if (inter) inside = !inside;
    }
    return inside;
  };

  const holeToPoly = (hole) => {
    if (hole.type === "polygon") return hole.points;
    const pts = [];
    const steps = 180;
    const pwr = hole.type === "superellipse" ? (hole.power ?? 2.8) : 2.0;
    const exp = 2.0 / pwr;
    for (let i = 0; i < steps; i++) {
      const ang = (i / steps) * Math.PI * 2;
      const ca = Math.cos(ang);
      const sa = Math.sin(ang);
      pts.push([
        hole.cx + Math.sign(ca) * Math.pow(Math.abs(ca), exp) * hole.rx,
        hole.cy + Math.sign(sa) * Math.pow(Math.abs(sa), exp) * hole.ry,
      ]);
    }
    return pts;
  };

  // Compute the LARGEST frame-shaped (W:H) REST CROP rectangle (cx, cy, r) strictly inside `hole`.
  const computeInscribedRest = (hole, worldMargin) => {
    const margin = clamp(worldMargin ?? C.inscribeMargin ?? 0.94, 0.80, 0.999);
    const pts = holeToPoly(hole);
    if (hole.type === "ellipse") {
      const rMax = 1 / Math.sqrt(1 / (hole.rx * hole.rx) + 1 / (hole.ry * hole.ry));
      const r = clamp(rMax * margin, 0.03, 0.48);
      return { cx: hole.cx, cy: hole.cy, r, pts };
    }
    if (hole.type === "superellipse") {
      const pwr = hole.power ?? 2.8;
      const rMax = Math.pow(Math.pow(hole.rx, -pwr) + Math.pow(hole.ry, -pwr), -1 / pwr);
      const r = clamp(rMax * margin, 0.03, 0.48);
      return { cx: hole.cx, cy: hole.cy, r, pts };
    }
    const xs = pts.map((p) => p[0]);
    const ys = pts.map((p) => p[1]);
    const cx = 0.5 * (Math.min(...xs) + Math.max(...xs));
    const cy = 0.5 * (Math.min(...ys) + Math.max(...ys));
    let lo = 0.01;
    let hi = 0.49;
    for (let it = 0; it < 24; it++) {
      const mid = 0.5 * (lo + hi);
      const ok =
        pointInPoly(cx - mid, cy - mid, pts) &&
        pointInPoly(cx + mid, cy - mid, pts) &&
        pointInPoly(cx + mid, cy + mid, pts) &&
        pointInPoly(cx - mid, cy + mid, pts);
      if (ok) lo = mid;
      else hi = mid;
    }
    const r = clamp(lo * margin, 0.03, 0.48);
    return { cx, cy, r, pts };
  };

  const infos = C.worlds.map((w) => {
    const rest = computeInscribedRest(w.hole, w.inscribeMargin);
    const childScale = 2 * rest.r;
    const handoverZoom = 1 / childScale;
    const xs = rest.pts.map((p) => p[0]);
    const holeFracW = Math.max(...xs) - Math.min(...xs);
    return { rest, childScale, handoverZoom, holeFracW };
  });

  // --- Strictly Constant Log-Scale Timeline (ln(scale) linear, tiny beat breathing, ZERO stalls!) ---
  const holdTotal = C.worlds.reduce((acc, w) => acc + clamp(w.screenHold ?? 0, 0, 2.5), 0);
  const moveBudget = Math.max(0.5, D - holdTotal);
  const logSpans = infos.map((inf) => Math.max(0.25, Math.log(inf.handoverZoom)));
  const logSum = logSpans.reduce((a, b) => a + b, 0);

  const segTimes = [0];
  const segHolds = [];
  for (let k = 0; k < N; k++) {
    const hDur = clamp(C.worlds[k].screenHold ?? 0, 0, 2.5);
    const mDur = (logSpans[k] / logSum) * moveBudget;
    segHolds.push(hDur);
    segTimes.push(segTimes[k] + hDur + mDur);
  }

  const tWrapped = C.loop ? (((gTime % D) + D) % D) : clamp(gTime, 0, D - 1e-6);
  let activeIdx = 0;
  for (let k = 0; k < N; k++) {
    if (tWrapped >= segTimes[k] && tWrapped < segTimes[k + 1]) {
      activeIdx = k;
      break;
    }
  }
  const segT0 = segTimes[activeIdx];
  const segHold = segHolds[activeIdx];
  const segDur = Math.max(1e-5, segTimes[activeIdx + 1] - segT0);
  const segMoveDur = Math.max(1e-5, segDur - segHold);
  const localT = tWrapped - segT0;

  // During screenHold (product screen capture): gentle continuous slow push (never static!)
  const inHold = localT < segHold;
  const holdProg = segHold > 0.001 ? clamp(localT / segHold, 0, 1) : 1;
  const pLin = inHold ? 0 : clamp((localT - segHold) / segMoveDur, 0, 1);

  const beatHz = Math.max(0.25, (C.bpm || 120) / 60);
  const beatAmt = clamp(C.beatPulse ?? 0.05, 0, 0.12);
  const beatOffset = (Math.sin(2 * Math.PI * beatHz * gTime) / (2 * Math.PI * beatHz * segMoveDur)) * beatAmt;
  const u = inHold ? 0 : clamp(pLin + beatOffset * Math.sin(Math.PI * pLin), 0, 1);

  const hostWorld = C.worlds[activeIdx];
  const hostInfo = infos[activeIdx];
  const rest = hostInfo.rest;
  const S_end = hostInfo.handoverZoom;

  // Exact Fixed-Point Exponential Zoom Camera:
  // Maps host rest rect [cx-r .. cx+r, cy-r .. cy+r] EXACTLY onto [0..1, 0..1] at camS = S_end.
  // After a hold the zoom goes on from where the slow push ended, not from 1
  const S_hold = segHold > 0.001 ? Math.min(1.08, S_end) : 1;
  const camS = inHold ? 1 + (S_hold - 1) * holdProg : S_hold * Math.pow(S_end / S_hold, u);
  const F_x = (rest.cx - rest.r) / Math.max(1e-5, 1 - 2 * rest.r);
  const F_y = (rest.cy - rest.r) / Math.max(1e-5, 1 - 2 * rest.r);
  const hostTx = (F_x * (1 - camS)) * W;
  const hostTy = (F_y * (1 - camS)) * H;

  const polyToSvgPath = (pts) =>
    pts.map((p, i) => `${i === 0 ? "M" : "L"}${(p[0] * W).toFixed(2)},${(p[1] * H).toFixed(2)}`).join(" ") + " Z";
  const polyToCssClip = (pts) =>
    `polygon(${pts.map((p) => `${(p[0] * 100).toFixed(3)}% ${(p[1] * 100).toFixed(3)}%`).join(", ")})`;

  // --- Single Real Extended Photo Element (ZERO mirroring, ZERO CSS blur, ZERO repeated subjects!) ---
  const renderWorldPhoto = (world, url) => {
    if (!url) {
      return (
        <div style={{
          position: "absolute", inset: 0,
          background: `radial-gradient(circle at 50% 48%, ${rgba(C.accent, 0.35)} 0%, ${world.fallbackColor || "#121722"} 68%)`,
        }} />
      );
    }
    const r = world.extRect || [0, 0, 1, 1];
    return (
      <img
        key={`img_${world.id}`}
        src={url}
        style={{
          position: "absolute",
          left: (r[0] * W).toFixed(2) + "px",
          top: (r[1] * H).toFixed(2) + "px",
          width: (r[2] * W).toFixed(2) + "px",
          height: (r[3] * H).toFixed(2) + "px",
          objectFit: "cover",
          display: "block",
        }}
      />
    );
  };

  // --- Lightweight Micro-life (mounted only on host) ---
  const renderLife = (world, worldIdx, fadeOpacity) => {
    const kind = world.life || "none";
    const col = world.lifeColor || C.accent;
    const amt = clamp(world.lifeIntensity ?? 0.6, 0, 1) * fadeOpacity;
    if (kind === "none" || amt < 0.02) return null;

    if (kind === "lights") {
      return (
        <div style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
          {[0,1,2,3,4,5,6,7,8,9,10,11].map((i) => {
            const px = 8 + hash(worldIdx * 97 + i * 13) * 84;
            const py = 8 + hash(worldIdx * 53 + i * 29) * 84;
            const sz = (0.007 + hash(worldIdx * 17 + i * 7) * 0.011) * unit;
            const pulse = 0.3 + 0.7 * Math.pow(0.5 + 0.5 * Math.sin(gTime * (1.8 + hash(i) * 2.0) + i), 2);
            return (
              <div key={`l${i}`} style={{
                position: "absolute", left: `${px}%`, top: `${py}%`,
                width: sz, height: sz, borderRadius: "50%",
                transform: "translate(-50%,-50%)",
                background: rgba(col, pulse * 0.7 * amt),
                boxShadow: `0 0 ${sz * 2.0}px ${rgba(col, pulse * 0.55 * amt)}`,
              }} />
            );
          })}
        </div>
      );
    }
    if (kind === "bokeh") {
      return (
        <div style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
          {[0,1,2,3,4,5,6,7].map((i) => {
            const bx = 6 + hash(worldIdx * 31 + i * 19) * 88;
            const by = 18 + hash(worldIdx * 61 + i * 11) * 56;
            const sz = (0.026 + hash(i * 19) * 0.04) * unit;
            const pulse = 0.35 + 0.65 * (0.5 + 0.5 * Math.sin(gTime * 1.2 + i));
            return (
              <div key={`b${i}`} style={{
                position: "absolute", left: `${bx + Math.sin(gTime * 0.8 + i) * 0.7}%`, top: `${by}%`,
                width: sz, height: sz, borderRadius: "50%",
                transform: "translate(-50%,-50%)",
                background: `radial-gradient(circle, ${rgba(col, 0.44 * pulse * amt)} 0%, ${rgba(col, 0)} 72%)`,
              }} />
            );
          })}
        </div>
      );
    }
    if (kind === "candle") {
      const f = 0.86 + 0.14 * Math.sin(gTime * 13.7 + worldIdx) * Math.cos(gTime * 7.3);
      return (
        <div style={{
          position: "absolute", inset: 0, pointerEvents: "none",
          background: `radial-gradient(circle at 46% 36%, ${rgba(col, 0.18 * f * amt)} 0%, ${rgba(col, 0)} 48%)`,
        }} />
      );
    }
    if (kind === "dust") {
      return (
        <div style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
          {[0,1,2,3,4,5].map((i) => {
            const dx = (hash(worldIdx * 43 + i * 17) * 90 + 5 + Math.sin(gTime * 0.6 + i) * 2.5);
            const dy = (hash(worldIdx * 71 + i * 23) * 90 + 5 - ((gTime * 1.8) % 6));
            const sz = (0.005 + hash(i * 11) * 0.008) * unit;
            return (
              <div key={`d${i}`} style={{
                position: "absolute", left: `${dx}%`, top: `${dy}%`,
                width: sz, height: sz, borderRadius: "50%",
                background: rgba(col, 0.42 * amt),
              }} />
            );
          })}
        </div>
      );
    }
    if (kind === "steam") {
      return (
        <div style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
          {[0,1,2,3,4].map((i) => {
            const cyc = (gTime * (0.28 + i * 0.03) + i * 0.2) % 1;
            const al = Math.sin(Math.PI * cyc) * 0.22 * amt;
            return (
              <div key={`st${i}`} style={{
                position: "absolute",
                left: `${44 + (i - 2) * 5 + Math.sin(gTime * 1.4 + i) * 2.5}%`,
                top: `${62 - cyc * 38}%`,
                width: unit * (0.18 + cyc * 0.2), height: unit * (0.26 + cyc * 0.28),
                borderRadius: "50%", transform: "translate(-50%,-50%)",
                background: `radial-gradient(ellipse, ${rgba(col, al)} 0%, ${rgba(col, 0)} 74%)`,
              }} />
            );
          })}
        </div>
      );
    }
    if (kind === "rain") {
      return (
        <div style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
          {[0,1,2,3,4,5,6,7,8,9].map((i) => {
            const spd = 1.6 + hash(i * 29) * 1.2;
            const yPct = (((gTime * spd + hash(i * 71)) % 1.3) - 0.15) * 100;
            return (
              <div key={`rn${i}`} style={{
                position: "absolute", left: `${hash(i * 43 + 7) * 100}%`, top: `${yPct}%`,
                width: Math.max(1.5, unit * 0.002), height: unit * 0.06,
                transform: "rotate(10deg)",
                background: `linear-gradient(180deg, ${rgba(col, 0)}, ${rgba(col, 0.28 * amt)}, ${rgba(col, 0)})`,
              }} />
            );
          })}
        </div>
      );
    }
    if (kind === "water") {
      return (
        <div style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
          {[0,1,2].map((i) => {
            const p = (gTime * 0.42 + i / 3) % 1;
            const rx = unit * (0.14 + p * 0.36);
            return (
              <div key={`wr${i}`} style={{
                position: "absolute", left: "50%", top: "28%",
                width: rx, height: rx * 0.65, borderRadius: "50%",
                transform: "translate(-50%,-50%)",
                border: `${Math.max(1.5, unit * 0.0025)}px solid ${rgba(col, Math.sin(Math.PI * p) * 0.22 * amt)}`,
              }} />
            );
          })}
        </div>
      );
    }
    if (kind === "iris") {
      const pulse = 0.72 + 0.28 * Math.sin(gTime * 2.2);
      return (
        <div style={{
          position: "absolute", left: "58%", top: "47%",
          width: unit * 0.075, height: unit * 0.042, borderRadius: "50%",
          transform: "translate(-50%,-50%) rotate(-18deg)",
          background: `radial-gradient(ellipse, ${rgba(col, 0.40 * pulse * amt)} 0%, ${rgba(col, 0)} 74%)`,
          pointerEvents: "none",
        }} />
      );
    }
    if (kind === "glare") {
      const shift = ((gTime * 0.28) % 1.4) - 0.2;
      return (
        <div style={{
          position: "absolute", inset: 0, pointerEvents: "none",
          background: `linear-gradient(122deg, ${rgba(col, 0)} ${(shift - 0.16) * 100}%, ${rgba(col, 0.09 * amt)} ${shift * 100}%, ${rgba(col, 0)} ${(shift + 0.16) * 100}%)`,
        }} />
      );
    }
    return null;
  };

  // --- Liquid ripple overlay sitting strictly inside the rigid contour for coffee/puddle ---
  const renderLiquidRipples = (mode, strength) => {
    if (!mode || mode === "none" || strength < 0.02) return null;
    const col = mode === "puddle" ? "#FF9AB2" : "#E8C39C";
    return (
      <div style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
        {[0, 1, 2, 3].map((i) => {
          const cyc = (gTime * (mode === "puddle" ? 0.54 : 0.32) + i * 0.25) % 1;
          const rad = 22 + cyc * 95;
          return (
            <div key={`rp${i}`} style={{
              position: "absolute", left: "50%", top: "50%",
              width: `${rad}%`, height: `${rad * 0.62}%`, borderRadius: "50%",
              transform: "translate(-50%,-50%)",
              border: `${Math.max(1.5, unit * 0.003)}px solid ${rgba(col, Math.sin(Math.PI * cyc) * 0.24 * strength)}`,
            }} />
          );
        })}
      </div>
    );
  };

  // --- Recursive Rigid-Contour Renderer (recurses up to depth 3 so nested screens stay populated!) ---
  const renderHoleNested = (depth, worldIdx, parentScale) => {
    if (depth >= 4) return null;
    const idx = worldIdx % N;
    if (!C.loop && worldIdx >= N) return null;
    const world = C.worlds[idx];
    const info = infos[idx];
    const nextIdx = (idx + 1) % N;
    const nextWorld = (!C.loop && idx + 1 >= N) ? null : C.worlds[nextIdx];
    const nextUrl = nextWorld && assets && nextWorld.asset && assets[nextWorld.asset] ? assets[nextWorld.asset].url : null;
    const hostUrl = assets && world.asset && assets[world.asset] ? assets[world.asset].url : null;

    const svgPath = polyToSvgPath(info.rest.pts);
    const cssClip = polyToCssClip(info.rest.pts);
    const r = info.rest.r;
    const childLeft = (info.rest.cx - r) * W;
    const childTop = (info.rest.cy - r) * H;
    const childScale = 2 * r;
    const nextApproxScale = parentScale * childScale;

    // Delayed soft reveal for real app screens: keep screen untouched during hold / until hole reaches revealAtWidth.
    // Inside its host the screen is still untouched too, so nothing vanishes at the handover.
    let childOpacity = depth > 0 && (world.revealAtWidth ?? 0) > 0 ? 0.0 : 1.0;
    if (depth === 0 && (world.revealAtWidth ?? 0) > 0) {
      const targetW = clamp(world.revealAtWidth, 0.05, 0.95);
      const revDur = Math.max(0.08, world.revealDur ?? 0.40);
      const sReveal = targetW / Math.max(1e-5, info.holeFracW);
      const uReveal = clamp(Math.log(Math.max(S_hold, sReveal) / S_hold) / Math.max(1e-5, Math.log(S_end / S_hold)), 0, 0.95);
      const tRevealStart = segT0 + segHold + uReveal * segMoveDur;
      if (inHold) {
        childOpacity = 0.0;
      } else {
        childOpacity = smoothstep(tRevealStart, tRevealStart + revDur, tWrapped);
      }
    }

    const reflectFade = depth === 0 && world.reflectMode ? (1 - smoothstep(0.18, 0.78, u)) : 0;
    const rimAlpha = clamp(C.rimShadow ?? 0.42, 0, 0.85) * (world.screenSharp ? 0.35 : 1.0) * childOpacity;
    const grandNode = (depth < 3 && nextWorld && nextUrl && (depth < 1 || nextApproxScale >= 0.012))
      ? renderHoleNested(depth + 1, nextIdx, nextApproxScale)
      : null;

    return (
      <div key={`w_${idx}_d${depth}`} style={{ position: "relative", width: W, height: H, overflow: depth === 0 ? "hidden" : "visible" }}>
        {/* Host photo using exact `extRect` (matches depth=1 pixel-for-pixel at handover!) */}
        {renderWorldPhoto(world, hostUrl)}

        {/* Host micro-life */}
        {depth === 0 && renderLife(world, idx, 1.0)}

        {/* Next world clipped RIGIDLY to the host's exact opening contour (deterministic CSS clip-path, zero mask cache!) */}
        {nextWorld && childOpacity > 0.005 && (
          <div key={`m_${idx}_d${depth}`} style={{
            position: "absolute", inset: 0, pointerEvents: "none",
            clipPath: cssClip,
            WebkitClipPath: cssClip,
            opacity: childOpacity,
          }}>
            <div style={{
              position: "absolute",
              left: childLeft,
              top: childTop,
              width: W,
              height: H,
              transformOrigin: "0 0",
              transform: `scale(${childScale.toFixed(6)})`,
            }}>
              {grandNode ? grandNode : renderWorldPhoto(nextWorld, nextUrl)}
              {reflectFade > 0.02 && renderLiquidRipples(world.reflectMode, reflectFade)}
            </div>
          </div>
        )}

        {/* Subtle physical rim shadow clipped strictly INSIDE the contour opening (zero bleed onto bright bezels!) */}
        {nextWorld && rimAlpha > 0.02 && (
          <div key={`rim_${idx}_d${depth}`} style={{
            position: "absolute", inset: 0, pointerEvents: "none",
            clipPath: cssClip,
            WebkitClipPath: cssClip,
          }}>
            <svg width={W} height={H} viewBox={`0 0 ${W} ${H}`} style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
              <path
                d={svgPath}
                fill="none"
                style={{
                  stroke: `rgba(0,0,0,${(rimAlpha * 0.28).toFixed(3)})`,
                  strokeWidth: Math.max(8, unit * 0.018),
                  strokeLinejoin: "round",
                }}
              />
              <path
                d={svgPath}
                fill="none"
                style={{
                  stroke: `rgba(0,0,0,${(rimAlpha * 0.42).toFixed(3)})`,
                  strokeWidth: Math.max(5, unit * 0.010),
                  strokeLinejoin: "round",
                }}
              />
              <path
                d={svgPath}
                fill="none"
                style={{
                  stroke: `rgba(0,0,0,${(rimAlpha * 0.52).toFixed(3)})`,
                  strokeWidth: Math.max(2.5, unit * 0.0045),
                  strokeLinejoin: "round",
                }}
              />
            </svg>
          </div>
        )}

        {/* Debug proof contour (magenta): OFF in final render */}
        {C.debugContour && depth === 0 && (
          <svg width={W} height={H} viewBox={`0 0 ${W} ${H}`} style={{ position: "absolute", inset: 0, pointerEvents: "none" }}>
            <path d={svgPath} fill="none" style={{ stroke: "#FF00FF", strokeWidth: 4 }} />
          </svg>
        )}
      </div>
    );
  };

  // --- Foreground Parallax Cutout ONLY for current host world ---
  const fgUrl = hostWorld.fgAsset && assets && assets[hostWorld.fgAsset] ? assets[hostWorld.fgAsset].url : null;
  const fgNode = (() => {
    if (!fgUrl) return null;
    const fgDepth = clamp(hostWorld.fgDepth ?? 1.22, 1.08, 1.45);
    const fgScale = Math.pow(camS, fgDepth);
    const fgTx = F_x * (1 - fgScale) * W;
    const fgTy = F_y * (1 - fgScale) * H;
    const fgOpacity = (1 - smoothstep(0.45, 0.88, u)) * 0.96;
    if (fgOpacity < 0.02) return null;
    return (
      <div
        key={`fg_${activeIdx}`}
        style={{
          position: "absolute", left: 0, top: 0, width: W, height: H,
          transformOrigin: "0 0",
          transform: `translate(${fgTx.toFixed(2)}px, ${fgTy.toFixed(2)}px) scale(${fgScale.toFixed(5)})`,
          zIndex: 30, opacity: fgOpacity, pointerEvents: "none",
        }}
      >
        <img src={fgUrl} style={{ width: "100%", height: "100%", objectFit: "cover", display: "block" }} />
      </div>
    );
  })();

  const vigAlpha = C.mood === "daylight" ? C.vignette * 0.36 : C.vignette;
  const grainX = Math.floor(hash(frameNum * 17.3) * 180);
  const grainY = Math.floor(hash(frameNum * 41.7) * 180);
  const safeTop = isPortrait ? H * 0.075 : H * 0.07;
  const safeSide = isPortrait ? W * 0.075 : W * 0.055;
  const labelAlpha = C.showLabels ? (smoothstep(0.06, 0.22, pLin) * (1 - smoothstep(0.56, 0.78, pLin))) : 0;

  return (
    <div style={{
      position: "relative", width: W, height: H, overflow: "hidden",
      background: C.mood === "daylight" ? "#1A2218" : "#07090F",
      fontFamily: `${C.labelFont || "Inter"}, Inter, sans-serif`,
    }}>
      <div style={{
        position: "absolute", left: 0, top: 0, width: W, height: H,
        transformOrigin: "0 0",
        transform: `translate(${hostTx.toFixed(2)}px, ${hostTy.toFixed(2)}px) scale(${camS.toFixed(6)})`,
        zIndex: 10,
      }}>
        {renderHoleNested(0, activeIdx, camS)}
      </div>

      {fgNode}

      <div style={{
        position: "absolute", inset: 0, zIndex: 60, pointerEvents: "none",
        background: `radial-gradient(ellipse 80% 76% at 50% 50%, rgba(0,0,0,0) 52%, rgba(4,6,12,${(vigAlpha * 0.50).toFixed(3)}) 86%, rgba(2,3,8,${(vigAlpha * 0.95).toFixed(3)}) 100%)`,
      }} />

      {(C.grain ?? 0) > 0.004 && (
        <div style={{
          position: "absolute", inset: -200, zIndex: 65, pointerEvents: "none",
          opacity: clamp(C.grain, 0, 0.08),
          transform: `translate(${grainX}px, ${grainY}px)`,
          backgroundImage: `radial-gradient(rgba(255,255,255,0.45) 1px, transparent 0), radial-gradient(rgba(0,0,0,0.52) 1px, transparent 0)`,
          backgroundSize: "9px 9px, 7px 7px",
          backgroundPosition: "0 0, 4px 3px",
        }} />
      )}

      {labelAlpha > 0.01 && hostWorld.label && (
        <div style={{
          position: "absolute", top: safeTop, left: safeSide, right: safeSide,
          zIndex: 80, pointerEvents: "none", display: "flex", justifyContent: "flex-start",
          opacity: labelAlpha,
        }}>
          <div style={{
            display: "flex", alignItems: "center", gap: unit * 0.014,
            padding: `${Math.round(unit * 0.010)}px ${Math.round(unit * 0.020)}px`,
            borderRadius: 999, background: "rgba(8, 10, 16, 0.44)", border: "1px solid rgba(255,255,255,0.16)",
          }}>
            <div style={{ width: Math.max(6, unit * 0.011), height: Math.max(6, unit * 0.011), borderRadius: "50%", background: C.accent }} />
            <span style={{ color: C.labelColor, fontSize: Math.round(unit * 0.028), fontWeight: 600, letterSpacing: "0.14em" }}>{hostWorld.label}</span>
          </div>
        </div>
      )}

      {/* Optional end mark overlay (any viewBox, name, one short line, <= 2.0 s, gone before loop point) */}
      {(() => {
        const em = C.endMark;
        if (!em || (!em.name && !em.svg && !em.tagline)) return null;
        const emDur = clamp(em.duration ?? 1.8, 0.4, 2.0);
        const leadOut = C.loop ? clamp(em.leadOut ?? 0.15, 0.05, 0.6) : 0.0;
        const emEnd = Math.max(emDur, D - leadOut);
        const emStart = Math.max(0, emEnd - emDur);
        if (tWrapped < emStart || tWrapped > emEnd) return null;
        const emIn = smoothstep(emStart, emStart + Math.min(0.28, emDur * 0.25), tWrapped);
        const emOut = C.loop ? (1 - smoothstep(emEnd - Math.min(0.28, emDur * 0.25), emEnd, tWrapped)) : 1;
        const emAlpha = emIn * emOut;
        if (emAlpha < 0.01) return null;
        const vb = String(em.viewBox || "0 0 100 100").trim().split(/[\s,]+/).map(Number);
        const vbW = vb.length === 4 && vb[2] > 0 ? vb[2] : 100;
        const vbH = vb.length === 4 && vb[3] > 0 ? vb[3] : 100;
        const maxMarkH = unit * 0.12;
        const maxMarkW = W * 0.42;
        const markScale = Math.min(maxMarkW / vbW, maxMarkH / vbH);
        const markW = Math.round(vbW * markScale);
        const markH = Math.round(vbH * markScale);
        return (
          <div style={{
            position: "absolute",
            left: isPortrait ? W * 0.08 : W * 0.08,
            right: isPortrait ? W * 0.14 : W * 0.08,
            top: isPortrait ? H * 0.12 : H * 0.10,
            bottom: isPortrait ? H * 0.22 : H * 0.10,
            zIndex: 90, pointerEvents: "none",
            display: "flex", flexDirection: "column", alignItems: "center", justifyContent: "center",
            gap: Math.round(unit * 0.022),
            opacity: emAlpha,
            transform: `translateY(${((1 - emIn) * unit * 0.018).toFixed(1)}px)`,
            fontFamily: `${em.font || C.labelFont || "Inter"}, Inter, sans-serif`,
          }}>
            <div style={{
              position: "absolute", inset: -Math.round(unit * 0.08), zIndex: -1,
              background: `radial-gradient(ellipse 68% 48% at 50% 50%, rgba(6,8,14,0.68) 0%, rgba(6,8,14,0.0) 76%)`,
            }} />
            {em.svg && (
              <svg width={markW} height={markH} viewBox={em.viewBox || "0 0 100 100"} dangerouslySetInnerHTML={{ __html: em.svg }} />
            )}
            {em.name && (
              <div style={{
                color: em.color || C.labelColor || "#FFFFFF",
                fontSize: Math.round(unit * 0.072),
                fontWeight: 700,
                letterSpacing: "0.14em",
                textAlign: "center",
                lineHeight: 1.08,
              }}>{em.name}</div>
            )}
            {em.tagline && (
              <div style={{
                color: em.accent || C.accent || "#F5B971",
                fontSize: Math.round(unit * 0.032),
                fontWeight: 500,
                letterSpacing: "0.06em",
                textAlign: "center",
                lineHeight: 1.25,
              }}>{em.tagline}</div>
            )}
          </div>
        );
      })()}
    </div>
  );
}
