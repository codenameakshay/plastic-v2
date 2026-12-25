#!/usr/bin/env node
/**
 * Deterministic rigid-ball physics solver for the `fair-share` Plastic recipe (Round 2).
 * Zero external dependencies, zero Math.random (seeded mulberry32 PRNG).
 *
 * Supports:
 *   - 2 to 5 vessels of shape: "jar" | "tumbler" | "wine" | "bowl"
 *   - 1.4x larger glazed ceramic balls (default r = 0.123)
 *   - Wider multi-lane ramp (3-4 balls side-by-side) packed for >= 5 s during the flood
 *   - Exact chute curve frames (p, T, R, N) exported so rendered twin rails cradle every ball to the tip
 *   - Per-ball per-frame baked contact AO (Uint8) from neighbor + floor + wall distances
 *   - "wide" (16:9) and "tall" (9:16) ramp & vessel layouts
 *   - Optional valuePrefix / valueSuffix / valuePerBall for etched vessel readouts
 *
 * Usage:
 *   node bake.mjs --config config.json --out baked.json --hits baked.hits.json
 */

import fs from "node:fs";
import path from "node:path";

// ---------- CLI ----------
const args = process.argv.slice(2);
function getArg(name, fallback = null) {
  const i = args.indexOf(name);
  return i >= 0 && i + 1 < args.length ? args[i + 1] : fallback;
}

const configPath = getArg("--config", null);
const outPath = getArg("--out", "baked.json");
const outHitsPath = getArg("--hits", null);

const DEFAULT_CONFIG = {
  seed: 20251225,
  fps: 30,
  duration: 24.0,
  layout: "wide", // "wide" (16:9) | "tall" (9:16)
  vessel: "jar", // "jar" | "tumbler" | "wine" | "bowl"
  wholeLabel: "24 hours",
  unitLabel: "balls",
  valuePrefix: "",
  valueSuffix: "",
  valuePerBall: 1,
  ballRadius: 0.123, // 1.4x bigger than v1 (0.088)
  jarRadius: 0.56,
  jarHeight: 2.02, // tall enough for spotless etched label band above highest 80-ball pile!
  jarFloorY: 0.085,
  jarSpacing: 1.32,
  shares: [
    { label: "SLEEP", count: 80, color: "#3D5BC2" },
    { label: "WORK", count: 80, color: "#CA832F" },
    { label: "TRAVEL", count: 10, color: "#C24937" },
    { label: "FOOD", count: 20, color: "#328A62" },
    { label: "REST", count: 50, color: "#7F52B3" },
  ],
  slowMo: { start: null, end: null, factor: 0.28 }, // video seconds; null follows the slow-motion shot (see autoSlowMo)
  firstBallJar: 0,
  lastBallJar: 4,
  // Release choreography (in SIMULATION seconds; null computes clean fractions of CFG.duration)
  firstBallTime: 0,
  tenStartTime: null,
  tenGap: null,
  equalSeedCount: 0, // optional: drop this many equal balls into every vessel first
  floodStartTime: null,
  floodDuration: null,
  lastBallGapAfterFlood: null,
  // Optional last-ball suspense: hesitate above one vessel before pivoting to real target
  // e.g. { target: 0, hesitateOver: 3, stall: 0.75 }
  lastBall: null,
};

const userCfg = configPath ? JSON.parse(fs.readFileSync(configPath, "utf8")) : {};
const CFG = {
  ...DEFAULT_CONFIG,
  ...userCfg,
  slowMo: { ...DEFAULT_CONFIG.slowMo, ...(userCfg.slowMo || {}) },
};
// Under 12 s there is no time for slow motion unless the config asks for it
const autoSlowMo = CFG.duration >= 12 ? [(11.8 / 24) * CFG.duration, (14.8 / 24) * CFG.duration] : [CFG.duration, CFG.duration + 1];
CFG.slowMo.start ??= autoSlowMo[0];
CFG.slowMo.end ??= autoSlowMo[1];

if (!CFG.shares || CFG.shares.length < 2 || CFG.shares.length > 5) {
  throw new Error("CFG.shares must contain between 2 and 5 vessels.");
}
for (const s of CFG.shares) {
  if (!Number.isInteger(s.count) || s.count < 0) {
    throw new Error(`Share "${s.label}": count must be a whole number of balls (0 or more), not ${JSON.stringify(s.count)}.`);
  }
}

// ---------- Vessel inner profile helper (shared with renderer LatheGeometry!) ----------
function getVesselMetrics(vessel, rBase, hBase, floorY) {
  if (vessel === "tumbler") {
    // Sleek tapered rocks/highball glass: narrower base, gentle outward flare, heavy glass bottom
    const rBot = rBase * 0.84;
    const rTop = rBase * 1.04;
    const fY = Math.max(floorY, 0.13);
    return {
      rAtY: (y) => {
        const u = clamp((y - fY) / Math.max(0.01, hBase - fY), 0, 1);
        return rBot + (rTop - rBot) * u;
      },
      rMax: rTop,
      rBot,
      rTop,
      floorY: fY,
      rimY: hBase,
    };
  }
  if (vessel === "wine") {
    // Stemmed crystal wine glass: slender stem lifts the rounded tulip bowl above table
    const fY = Math.max(floorY, 0.56);
    const rMax = rBase * 1.08;
    return {
      rAtY: (y) => {
        const u = clamp((y - fY) / Math.max(0.01, hBase - fY), 0, 1);
        // Rounded bowl swelling near u=0.38, curving subtly in near rim u=1.0
        if (u < 0.38) {
          const s = Math.sin((u / 0.38) * Math.PI * 0.5);
          return rBase * 0.42 + (rMax - rBase * 0.42) * s;
        }
        const t = (u - 0.38) / 0.62;
        return rMax - (rMax - rBase * 0.88) * (t * t);
      },
      rMax,
      rBot: rBase * 0.42,
      rTop: rBase * 0.88,
      floorY: fY,
      rimY: hBase,
    };
  }
  if (vessel === "bowl") {
    // Wide low-profile flared ceramic/crystal bowl
    const fY = Math.max(floorY, 0.11);
    const hBowl = hBase * 0.72;
    const rMax = rBase * 1.18;
    return {
      rAtY: (y) => {
        const u = clamp((y - fY) / Math.max(0.01, hBowl - fY), 0, 1);
        return rBase * 0.58 + (rMax - rBase * 0.58) * Math.pow(u, 0.62);
      },
      rMax,
      rBot: rBase * 0.58,
      rTop: rMax,
      floorY: fY,
      rimY: hBowl,
    };
  }
  // Default "jar": straight-sided borosilicate apothecary jar
  return {
    rAtY: () => rBase,
    rMax: rBase,
    rBot: rBase,
    rTop: rBase,
    floorY,
    rimY: hBase,
  };
}

