// Motion design reel — Scene 04 (DEPTH): center red square turns into a 3D editorial cube on royal
// blue, splits into 8 sub-cubes, twists 3 layers with adaptive MotionBlur, and bursts at the camera
// so a dark inner piece fills the frame into Scene 05 while outer sub-cubes fly past the edges.
// Works at 1920x1080 and 1080x1920. Edit CONFIG only.
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, width, height, fps = 60 }) {
  const CONFIG = {
    duration: 1.55,
    background: "#1b35f5",
    frontColor: "#fe4a1d",
    rightColor: "#feaec9",
    topColor: "#efe9dd",
    accentColor: "#ffc928",
    coreColor: "#0e0d10",
    twists: 3,
    seed: 1,
  };

  const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
  const easeInOutCubic = (x) => {
    const t = clamp(x);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };
  const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -10 * clamp(x)));
  const easeInCubic = (x) => Math.pow(clamp(x), 3);
  const easeInExpo = (x) => (x <= 0 ? 0 : Math.pow(2, 10 * (clamp(x) - 1)));
  const hash = (n) => {
    let h = (n ^ (CONFIG.seed * 1597334677)) >>> 0;
    h = Math.imul(h ^ (h >>> 15), 2246822507) >>> 0;
    return ((h ^ (h >>> 13)) >>> 0) / 4294967295;
  };

  const D = Math.max(0.1, CONFIG.duration);
  const u = clamp(time / D);
  const minDim = Math.min(width, height);
  const cx = width * 0.5;
  const cy = height * 0.5;
  const focal = minDim * 1.18;
  const camDist = 5.4;
  const twists = Math.max(1, Math.min(4, Math.round(CONFIG.twists)));

  const rotX = (p, a) => { const c = Math.cos(a), s = Math.sin(a); return [p[0], p[1] * c - p[2] * s, p[1] * s + p[2] * c]; };
  const rotY = (p, a) => { const c = Math.cos(a), s = Math.sin(a); return [p[0] * c + p[2] * s, p[1], -p[0] * s + p[2] * c]; };
  const rotZ = (p, a) => { const c = Math.cos(a), s = Math.sin(a); return [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]]; };

  const subDefs = [];
  for (const sx of [-1, 1]) for (const sy of [-1, 1]) for (const sz of [-1, 1]) subDefs.push({ sx, sy, sz });

  const cubeFaces = [
    { v: [[-1,-1,1],[1,-1,1],[1,1,1],[-1,1,1]], dir: "pz" },
    { v: [[1,-1,-1],[-1,-1,-1],[-1,1,-1],[1,1,-1]], dir: "nz" },
    { v: [[1,-1,1],[1,-1,-1],[1,1,-1],[1,1,1]], dir: "px" },
    { v: [[-1,-1,-1],[-1,-1,1],[-1,1,1],[-1,1,-1]], dir: "nx" },
    { v: [[-1,-1,-1],[1,-1,-1],[1,-1,1],[-1,-1,1]], dir: "ny" },
    { v: [[-1,1,1],[1,1,1],[1,1,-1],[-1,1,-1]], dir: "py" },
  ];

  const twistStart = 0.35;
  const twistSpan = 0.35 / twists;
  const burstStart = 0.70;

  const projectBox = (polys, keyPrefix, transformPt, colorForDir, allowNear) => {
    for (let fIdx = 0; fIdx < cubeFaces.length; fIdx++) {
      const face = cubeFaces[fIdx];
      const world = face.v.map(transformPt);
      const e1 = [world[1][0] - world[0][0], world[1][1] - world[0][1], world[1][2] - world[0][2]];
      const e2 = [world[2][0] - world[0][0], world[2][1] - world[0][1], world[2][2] - world[0][2]];
      const nx = e1[1] * e2[2] - e1[2] * e2[1];
      const ny = e1[2] * e2[0] - e1[0] * e2[2];
      const nz = e1[0] * e2[1] - e1[1] * e2[0];
      const avgZ = (world[0][2] + world[1][2] + world[2][2] + world[3][2]) * 0.25;
      const avgX = (world[0][0] + world[1][0] + world[2][0] + world[3][0]) * 0.25;
      const avgY = (world[0][1] + world[1][1] + world[2][1] + world[3][1]) * 0.25;
      const minDz = allowNear ? 0.06 : 0.22;
      if (nx * -avgX + ny * -avgY + nz * (camDist - avgZ) <= 0) continue;
      if (camDist - avgZ < minDz) continue;

      const proj = world.map((pt) => {
        const dz = Math.max(0.06, camDist - pt[2]);
        const s = focal / dz;
        return `${(cx + pt[0] * s).toFixed(1)},${(cy + pt[1] * s).toFixed(1)}`;
      });
      polys.push({ key: `${keyPrefix}-${fIdx}`, z: avgZ, points: proj.join(" "), color: colorForDir(face.dir) });
    }
  };

  const renderCube = (tSec) => {
    const tu = clamp(tSec / D);
    const pTurn = easeInOutCubic(tu / 0.24);
    const pSplit = easeOutExpo((tu - 0.24) / 0.12);
    const burstRaw = clamp((tu - burstStart) / (1 - burstStart));
    const pBurst = easeInCubic(burstRaw);

    const globalRotY = -0.58 * pTurn - 0.18 * clamp((tu - 0.24) / 0.48);
    const globalRotX = -0.42 * pTurn - 0.08 * Math.sin(tu * Math.PI);
    const globalRotZ = 0.05 * (1 - pTurn);
    const gap = pSplit > 0.03 ? 0.085 * pSplit : 0;
    const half = 0.52;
    const baseScale = 0.96 + 0.08 * pTurn;
    const polys = [];

    // Inner dark core cube: revealed as the 8 pieces separate, then rockets straight at the camera lens
    // staying strictly in front of camDist so it never culls and physically engulfs the viewport into Scene 05!
    if (burstRaw > 0.02) {
      const coreP = easeInCubic(clamp(burstRaw / 0.92));
      const coreHalf = 0.48 + coreP * 1.05;
      const coreZ = -0.25 + coreP * (camDist - coreHalf - 0.56);
      const coreSpinX = 0.32 + burstRaw * 0.44;
      const coreSpinY = -0.48 + burstRaw * 0.36;
      const coreSpinZ = 0.46 + burstRaw * 0.32;
      projectBox(
        polys,
        "core",
        (vLocal) => {
          let p = [vLocal[0] * coreHalf, vLocal[1] * coreHalf, vLocal[2] * coreHalf];
          p = rotX(p, coreSpinX);
          p = rotY(p, coreSpinY);
          p = rotZ(p, coreSpinZ);
          return [p[0] - 0.05 * burstRaw, p[1] + 0.04 * burstRaw, p[2] + coreZ];
        },
        () => CONFIG.coreColor,
        true
      );
    }

    // 8 outer sub-cubes: fly radially outward AND forward toward the camera edges with strong tumble!
    for (let idx = 0; idx < subDefs.length; idx++) {
      const sub = subDefs[idx];
      const center = [sub.sx * (half + gap), sub.sy * (half + gap), sub.sz * (half + gap)];
      const localAngles = [];
      let gx = sub.sx, gy = sub.sy, gz = sub.sz;

      for (let tw = 0; tw < twists; tw++) {
        const tp = easeInOutCubic((tu - (twistStart + tw * twistSpan)) / (twistSpan * 0.86));
        if (tp <= 0) continue;
        const axis = tw % 3;
        if (axis === 0 && gy < 0) {
          localAngles.push(["y", tp * Math.PI * 0.5]);
          if (tp >= 0.999) { const nx = gz; gz = -gx; gx = nx; }
        } else if (axis === 1 && gx > 0) {
          localAngles.push(["x", tp * Math.PI * 0.5]);
          if (tp >= 0.999) { const ny = -gz; gz = gy; gy = ny; }
        } else if (axis === 2 && gz > 0) {
          localAngles.push(["z", tp * Math.PI * 0.5]);
          if (tp >= 0.999) { const nx = -gy; gy = gx; gx = nx; }
        }
      }

      // Choreograph radial fly-past: pieces accelerate outward past frame edges and toward the camera lens
      const isRightForeground = sub.sx > 0 && sub.sy < 0 && sub.sz > 0;
      const isLeftForeground = sub.sx < 0 && sub.sy < 0 && sub.sz > 0;
      const radialSpeed = isRightForeground ? 1.15 : isLeftForeground ? 2.15 : 3.2 + hash(idx * 13 + 3) * 1.4;
      const zPush = isRightForeground ? 2.65 : isLeftForeground ? 3.25 : (sub.sz > 0 ? 3.2 : 1.6) + hash(idx * 19 + 5) * 0.9;
      const burstSpin = pBurst * (isRightForeground ? 0.55 : 1.1 + hash(idx * 29 + 7) * 1.4);

      const burstOffset = [
        sub.sx * pBurst * radialSpeed * (isRightForeground ? 1.05 : 1.32),
        sub.sy * pBurst * radialSpeed * (isRightForeground ? 0.42 : 0.95),
        pBurst * zPush,
      ];

      const transformPt = (vLocal) => {
        const subFit = pSplit > 0.03 ? 0.96 : 1.002;
        let p = [center[0] + vLocal[0] * half * subFit, center[1] + vLocal[1] * half * subFit, center[2] + vLocal[2] * half * subFit];
        if (pBurst > 0) {
          let rel = [p[0] - center[0], p[1] - center[1], p[2] - center[2]];
          rel = rotX(rel, burstSpin * sub.sx);
          rel = rotY(rel, burstSpin * sub.sy);
          p = [center[0] + rel[0], center[1] + rel[1], center[2] + rel[2]];
        }
        for (const [ax, ang] of localAngles) {
          if (ax === "x") p = rotX(p, ang);
          else if (ax === "y") p = rotY(p, ang);
          else p = rotZ(p, ang);
        }
        p = [p[0] * baseScale, p[1] * baseScale, p[2] * baseScale];
        p = rotZ(p, globalRotZ);
        p = rotY(p, globalRotY);
        p = rotX(p, globalRotX);
        // Apply camera-space burst so outer pieces fly cleanly toward camera edges around the dark core
        return [p[0] + burstOffset[0], p[1] + burstOffset[1], p[2] + burstOffset[2]];
      };

      projectBox(
        polys,
        `p-${idx}`,
        transformPt,
        (dir) => {
          if (dir === "pz" && sub.sz > 0) return CONFIG.frontColor;
          if (dir === "px" && sub.sx > 0) return CONFIG.rightColor;
          if (dir === "ny" && sub.sy < 0) return CONFIG.topColor;
          if (dir === "py" && sub.sy > 0) return CONFIG.accentColor;
          if (dir === "nx" && sub.sx < 0) return CONFIG.accentColor;
          if (dir === "nz" && sub.sz < 0) return CONFIG.topColor;
          return CONFIG.coreColor;
        },
        false
      );
    }

    polys.sort((a, b) => a.z - b.z);
    // Clean final seal once the dark 3D core fills the viewport (tu > 0.94)
    const seal = easeInExpo((tu - 0.94) / 0.06);

    return (
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", inset: 0 }}>
        {polys.map((p) => (
          <polygon key={p.key} points={p.points} fill={p.color} stroke={CONFIG.coreColor} style={{ strokeWidth: pSplit > 0.04 ? Math.max(0.8, minDim * 0.0022) : 0, strokeLinejoin: "round" }} />
        ))}
        {seal > 0.01 && <rect width={width} height={height} fill={CONFIG.coreColor} opacity={seal} />}
      </svg>
    );
  };

  // Speed-adaptive motion blur: 24 samples + wide 240° shutter on camera burst, 18 on twists, 8 on turn/split, 1 on rest
  const fullDarkEnd = u >= 0.985;
  let samples = 1;
  let shutter = 0;
  if (!fullDarkEnd && u > burstStart) {
    samples = 24;
    shutter = 240;
  } else if (u > twistStart && u <= burstStart) {
    samples = 18;
    shutter = 190;
  } else if (u > 0.02 && u <= twistStart) {
    samples = 8;
    shutter = 130;
  }

  return (
    <div style={{ position: "relative", width, height, overflow: "hidden", background: fullDarkEnd ? CONFIG.coreColor : CONFIG.background }}>
      {!fullDarkEnd && (
        <MotionBlur time={time} fps={fps} shutter={shutter} samples={Math.max(2, samples)} render={renderCube} />
      )}
    </div>
  );
}