// ---------- Seeded PRNG (mulberry32) ----------
function makeRng(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
const rng = makeRng(CFG.seed);

// ---------- Vector helpers ----------
const vadd = (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
const vsub = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const vscale = (a, s) => [a[0] * s, a[1] * s, a[2] * s];
const vdot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const vcross = (a, b) => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
];
const vlen = (a) => Math.hypot(a[0], a[1], a[2]);
const vnorm = (a) => {
  const l = vlen(a);
  return l > 1e-9 ? [a[0] / l, a[1] / l, a[2] / l] : [0, 1, 0];
};
function clamp(x, lo, hi) {
  return x < lo ? lo : x > hi ? hi : x;
}

function catmullRom(p0, p1, p2, p3, t) {
  const t2 = t * t;
  const t3 = t2 * t;
  return [
    0.5 *
      (2 * p1[0] +
        (-p0[0] + p2[0]) * t +
        (2 * p0[0] - 5 * p1[0] + 4 * p2[0] - p3[0]) * t2 +
        (-p0[0] + 3 * p1[0] - 3 * p2[0] + p3[0]) * t3),
    0.5 *
      (2 * p1[1] +
        (-p0[1] + p2[1]) * t +
        (2 * p0[1] - 5 * p1[1] + 4 * p2[1] - p3[1]) * t2 +
        (-p0[1] + 3 * p1[1] - 3 * p2[1] + p3[1]) * t3),
    0.5 *
      (2 * p1[2] +
        (-p0[2] + p2[2]) * t +
        (2 * p0[2] - 5 * p1[2] + 4 * p2[2] - p3[2]) * t2 +
        (-p0[2] + 3 * p1[2] - 3 * p2[2] + p3[2]) * t3),
  ];
}

function sampleSpline(ctrl, n) {
  const pts = [];
  const segs = ctrl.length - 1;
  for (let i = 0; i <= n; i++) {
    const u = (i / n) * segs;
    const seg = Math.min(segs - 1, Math.floor(u));
    const lt = u - seg;
    const p0 = ctrl[Math.max(0, seg - 1)];
    const p1 = ctrl[seg];
    const p2 = ctrl[seg + 1];
    const p3 = ctrl[Math.min(segs, seg + 2)];
    pts.push(catmullRom(p0, p1, p2, p3, lt));
  }
  const arc = [0];
  for (let i = 1; i < pts.length; i++) {
    arc.push(arc[i - 1] + vlen(vsub(pts[i], pts[i - 1])));
  }
  const totalLen = arc[arc.length - 1];
  const samples = [];
  for (let i = 0; i < pts.length; i++) {
    const prev = pts[Math.max(0, i - 1)];
    const next = pts[Math.min(pts.length - 1, i + 1)];
    const T = vnorm(vsub(next, prev));
    // Smooth horizontal right vector perpendicular to T (falls back cleanly for near-vertical drops)
    let R = vcross(T, [0, 1, 0]);
    if (vlen(R) < 0.08) R = [1, 0, 0];
    // For the fanned chutes, keep rails consistently oriented facing +Z so twin rails never twist!
    if (R[2] < 0) R = vscale(R, -1);
    R = vnorm(R);
    const N = vnorm(vcross(R, T));
    // Ensure N always points generally upward/outward on the front side
    samples.push({ p: pts[i], T, R, N, s: arc[i], frac: arc[i] / totalLen });
  }
  return { samples, totalLen };
}

function sampleChuteSpline(ctrl, n) {
  const pts = [];
  const segs = ctrl.length - 1;
  for (let i = 0; i <= n; i++) {
    const u = (i / n) * segs;
    const seg = Math.min(segs - 1, Math.floor(u));
    const lt = u - seg;
    const p0 = ctrl[Math.max(0, seg - 1)];
    const p1 = ctrl[seg];
    const p2 = ctrl[seg + 1];
    const p3 = ctrl[Math.min(segs, seg + 2)];
    pts.push(catmullRom(p0, p1, p2, p3, lt));
  }
  const arc = [0];
  for (let i = 1; i < pts.length; i++) {
    arc.push(arc[i - 1] + vlen(vsub(pts[i], pts[i - 1])));
  }
  const totalLen = arc[arc.length - 1];
  const samples = [];
  for (let i = 0; i < pts.length; i++) {
    const prev = pts[Math.max(0, i - 1)];
    const next = pts[Math.min(pts.length - 1, i + 1)];
    const T = vnorm(vsub(next, prev));
    // Chutes live in XY plane with subtle z stagger per fan lane so outer rails never cross inner balls.
    // Flip N upward whenever N.y < 0 so left-going chutes keep balls riding ON TOP of the twin brass rails!
    const R = [0, 0, 1];
    let N = vnorm(vcross(R, T));
    if (N[1] < 0) N = vscale(N, -1);
    samples.push({ p: pts[i], T, R, N, s: arc[i], frac: arc[i] / totalLen });
  }
  return { samples, totalLen };
}

// ---------- Scene Geometry (shared with renderer) ----------
const nJars = CFG.shares.length;
const isTall = CFG.layout === "tall";
const R_BALL = CFG.ballRadius;

// Support mixed per-share vessels: each share can specify { vessel, r, rimY, floorY }
const vesselSpecs = CFG.shares.map((s) => {
  const vType = s.vessel || CFG.vessel || "jar";
  const rBase = s.r || CFG.jarRadius;
  const hBase = s.rimY || CFG.jarHeight;
  const fBase = s.floorY != null ? s.floorY : CFG.jarFloorY;
  const m = getVesselMetrics(vType, rBase, hBase, fBase);
  return { vessel: vType, rBase, hBase, ...m };
});

// Clean center X positions honoring each vessel's true outer width (uniform CFG.jarSpacing when all match)
const isUniform = vesselSpecs.every(
  (v) => v.vessel === vesselSpecs[0].vessel && Math.abs(v.rMax - vesselSpecs[0].rMax) < 1e-4
);
const jarX = (() => {
  if (isUniform) return CFG.shares.map((_, i) => (i - (nJars - 1) / 2) * CFG.jarSpacing);
  const gap = Math.max(0.14, CFG.jarSpacing - vesselSpecs[0].rMax * 2.0);
  const widths = vesselSpecs.map((v) => v.rMax * 2.0 + 0.05);
  const totalW = widths.reduce((a, b) => a + b, 0) + gap * (nJars - 1);
  let cursor = -totalW * 0.5;
  return widths.map((w) => {
    const cx = cursor + w * 0.5;
    cursor += w + gap;
    return cx;
  });
})();
const jarZ = CFG.shares.map(() => 0.0);
const R_JAR = Math.max(...vesselSpecs.map((v) => v.rMax));
const H_JAR = Math.max(...vesselSpecs.map((v) => v.rimY));
const Y_FLOOR = Math.min(...vesselSpecs.map((v) => v.floorY));
const Y_RIM = H_JAR;

// Resolve default timing as fractions of CFG.duration for ANY film length (6s, 12s, 20s, 24s, 28s)
const dur = CFG.duration;
const resolvedTenStart = CFG.tenStartTime != null ? CFG.tenStartTime : isTall ? dur * 0.09 : dur * 0.144;
const resolvedTenGap = CFG.tenGap != null ? CFG.tenGap : isTall ? Math.min(0.07, (dur * 0.09) / 10) : 0.12;
const resolvedFloodStart = CFG.floodStartTime != null ? CFG.floodStartTime : isTall ? dur * 0.18 : dur * 0.231;
const resolvedFloodDur = CFG.floodDuration != null ? CFG.floodDuration : isTall ? dur * 0.34 : dur * 0.267;
const resolvedLastGap = CFG.lastBallGapAfterFlood != null ? CFG.lastBallGapAfterFlood : isTall ? Math.max(0.22, dur * 0.035) : 1.15;

// Resolve lastBall config (backwards-compatible with CFG.lastBallJar)
const lastCfg = CFG.lastBall || {};
const cfgLastTarget = lastCfg.target != null ? lastCfg.target : CFG.lastBallJar;
const hesitateJar =
  lastCfg.hesitateOver != null && lastCfg.hesitateOver !== cfgLastTarget
    ? clamp(lastCfg.hesitateOver, 0, nJars - 1)
    : null;
const hesitateStall = Math.max(0, lastCfg.stall != null ? lastCfg.stall : 0.72);

const gateY = Math.max(isTall ? 2.95 : 2.85, Y_RIM + 0.80);
const lipY = Y_RIM + 0.24;
const rampLift = Math.max(0, gateY - (isTall ? 2.90 : 2.74));
// Sweeping curved walnut ramp — wide (3-4 chunky ceramic balls side by side!)
// Wide layout hugs curved studio wall; tall layout sweeps straight down from top of phone frame!
const RAMP_CTRL = isTall
  ? [
      [-1.15, 7.60 + rampLift, -1.35],
      [0.95, 6.40 + rampLift, -1.65],
      [1.25, 5.20 + rampLift, -0.95],
      [-0.85, 4.15 + rampLift, -0.55],
      [0.0, 3.22 + rampLift, -0.02],
    ]
  : [
      [-4.10, 5.65 + rampLift, -1.65],
      [-2.95, 5.18 + rampLift, -2.85],
      [-1.10, 4.72 + rampLift, -3.28],
      [0.95, 4.24 + rampLift, -2.92],
      [2.18, 3.74 + rampLift, -1.78],
      [1.62, 3.36 + rampLift, -0.62],
      [0.48, 3.12 + rampLift, -0.14],
      [0.0, 3.02 + rampLift, -0.02],
    ];

const rampHalfMax = isTall ? 0.54 : 0.56;
const rampHalfMin = Math.max(R_BALL + 0.08, 0.21);
const rampWidthAt = (frac) => {
  if (frac < 0.72) return rampHalfMax;
  const t = (frac - 0.72) / 0.28;
  const s = t * t * (3 - 2 * t);
  return rampHalfMax * (1 - s) + rampHalfMin * s;
};

// Ramp spline uses world-up right vector cleanly
function sampleRampSpline(ctrl, n) {
  const pts = [];
  const segs = ctrl.length - 1;
  for (let i = 0; i <= n; i++) {
    const u = (i / n) * segs;
    const seg = Math.min(segs - 1, Math.floor(u));
    const lt = u - seg;
    pts.push(
      catmullRom(
        ctrl[Math.max(0, seg - 1)],
        ctrl[seg],
        ctrl[Math.min(segs, seg + 1)],
        ctrl[Math.min(segs, seg + 2)],
        lt
      )
    );
  }
  const arc = [0];
  for (let i = 1; i < pts.length; i++) arc.push(arc[i - 1] + vlen(vsub(pts[i], pts[i - 1])));
  const totalLen = arc[arc.length - 1];
  const samples = [];
  for (let i = 0; i < pts.length; i++) {
    const prev = pts[Math.max(0, i - 1)];
    const next = pts[Math.min(pts.length - 1, i + 1)];
    const T = vnorm(vsub(next, prev));
    let R = vcross(T, [0, 1, 0]);
    if (vlen(R) < 1e-4) R = [1, 0, 0];
    R = vnorm(R);
    const N = vnorm(vcross(R, T));
    samples.push({ p: pts[i], T, R, N, s: arc[i], frac: arc[i] / totalLen });
  }
  return { samples, totalLen };
}
const RAMP = sampleRampSpline(RAMP_CTRL, 240);

// Fanned twin-brass guide channels with subtle staggered z offset so outer rails never cross inner balls!
const GATE_PIVOT = [0.0, gateY, 0.0];
const CHUTES = jarX.map((jx, i) => {
  const vm = vesselSpecs[i];
  const thisLipY = vm.rimY + 0.24;
  const spreadNorm = (i - (nJars - 1) / 2) / Math.max(1, (nJars - 1) / 2);
  const zMid = (Math.abs(spreadNorm) - 0.5) * 0.14;
  // A rail to a low outer vessel has to pass over any taller vessel on its way
  const innerRim = Math.max(0, ...vesselSpecs.filter((_, k) =>
    Math.sign(jarX[k]) === Math.sign(jx) && Math.abs(jarX[k]) < Math.abs(jx)).map((v) => v.rimY));
  const ctrl = innerRim > vm.rimY + 0.2 ? [
    [0.0, gateY - 0.14, zMid * 0.55],
    [jx * 0.30, gateY - 0.28, zMid],
    [jx * 0.66, innerRim + 0.52, zMid * 0.75],
    [jx * 0.92, innerRim + 0.28, zMid * 0.25],
    [jx, thisLipY, 0.0],
  ] : [
    [0.0, gateY - 0.14, zMid * 0.55],
    [jx * 0.24, gateY - 0.34, zMid],
    [jx * 0.68, lerpLocal(gateY - 0.34, thisLipY + 0.22, 0.56), zMid * 0.75],
    [jx * 0.94, thisLipY + 0.26, zMid * 0.25],
    [jx, thisLipY, 0.0],
  ];
  return sampleChuteSpline(ctrl, 64);
});
function lerpLocal(a, b, t) {
  return a + (b - a) * t;
}

const gateTargetAngles = jarX.map((jx) => {
  const dx = jx * 0.68;
  const dy = lerpLocal(gateY - 0.34, lipY + 0.22, 0.56) - gateY;
  return Math.atan2(dx, -dy);
});

// ---------- Curve lookups ----------
function lookupFrame(curve, s) {
  const ss = clamp(s, 0, curve.totalLen);
  const arr = curve.samples;
  let lo = 0,
    hi = arr.length - 1;
  while (lo + 1 < hi) {
    const mid = (lo + hi) >> 1;
    if (arr[mid].s <= ss) lo = mid;
    else hi = mid;
  }
  const a = arr[lo],
    b = arr[hi];
  const f = b.s > a.s ? (ss - a.s) / (b.s - a.s) : 0;
  return {
    p: [a.p[0] + (b.p[0] - a.p[0]) * f, a.p[1] + (b.p[1] - a.p[1]) * f, a.p[2] + (b.p[2] - a.p[2]) * f],
    T: vnorm([a.T[0] + (b.T[0] - a.T[0]) * f, a.T[1] + (b.T[1] - a.T[1]) * f, a.T[2] + (b.T[2] - a.T[2]) * f]),
    R: vnorm([a.R[0] + (b.R[0] - a.R[0]) * f, a.R[1] + (b.R[1] - a.R[1]) * f, a.R[2] + (b.R[2] - a.R[2]) * f]),
    N: vnorm([a.N[0] + (b.N[0] - a.N[0]) * f, a.N[1] + (b.N[1] - a.N[1]) * f, a.N[2] + (b.N[2] - a.N[2]) * f]),
    s: ss,
    frac: ss / curve.totalLen,
  };
}

// ---------- Time-warp: video time -> simulation time ----------
const totalFrames = Math.round(CFG.duration * CFG.fps);
function simTimeForVideoTime(tv) {
  const { start, end, factor } = CFG.slowMo;
  if (tv <= start) return tv;
  if (tv >= end) return start + (end - start) * factor + (tv - end);
  const steps = 64;
  let acc = 0;
  const du = (tv - start) / steps;
  for (let i = 0; i < steps; i++) {
    const x = (i + 0.5) / steps;
    let w = 1;
    if (x < 0.16) w = 0.5 - 0.5 * Math.cos((x / 0.16) * Math.PI);
    else if (x > 0.84) w = 0.5 - 0.5 * Math.cos(((1 - x) / 0.16) * Math.PI);
    acc += (1 - (1 - factor) * w) * du;
  }
  return start + acc;
}
const videoTimeFromSim = [];
for (let f = 0; f <= totalFrames; f++) videoTimeFromSim.push(simTimeForVideoTime(f / CFG.fps));

function simToVideoTime(ts) {
  let lo = 0,
    hi = totalFrames;
  while (lo + 1 < hi) {
    const mid = (lo + hi) >> 1;
    if (videoTimeFromSim[mid] <= ts) lo = mid;
    else hi = mid;
  }
  const s0 = videoTimeFromSim[lo],
    s1 = videoTimeFromSim[hi];
  return (lo + (s1 > s0 ? (ts - s0) / (s1 - s0) : 0)) / CFG.fps;
}

// ---------- Build ordered ball queue ----------
const remaining = CFG.shares.map((s) => s.count);
const totalBalls = remaining.reduce((a, b) => a + b, 0);
const queue = [];

const firstJar = clamp(CFG.firstBallJar, 0, nJars - 1);
if (remaining[firstJar] > 0) {
  queue.push(firstJar);
  remaining[firstJar]--;
}
const lastJar = clamp(cfgLastTarget, 0, nJars - 1);
if (remaining[lastJar] > 0) remaining[lastJar]--;

// Optional equal-seed beat (puts equalSeedCount balls in every vessel first so all shares briefly match!)
const tenQueue = [];
if (CFG.equalSeedCount > 0) {
  for (let round = 0; round < CFG.equalSeedCount; round++) {
    for (let j = 0; j < nJars; j++) {
      if (remaining[j] > 0) {
        tenQueue.push(j);
        remaining[j]--;
      }
    }
  }
} else {
  let guard = 0;
  while (tenQueue.length < 10 && guard < 100) {
    guard++;
    let added = false;
    for (let j = 0; j < nJars && tenQueue.length < 10; j++) {
      if (remaining[j] > 0) {
        tenQueue.push(j);
        remaining[j]--;
        added = true;
      }
    }
    if (!added) break;
  }
}

// Flood: thicker bursts (6-12 matching balls) so ramp stays richly packed & gate reads cleanly!
const floodQueue = [];
const totalRem = () => remaining.reduce((a, b) => a + b, 0);
let prevJar = -1;
while (totalRem() > 0) {
  const weights = remaining.map((c, j) => (j === prevJar ? c * 0.2 : c));
  const wSum = weights.reduce((a, b) => a + b, 0);
  let pick = rng() * wSum;
  let jPick = 0;
  for (let j = 0; j < nJars; j++) {
    pick -= weights[j];
    if (pick <= 0 && remaining[j] > 0) {
      jPick = j;
      break;
    }
  }
  if (remaining[jPick] <= 0) jPick = remaining.findIndex((c) => c > 0);
  const burstMax = Math.min(remaining[jPick], 6 + Math.floor(rng() * 6));
  for (let k = 0; k < burstMax; k++) {
    floodQueue.push(jPick);
    remaining[jPick]--;
  }
  prevJar = jPick;
}

// Release schedule: 2-3 balls released side-by-side in parallel lanes during flood!
const ballSpecs = [];

// Hero Ball #1 (starts early so Shot 1 macro catches it rolling straight toward us!)
ballSpecs.push({
  jar: queue[0],
  releaseTime: CFG.firstBallTime,
  laneOffset: 0.0,
  dropHeight: 0.08,
  role: "first",
});

// Next 10 (or equalSeedCount)
for (let i = 0; i < tenQueue.length; i++) {
  const lane = ((i % 3) - 1) * (rampHalfMax * 0.56);
  ballSpecs.push({
    jar: tenQueue[i],
    releaseTime: resolvedTenStart + i * resolvedTenGap + (rng() - 0.5) * 0.02,
    laneOffset: lane,
    dropHeight: 0.14 + rng() * 0.1,
    role: "ten",
  });
}

// Thick multi-lane flood (3 wide across the ramp!)
const floodN = floodQueue.length;
const floodDur = resolvedFloodDur;
for (let i = 0; i < floodN; i++) {
  const row = Math.floor(i / 3);
  const col = i % 3;
  const totalRows = Math.max(1, Math.ceil(floodN / 3) - 1);
  const u = row / totalRows;
  const releaseTime = resolvedFloodStart + u * floodDur + col * 0.014 + (rng() - 0.5) * 0.01;
  const laneSpread = rampHalfMax - R_BALL - 0.03;
  const lane = (col - 1) * laneSpread * 0.88 + (rng() - 0.5) * 0.06;
  ballSpecs.push({
    jar: floodQueue[i],
    releaseTime,
    laneOffset: clamp(lane, -laneSpread, laneSpread),
    dropHeight: 0.12 + rng() * 0.16,
    role: "flood",
  });
}

// Last hero ball (timed to land cleanly BEFORE the calm ending title!)
const lastBallTargetSim = simTimeForVideoTime(Math.max(0.5, dur * 0.82 - (hesitateJar != null ? hesitateStall + 0.6 : 0) - 2.4));
const lastBallTime = Math.max(
  resolvedFloodStart + floodDur * 0.90,
  Math.min(lastBallTargetSim, resolvedFloodStart + floodDur + resolvedLastGap)
);
ballSpecs.push({
  jar: lastJar,
  releaseTime: lastBallTime,
  laneOffset: 0.0,
  dropHeight: 0.14,
  role: "last",
});

// Verify queue matches shares
const specCounts = new Array(nJars).fill(0);
for (const b of ballSpecs) specCounts[b.jar]++;
for (let j = 0; j < nJars; j++) {
  if (specCounts[j] !== CFG.shares[j].count) {
    throw new Error(`Queue mismatch jar ${j}: ${specCounts[j]} vs ${CFG.shares[j].count}`);
  }
}

// ---------- Initialize balls ----------
const balls = ballSpecs.map((spec, id) => ({
  id,
  jar: spec.jar,
  role: spec.role,
  releaseTime: spec.releaseTime,
  state: "waiting",
  p: [0, -0.45, 0],
  v: [0, 0, 0],
  w: [0, 0, 0],
  q: [0, 0, 0, 1],
  s: 0.0,
  u: spec.laneOffset,
  laneOffset: spec.laneOffset,
  chuteS: 0.0,
  counted: false,
  hesitated: false,
  sleepTimer: 0,
  tintSeed: rng(),
  hitCooldown: 0,
  dropHeight: spec.dropHeight,
}));

function integrateQuat(q, w, dt) {
  const speed = Math.hypot(w[0], w[1], w[2]);
  if (speed < 1e-6) return q;
  const half = 0.5 * speed * dt;
  const s = Math.sin(half) / speed;
  const dq = [w[0] * s, w[1] * s, w[2] * s, Math.cos(half)];
  const x = dq[3] * q[0] + dq[0] * q[3] + dq[1] * q[2] - dq[2] * q[1];
  const y = dq[3] * q[1] - dq[0] * q[2] + dq[1] * q[3] + dq[2] * q[0];
  const z = dq[3] * q[2] + dq[0] * q[1] - dq[1] * q[0] + dq[2] * q[3];
  const qw = dq[3] * q[3] - dq[0] * q[0] - dq[1] * q[1] - dq[2] * q[2];
  const l = Math.hypot(x, y, z, qw) || 1;
  return qw >= 0 ? [x / l, y / l, z / l, qw / l] : [-x / l, -y / l, -z / l, -qw / l];
}

// ---------- Events & telemetry ----------
const hits = [];
const gateEvents = [];
const countEvents = [];
const jarCurrentCount = new Array(nJars).fill(0);
let activeGateJar = firstJar;
let currentGateAngle = gateTargetAngles[firstJar];

function logHit(simT, speed, kind, x) {
  if (speed < 0.35 || hits.length > 4800) return;
  hits.push({
    t: Number(simT.toFixed(4)),
    tv: Number(simToVideoTime(simT).toFixed(4)),
    s: Number(Math.min(12, speed).toFixed(3)),
    k: kind,
    x: Number(clamp(x / 3.2, -1, 1).toFixed(3)),
  });
}

// ---------- Physics Loop ----------
const SUBSTEPS = 240;
const DT = 1 / SUBSTEPS;
const GRAVITY = -14.2;

// Generous quantization bounds covering both wide 5-jar and tall 4-tumbler layouts
const QX_MIN = -5.2,
  QX_MAX = 5.2;
const QY_MIN = -0.6,
  QY_MAX = 8.4;
const QZ_MIN = -4.2,
  QZ_MAX = 4.2;

function q16(val, lo, hi) {
  return Math.round(clamp((val - lo) / (hi - lo), 0, 1) * 65535);
}

const frameStrings = [];
const gateAngleByFrame = [];
const gateJarByFrame = [];
let nextFrameIdx = 0;
let maxWallPen = 0;
let maxBallOverlap = 0;
let simT = 0;
let packedFloodFrames = 0;

const jarBuckets = Array.from({ length: nJars }, () => []);
const rampBucket = [];
const chuteBuckets = Array.from({ length: nJars }, () => []);

function updateGate(dt) {
  let bestBall = null;
  let bestDist = Infinity;
  for (let i = 0; i < balls.length; i++) {
    const b = balls[i];
    if (b.state === "ramp" && b.s > RAMP.totalLen * 0.72) {
      const d = RAMP.totalLen - b.s;
      if (d < bestDist) {
        bestDist = d;
        bestBall = b;
      }
    }
  }
  if (bestBall && bestBall.jar !== activeGateJar) {
    activeGateJar = bestBall.jar;
    gateEvents.push({
      t: Number(simT.toFixed(4)),
      tv: Number(simToVideoTime(simT).toFixed(4)),
      jar: activeGateJar,
      x: Number(clamp(jarX[activeGateJar] / 3.2, -1, 1).toFixed(3)),
    });
  }
  const target = gateTargetAngles[activeGateJar];
  currentGateAngle += (target - currentGateAngle) * (1 - Math.exp(-dt * 28.0));
}

function clampToVessel(b) {
  const vm = vesselSpecs[b.jar];
  const jx = jarX[b.jar],
    jz = jarZ[b.jar];
  const fl = vm.floorY + R_BALL;
  if (b.p[1] < fl) b.p[1] = fl;
  const rx = b.p[0] - jx,
    rz = b.p[2] - jz;
  const rr = Math.hypot(rx, rz);
  const maxR = Math.max(0.05, vm.rAtY(b.p[1]) - R_BALL);
  if (b.p[1] < vm.rimY + R_BALL * 0.5 && rr > maxR && rr > 1e-6) {
    b.p[0] = jx + (rx / rr) * maxR;
    b.p[2] = jz + (rz / rr) * maxR;
  }
}

function stepPhysics() {
  simT += DT;

  // 1) Release waiting balls
  for (let i = 0; i < balls.length; i++) {
    const b = balls[i];
    if (b.state === "waiting" && simT >= b.releaseTime) {
      b.state = "ramp";
      const f0 = lookupFrame(RAMP, 0.0);
      b.s = 0.0;
      b.u = b.laneOffset;
      b.p = vadd(vadd(f0.p, vscale(f0.R, b.u)), vscale(f0.N, R_BALL + b.dropHeight));
      const initSpeed = b.role === "first" ? 1.55 : b.role === "last" ? 1.85 : 2.1 + (b.tintSeed - 0.5) * 0.45;
      b.v = vscale(f0.T, initSpeed);
      b.w = [0, 0, 0];
      b.hitCooldown = 0;
    }
  }

  // 2) Gate
  updateGate(DT);

  // 3) Integrate active balls
  for (let i = 0; i < balls.length; i++) {
    const b = balls[i];
    if (b.state === "waiting") continue;
    if (b.hitCooldown > 0) b.hitCooldown -= DT;

    b.v[1] += GRAVITY * DT;
    const drag = 1 - 0.06 * DT;
    b.v[0] *= drag;
    b.v[1] *= drag;
    b.v[2] *= drag;
    b.p[0] += b.v[0] * DT;
    b.p[1] += b.v[1] * DT;
    b.p[2] += b.v[2] * DT;

    if (b.state === "ramp") {
      let bestS = b.s;
      let bestD2 = Infinity;
      const arr = RAMP.samples;
      const approxIdx = clamp(Math.floor((b.s / RAMP.totalLen) * (arr.length - 1)), 0, arr.length - 1);
      for (let k = Math.max(0, approxIdx - 12); k <= Math.min(arr.length - 1, approxIdx + 16); k++) {
        const dx = b.p[0] - arr[k].p[0],
          dy = b.p[1] - arr[k].p[1],
          dz = b.p[2] - arr[k].p[2];
        const d2 = dx * dx + dy * dy + dz * dz;
        if (d2 < bestD2) {
          bestD2 = d2;
          bestS = arr[k].s;
        }
      }
      const fr0 = lookupFrame(RAMP, bestS);
      bestS = clamp(bestS + vdot(vsub(b.p, fr0.p), fr0.T), 0, RAMP.totalLen);
      b.s = bestS;
      const fr = lookupFrame(RAMP, b.s);
      const rel = vsub(b.p, fr.p);
      const u = vdot(rel, fr.R);
      const v = vdot(rel, fr.N);
      const hw = rampWidthAt(fr.frac);

      if (v < R_BALL) {
        const pen = R_BALL - v;
        b.p = vadd(b.p, vscale(fr.N, pen));
        const vn = vdot(b.v, fr.N);
        if (vn < 0) {
          if (-vn > 0.65 && b.hitCooldown <= 0) {
            logHit(simT, -vn, fr.frac > 0.8 ? "brass" : "wood", b.p[0]);
            b.hitCooldown = 0.048;
          }
          const e = b.role === "last" ? 0.32 : 0.38;
          b.v = vsub(b.v, vscale(fr.N, (1 + e) * vn));
          const vt = vdot(b.v, fr.T);
          b.v = vsub(b.v, vscale(fr.T, vt * 0.08 * DT * 2.0));
          // Slightly gentler rolling speed keeps the ramp lushly packed for >= 5 s during the flood!
          const minRoll = b.role === "first" ? 2.15 : b.role === "last" ? 2.25 : 2.35;
          if (vt < minRoll) b.v = vadd(b.v, vscale(fr.T, 3.8 * DT));
          const vTan = vsub(b.v, vscale(fr.N, vdot(b.v, fr.N)));
          b.w = vscale(vcross(fr.N, vTan), 1 / R_BALL);
        }
      }

      const maxU = hw - R_BALL;
      if (u < -maxU) {
        b.p = vadd(b.p, vscale(fr.R, -maxU - u));
        const vu = vdot(b.v, fr.R);
        if (vu < 0) {
          if (-vu > 0.75 && b.hitCooldown <= 0) {
            logHit(simT, -vu, fr.frac > 0.76 ? "brass" : "glass", b.p[0]);
            b.hitCooldown = 0.048;
          }
          b.v = vsub(b.v, vscale(fr.R, (1 + 0.38) * vu));
        }
      } else if (u > maxU) {
        b.p = vsub(b.p, vscale(fr.R, u - maxU));
        const vu = vdot(b.v, fr.R);
        if (vu > 0) {
          if (vu > 0.75 && b.hitCooldown <= 0) {
            logHit(simT, vu, fr.frac > 0.76 ? "brass" : "glass", b.p[0]);
            b.hitCooldown = 0.048;
          }
          b.v = vsub(b.v, vscale(fr.R, (1 + 0.38) * vu));
        }
      }

      if (b.s >= RAMP.totalLen - 0.03) {
        // Last ball optional suspense: enter hesitateOver rail first, pause & tip, then return & roll to true target!
        if (b.role === "last" && hesitateJar != null && !b.hesitated) {
          b.state = "hesitate";
          b.hesitatePhase = "out";
          b.hesitateS = 0.0;
          b.hesitateTimer = 0.0;
          b.hesitated = true;
          activeGateJar = hesitateJar;
          const fc = lookupFrame(CHUTES[hesitateJar], 0.0);
          b.p = [fc.p[0] + fc.N[0] * R_BALL, fc.p[1] + fc.N[1] * R_BALL, fc.p[2]];
          b.v = vscale(fc.T, 1.8);
          logHit(simT, 1.2, "brass", b.p[0]);
        } else {
          b.state = "chute";
          b.chuteS = 0.0;
          const fc = lookupFrame(CHUTES[b.jar], 0.0);
          const spd = clamp(vlen(b.v), 2.1, 4.2);
          b.p = [fc.p[0] + fc.N[0] * R_BALL, fc.p[1] + fc.N[1] * R_BALL, fc.p[2]];
          b.v = vscale(fc.T, spd * 0.94);
          logHit(simT, spd * 0.55, "brass", b.p[0]);
        }
      }
    } else if (b.state === "hesitate") {
      // Smooth physical hesitation above `hesitateJar`, then returns across hub onto true `b.jar` chute!
      const hCh = CHUTES[hesitateJar];
      const maxS = hCh.totalLen * 0.38;
      if (b.hesitatePhase === "out") {
        b.hesitateS += 1.65 * (1 - 0.55 * (b.hesitateS / Math.max(0.05, maxS))) * DT;
        if (b.hesitateS >= maxS) {
          b.hesitateS = maxS;
          b.hesitatePhase = "stall";
          b.hesitateTimer = 0;
        }
      } else if (b.hesitatePhase === "stall") {
        b.hesitateTimer += DT;
        // Subtle gentle tip forward toward hesitateJar during the pause
        const wobble = Math.sin((b.hesitateTimer / Math.max(0.05, hesitateStall)) * Math.PI) * 0.045;
        b.hesitateS = maxS + wobble;
        if (b.hesitateTimer >= hesitateStall) {
          b.hesitatePhase = "back";
          activeGateJar = b.jar;
          gateEvents.push({
            t: Number(simT.toFixed(4)),
            tv: Number(simToVideoTime(simT).toFixed(4)),
            jar: b.jar,
            x: Number(clamp(jarX[b.jar] / 3.2, -1, 1).toFixed(3)),
          });
          logHit(simT, 0.9, "brass", b.p[0]);
        }
      } else {
        b.hesitateS -= 2.4 * DT;
        if (b.hesitateS <= 0.0) {
          b.state = "chute";
          b.chuteS = 0.0;
          const fc = lookupFrame(CHUTES[b.jar], 0.0);
          b.p = [fc.p[0] + fc.N[0] * R_BALL, fc.p[1] + fc.N[1] * R_BALL, fc.p[2]];
          b.v = vscale(fc.T, 2.35);
          logHit(simT, 1.4, "brass", b.p[0]);
        }
      }
      if (b.state === "hesitate") {
        const fc = lookupFrame(hCh, clamp(b.hesitateS, 0, hCh.totalLen));
        b.p = [fc.p[0] + fc.N[0] * R_BALL, fc.p[1] + fc.N[1] * R_BALL, fc.p[2]];
        b.v = [0, 0, 0];
      }
    } else if (b.state === "chute") {
      // EXACT rail-locked riding: ball center rides strictly on `fc.p + fc.N * R_BALL` (including staggered z)!
      const ch = CHUTES[b.jar];
      const vm = vesselSpecs[b.jar];
      const spd = clamp(vdot(b.v, lookupFrame(ch, b.chuteS).T) + 7.2 * DT, 2.2, 5.2);
      b.chuteS += spd * DT;
      if (b.chuteS >= ch.totalLen) {
        const endF = lookupFrame(ch, ch.totalLen);
        b.state = "jar";
        b.p = [endF.p[0], endF.p[1] + endF.N[1] * R_BALL * 0.25, endF.p[2]];
        const jx = jarX[b.jar];
        const spreadX = (b.tintSeed - 0.5) * 0.85;
        const spreadZ = Math.sin(b.id * 12.9898) * 0.85;
        b.v = [spreadX * 0.65, -Math.max(2.1, spd * 0.72), spreadZ * 0.65];
        b.p[0] = clamp(b.p[0], jx - (vm.rTop - R_BALL - 0.02), jx + (vm.rTop - R_BALL - 0.02));
      } else {
        const fc = lookupFrame(ch, b.chuteS);
        b.p = [fc.p[0] + fc.N[0] * R_BALL, fc.p[1] + fc.N[1] * R_BALL, fc.p[2]];
        b.v = vscale(fc.T, spd);
        b.w = vscale(vcross(fc.N, b.v), 1 / R_BALL);
      }
    } else if (b.state === "jar") {
      const vm = vesselSpecs[b.jar];
      const jx = jarX[b.jar],
        jz = jarZ[b.jar];

      if (!b.counted && b.p[1] <= vm.rimY - 0.06) {
        b.counted = true;
        jarCurrentCount[b.jar]++;
        countEvents.push({
          t: Number(simT.toFixed(4)),
          tv: Number(simToVideoTime(simT).toFixed(4)),
          jar: b.jar,
          count: jarCurrentCount[b.jar],
        });
      }

      // Vessel floor (per-vessel!)
      const floorLimit = vm.floorY + R_BALL;
      if (b.p[1] < floorLimit) {
        const pen = floorLimit - b.p[1];
        if (pen > maxWallPen) maxWallPen = pen;
        b.p[1] = floorLimit;
        if (b.v[1] < 0) {
          if (-b.v[1] > 0.5 && b.hitCooldown <= 0) {
            logHit(simT, -b.v[1], "glass", b.p[0]);
            b.hitCooldown = 0.055;
          }
          const e = Math.abs(b.v[1]) < 0.72 ? 0.0 : 0.34;
          b.v[1] = -b.v[1] * e;
          b.v[0] *= 0.89;
          b.v[2] *= 0.89;
          b.w = [b.v[2] / R_BALL, b.w[1] * 0.92, -b.v[0] / R_BALL];
        }
      }

      // Inner vessel wall (exact per-vessel radius profile!)
      const dx = b.p[0] - jx,
        dz = b.p[2] - jz;
      const rDist = Math.hypot(dx, dz);
      const maxR = Math.max(0.05, vm.rAtY(b.p[1]) - R_BALL);
      if (b.p[1] < vm.rimY + R_BALL * 0.5 && rDist > maxR && rDist > 1e-6) {
        const pen = rDist - maxR;
        if (b.p[1] < vm.rimY && pen > maxWallPen) maxWallPen = pen;
        const nx = dx / rDist,
          nz = dz / rDist;
        b.p[0] = jx + nx * maxR;
        b.p[2] = jz + nz * maxR;
        const vn = b.v[0] * nx + b.v[2] * nz;
        if (vn > 0) {
          if (vn > 0.55 && b.hitCooldown <= 0) {
            logHit(simT, vn, "glass", b.p[0]);
            b.hitCooldown = 0.055;
          }
          const e = vn < 0.55 ? 0.0 : 0.30;
          b.v[0] -= (1 + e) * vn * nx;
          b.v[2] -= (1 + e) * vn * nz;
          b.v[1] *= 0.96;
        }
      }

      // Sleep damping inside vessel
      const spd = vlen(b.v);
      if (b.p[1] < vm.rimY && spd < 0.22) {
        const damp = b.sleepTimer > 0.3 ? 0.78 : 0.90;
        b.v[0] *= damp;
        b.v[1] *= damp;
        b.v[2] *= damp;
        b.w[0] *= damp;
        b.w[1] *= damp;
        b.w[2] *= damp;
        b.sleepTimer += DT;
        if (b.sleepTimer > 0.55 && spd < 0.05) {
          b.v = [0, 0, 0];
          b.w = [0, 0, 0];
        }
      } else {
        b.sleepTimer = 0;
      }
    }

    b.q = integrateQuat(b.q, b.w, DT);
  }

  // 4) Zero-GC ball-ball collisions (6 relaxation passes in jars for solid stacking!)
  const minDist = R_BALL * 2.0;
  const minDist2 = minDist * minDist;

  function resolvePair(a, b, doImpulse, trackOverlap) {
    const dy = b.p[1] - a.p[1];
    if (dy >= minDist || dy <= -minDist) return;
    const dx = b.p[0] - a.p[0];
    if (dx >= minDist || dx <= -minDist) return;
    const dz = b.p[2] - a.p[2];
    if (dz >= minDist || dz <= -minDist) return;
    const d2 = dx * dx + dy * dy + dz * dz;
    if (d2 >= minDist2 || d2 < 1e-10) return;

    const d = Math.sqrt(d2);
    const overlap = minDist - d;
    if (trackOverlap && overlap > maxBallOverlap) maxBallOverlap = overlap;

    const nx = dx / d,
      ny = dy / d,
      nz = dz / d;
    const corr = overlap * 0.505;
    a.p[0] -= nx * corr;
    a.p[1] -= ny * corr;
    a.p[2] -= nz * corr;
    b.p[0] += nx * corr;
    b.p[1] += ny * corr;
    b.p[2] += nz * corr;

    if (doImpulse) {
      const rvx = b.v[0] - a.v[0],
        rvy = b.v[1] - a.v[1],
        rvz = b.v[2] - a.v[2];
      const vn = rvx * nx + rvy * ny + rvz * nz;
      if (vn < 0) {
        const impact = -vn;
        if (impact > 0.72 && a.hitCooldown <= 0 && b.hitCooldown <= 0) {
          logHit(simT, impact, "ball", 0.5 * (a.p[0] + b.p[0]));
          a.hitCooldown = 0.05;
          b.hitCooldown = 0.05;
        }
        const e = impact < 0.5 ? 0.0 : 0.25;
        const imp = -(1 + e) * vn * 0.5;
        a.v[0] -= imp * nx;
        a.v[1] -= imp * ny;
        a.v[2] -= imp * nz;
        b.v[0] += imp * nx;
        b.v[1] += imp * ny;
        b.v[2] += imp * nz;

        const tx = rvx - vn * nx,
          ty = rvy - vn * ny,
          tz = rvz - vn * nz;
        const tLen = Math.hypot(tx, ty, tz);
        if (tLen > 1e-5) {
          const fric = Math.min(tLen * 0.5, 0.14 * imp);
          a.v[0] += (tx / tLen) * fric;
          a.v[1] += (ty / tLen) * fric;
          a.v[2] += (tz / tLen) * fric;
          b.v[0] -= (tx / tLen) * fric;
          b.v[1] -= (ty / tLen) * fric;
          b.v[2] -= (tz / tLen) * fric;
        }
      }
    }

    if (a.state === "jar") clampToVessel(a);
    if (b.state === "jar") clampToVessel(b);
  }

  rampBucket.length = 0;
  for (let j = 0; j < nJars; j++) {
    jarBuckets[j].length = 0;
    chuteBuckets[j].length = 0;
  }
  for (let i = 0; i < balls.length; i++) {
    const b = balls[i];
    if (b.state === "ramp") rampBucket.push(b);
    else if (b.state === "jar") jarBuckets[b.jar].push(b);
  }

  for (let pass = 0; pass < 6; pass++) {
    const doImp = pass === 0;
    const trk = pass === 5;
    const rn = rampBucket.length;
    for (let i = 0; i < rn; i++) {
      for (let j = i + 1; j < rn; j++) resolvePair(rampBucket[i], rampBucket[j], doImp, trk);
    }
    for (let k = 0; k < nJars; k++) {
      const jb = jarBuckets[k];
      const jn = jb.length;
      for (let i = 0; i < jn; i++) {
        for (let j = i + 1; j < jn; j++) resolvePair(jb[i], jb[j], doImp, trk);
      }
    }
  }
}

// ---------- Compute per-ball contact AO (darkens crevices naturally like path-traced Cycles!) ----------
function computeAO(i) {
  const b = balls[i];
  if (b.state === "waiting") return 255;
  let occ = 0.0;
  const aoRange = R_BALL * 3.15;
  const aoRange2 = aoRange * aoRange;

  // Neighbor occlusion (weighted slightly stronger from above & sides so pile interiors darken richly!)
  for (let j = 0; j < balls.length; j++) {
    if (i === j) continue;
    const o = balls[j];
    if (o.state === "waiting") continue;
    const dx = o.p[0] - b.p[0];
    if (dx > aoRange || dx < -aoRange) continue;
    const dy = o.p[1] - b.p[1];
    if (dy > aoRange || dy < -aoRange) continue;
    const dz = o.p[2] - b.p[2];
    if (dz > aoRange || dz < -aoRange) continue;
    const d2 = dx * dx + dy * dy + dz * dz;
    if (d2 >= aoRange2 || d2 < 1e-8) continue;
    const d = Math.sqrt(d2);
    const closeness = clamp(1 - (d - R_BALL * 1.95) / (aoRange - R_BALL * 1.95), 0, 1);
    const topBoost = dy > 0 ? 1.25 : 0.72;
    occ += closeness * closeness * 0.24 * topBoost;
  }

  // Floor / vessel bottom contact shadow (per-vessel!)
  if (b.state === "jar" && b.p[1] < vesselSpecs[b.jar].floorY + R_BALL * 1.6) {
    occ += 0.22;
  }
  const ao = clamp(1.0 - Math.min(0.68, occ), 0.30, 1.0);
  return Math.round(ao * 255);
}

function captureFrame() {
  // Count ramp density to confirm >= 5s packed flood!
  let onRamp = 0;
  for (let i = 0; i < balls.length; i++) if (balls[i].state === "ramp") onRamp++;
  if (onRamp >= 18) packedFloodFrames++;

  // 10 bytes per ball: Uint16 x, y, z + Int8 qx, qy, qz + Uint8 ao
  const buf = Buffer.allocUnsafe(totalBalls * 10);
  for (let i = 0; i < totalBalls; i++) {
    const b = balls[i];
    const off = i * 10;
    buf.writeUInt16LE(q16(b.p[0], QX_MIN, QX_MAX), off);
    buf.writeUInt16LE(q16(b.p[1], QY_MIN, QY_MAX), off + 2);
    buf.writeUInt16LE(q16(b.p[2], QZ_MIN, QZ_MAX), off + 4);
    buf.writeInt8(clamp(Math.round(b.q[0] * 127), -127, 127), off + 6);
    buf.writeInt8(clamp(Math.round(b.q[1] * 127), -127, 127), off + 7);
    buf.writeInt8(clamp(Math.round(b.q[2] * 127), -127, 127), off + 8);
    buf.writeUInt8(computeAO(i), off + 9);
  }
  frameStrings.push(buf.toString("base64"));
  gateAngleByFrame.push(Number(currentGateAngle.toFixed(4)));
  gateJarByFrame.push(activeGateJar);
}

// ---------- Run simulation ----------
const tStart = Date.now();
stepPhysics(); // Ball #1 is on the ramp in frame 0: the opening camera follows it
while (nextFrameIdx <= totalFrames) {
  const targetSim = videoTimeFromSim[nextFrameIdx];
  while (simT < targetSim) stepPhysics();
  captureFrame();
  nextFrameIdx++;
}

// ---------- Verification Checks ----------
const settledCounts = new Array(nJars).fill(0);
let floatingCount = 0;
let maxFinalSpeed = 0;
const jarTopY = new Array(nJars).fill(Y_FLOOR);
let maxJarHeight = 0;

for (let i = 0; i < balls.length; i++) {
  const b = balls[i];
  const spd = vlen(b.v);
  if (spd > maxFinalSpeed) maxFinalSpeed = spd;
  if (b.state !== "jar" || !b.counted) {
    console.warn(`WARNING: Ball ${i} (jar ${b.jar}, role ${b.role}) state=${b.state} counted=${b.counted} y=${b.p[1].toFixed(3)}`);
  } else {
    settledCounts[b.jar]++;
    if (b.p[1] + R_BALL > jarTopY[b.jar]) jarTopY[b.jar] = b.p[1] + R_BALL;
    if (b.p[1] + R_BALL > maxJarHeight) maxJarHeight = b.p[1] + R_BALL;
  }
  if (b.p[1] > vesselSpecs[b.jar].floorY + R_BALL + 0.03) {
    let supported = false;
    for (let j = 0; j < balls.length; j++) {
      if (i === j || balls[j].jar !== b.jar) continue;
      if (balls[j].p[1] < b.p[1] && vlen(vsub(b.p, balls[j].p)) <= R_BALL * 2.22) {
        supported = true;
        break;
      }
    }
    if (!supported) floatingCount++;
  }
}

const exactCountsMatch = settledCounts.every((c, j) => c === CFG.shares[j].count);
const packedSec = packedFloodFrames / CFG.fps;
const firstLand = countEvents.find((e) => e.jar === firstJar);
const lastLand = countEvents[countEvents.length - 1];

console.log(`=== bake.mjs complete in ${((Date.now() - tStart) / 1000).toFixed(2)} s ===`);
console.log(`Layout: ${CFG.layout} | Vessel: ${CFG.vessel} | Balls: ${totalBalls} (r=${R_BALL}) | Frames: ${frameStrings.length}`);
console.log(`Packed ramp duration (>=18 balls): ${packedSec.toFixed(2)} s`);
console.log(`Final counts: [${settledCounts.join(", ")}] (expected [${CFG.shares.map((s) => s.count).join(", ")}]) -> ${exactCountsMatch ? "PASS" : "FAIL"}`);
console.log(`Fill heights (rim=${Y_RIM.toFixed(2)}): [${jarTopY.map((y) => y.toFixed(2)).join(", ")}]`);
console.log(`Max wall pen: ${maxWallPen.toFixed(4)} | Max ball overlap: ${maxBallOverlap.toFixed(4)} | Floating: ${floatingCount}`);
console.log(`First landed: t_video=${firstLand?.tv.toFixed(2)}s | Last landed: t_video=${lastLand?.tv.toFixed(2)}s | Hits: ${hits.length} | Gates: ${gateEvents.length}`);
if (lastLand && lastLand.tv > dur * 0.88) {
  console.warn(`WARNING: Last ball landed late (${lastLand.tv.toFixed(2)}s > ${(dur * 0.88).toFixed(2)}s); shorten floodDuration or stall.`);
}
if (maxJarHeight > Y_RIM + 0.14) {
  console.warn(`WARNING: Vessel overfilled (${maxJarHeight.toFixed(2)} > rim ${Y_RIM.toFixed(2)})`);
}

// ---------- Write output JSON ----------
const out = {
  meta: {
    version: 2,
    seed: CFG.seed,
    fps: CFG.fps,
    duration: CFG.duration,
    layout: CFG.layout,
    vessel: CFG.vessel,
    totalFrames: frameStrings.length,
    totalBalls,
    wholeLabel: CFG.wholeLabel,
    unitLabel: CFG.unitLabel,
    valuePrefix: CFG.valuePrefix,
    valueSuffix: CFG.valueSuffix,
    valuePerBall: CFG.valuePerBall,
    ballRadius: R_BALL,
    jarRadius: R_JAR,
    jarHeight: H_JAR,
    jarFloorY: Y_FLOOR,
    jarRimY: Y_RIM,
    vesselTopR: vesselSpecs[0].rTop,
    vesselBotR: vesselSpecs[0].rBot,
    // Per-vessel specs so mixed jar/tumbler/wine/bowl layouts render with exact matching physics geometry!
    vessels: vesselSpecs.map((vm, i) => ({
      vessel: vm.vessel,
      radius: Number(vm.rBase.toFixed(4)),
      rimY: Number(vm.rimY.toFixed(4)),
      floorY: Number(vm.floorY.toFixed(4)),
      topR: Number(vm.rTop.toFixed(4)),
      botR: Number(vm.rBot.toFixed(4)),
      x: Number(jarX[i].toFixed(4)),
      z: Number(jarZ[i].toFixed(4)),
    })),
    jarX,
    jarZ,
    shares: CFG.shares,
    quant: { x: [QX_MIN, QX_MAX], y: [QY_MIN, QY_MAX], z: [QZ_MIN, QZ_MAX] },
    slowMo: CFG.slowMo,
    gatePivot: GATE_PIVOT,
    // Exact XY-plane chute sample frames so twin brass rails cradle every ball to the exact exit lip!
    chuteFrames: CHUTES.map((c) => {
      const pts = [];
      for (let i = 0; i <= 20; i++) {
        const s = c.samples[Math.round((i / 20) * (c.samples.length - 1))];
        pts.push({
          p: s.p.map((v) => Number(v.toFixed(4))),
          N: s.N.map((v) => Number(v.toFixed(4))),
          R: s.R.map((v) => Number(v.toFixed(4))),
        });
      }
      return pts;
    }),
    rampPts: (() => {
      const pts = [];
      for (let i = 0; i <= 64; i++) {
        const s = RAMP.samples[Math.round((i / 64) * (RAMP.samples.length - 1))];
        pts.push({
          p: s.p.map((v) => Number(v.toFixed(4))),
          w: Number(rampWidthAt(s.frac).toFixed(4)),
          frac: Number(s.frac.toFixed(4)),
        });
      }
      return pts;
    })(),
    ballJar: balls.map((b) => b.jar),
    ballTint: balls.map((b) => Number(b.tintSeed.toFixed(3))),
    checks: {
      exactCountsMatch,
      settledCounts,
      packedFloodSeconds: Number(packedSec.toFixed(2)),
      maxWallPen: Number(maxWallPen.toFixed(4)),
      maxBallOverlap: Number(maxBallOverlap.toFixed(4)),
      maxFinalSpeed: Number(maxFinalSpeed.toFixed(4)),
      floatingCount,
      jarTopY: jarTopY.map((y) => Number(y.toFixed(3))),
      firstLandVideoT: firstLand ? firstLand.tv : null,
      lastLandVideoT: lastLand ? lastLand.tv : null,
    },
  },
  gateAngles: gateAngleByFrame,
  gateJars: gateJarByFrame,
  countEvents: countEvents.map((e) => [e.tv, e.jar, e.count]),
  frames: frameStrings,
};

fs.mkdirSync(path.dirname(path.resolve(outPath)), { recursive: true });
fs.writeFileSync(outPath, JSON.stringify(out));
console.log(`Wrote ${outPath} (${(fs.statSync(outPath).size / 1024 / 1024).toFixed(2)} MB)`);

const hitsFile = outHitsPath || outPath.replace(/\.json$/i, ".hits.json");
fs.writeFileSync(
  hitsFile,
  JSON.stringify({ duration: CFG.duration, fps: CFG.fps, slowMo: CFG.slowMo, hits, gateEvents, countEvents })
);
console.log(`Wrote ${hitsFile} (${(fs.statSync(hitsFile).size / 1024).toFixed(1)} KB)`);

if (!exactCountsMatch || floatingCount > 2) process.exitCode = 1;
