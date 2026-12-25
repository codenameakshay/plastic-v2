import { Canvas } from "@react-three/fiber";
import {
  AdditiveBlending,
  BackSide,
  BufferAttribute,
  BufferGeometry,
  CatmullRomCurve3,
  Color,
  DoubleSide,
  EquirectangularReflectionMapping,
  FloatType,
  LinearFilter,
  Matrix4,
  Quaternion,
  RepeatWrapping,
  RGBAFormat,
  SRGBColorSpace,
  TubeGeometry,
  Vector2,
  Vector3,
} from "three";

/**
 * Fair-Share 3D Physics Film Template — Round 2 (Product Film Edition)
 *
 * Plays back a deterministic rigid-ball simulation baked by `bake.mjs`:
 * - Quiet honed dark slate / oiled smoked walnut table (no loud waves!)
 * - Custom Fresnel borosilicate glass vessels (`jar` | `tumbler` | `wine` | `bowl`):
 *   crystal-clear center, dark refractive edge rim, green base punt tint, one bent window reflection
 * - Glazed ceramic balls with baked per-ball contact AO + large soft skylight reflection
 * - Sub-frame motion blur trails on fast-moving & falling balls from the baked path
 * - Shallow focus / rack-focus macro opening (Ball #1 out-of-focus -> sharp), vignette & fine grain
 * - Exact XY-plane twin brass rails cradling every ball to the exit tip
 * - Etched frosted-white numbers & words directly on each vessel face (supports $, %, h prefixes/suffixes)
 * - Purpose-composed camera rigs for BOTH 16:9 wide AND 9:16 tall portrait frames
 * - Title appears ONLY at the calm ending
 */
export default function Graphic({ time, frame, fps, width, height, assets = {} }) {
  // === CONFIG (all user-facing settings live here) ===
  const BASE_CONFIG = {
    // Title shown ONLY at the calm ending (never during the opening!)
    title: null, // null uses `wholeLabel` from bake.mjs
    subtitle: null, // null counts the balls: "240 balls"; "" hides the line
    // Optional SVG brand mark shown beside/above the end title (works with ANY viewBox!)
    markPath: "",
    markViewBox: "0 0 100 100",
    markColor: null,
    // Accent colour for active gate dot & subtle end accents
    accent: "#CA832F",
    // Room preset: "dark" (warm dark architectural studio) | "light" (limestone gallery)
    room: "dark",
    // Vessel shape fallback (matches bake.mjs meta.vessels unless overridden)
    vessel: null,
    // Optional readout formatting (null uses baked meta)
    valuePrefix: null,
    valueSuffix: null,
    valuePerBall: null,
    // Whole-step rounding while counting up (e.g. 1 counts 0h, 1h, 2h... instead of 0.1h, 1.9h)
    countStep: 1,
    // Override jar labels/colours without re-baking (optional)
    labelOverrides: null,
    colorOverrides: null,
    // Calm ending title start (seconds). null = auto (last min(2.0s, 16% of duration))
    endTitleStart: null,
    // Opening hook mode: "macro" (hero ball #1) | "flood" (jump right into packed flood for thumb-stop vertical reels)
    openHook: "macro",
    // Opening blur strength (px). null = 9.5 on 16:9 wide, 0 (sharp!) on 9:16 vertical
    openBlur: null,
    // Baked contact AO floor (raise to ~0.48–0.56 to keep bright pastel/sticker brand colors punchy)
    aoFloor: null,
    // Lens & atmosphere
    dofStrength: 1.0,
    grainOpacity: 0.036,
    motionBlurSteps: 5, // 4 to 6 sub-frames smeared strictly along real velocity path
    dustMotes: true,
    exposure: 0.96, // clean deep darks, zero highlight clipping (raise to ~1.04 for bright sticker palettes)
    // 9-shot cut points (fractions of total duration; null = auto wide or fast-flood 9:16 preset)
    cuts: null,
    displayFont: "Plus Jakarta Sans",
    bodyFont: "Inter",
  };
  const OVERRIDES = /*__CONFIG_OVERRIDES__*/ {};
  const CONFIG = { ...BASE_CONFIG, ...OVERRIDES };

  // === BAKED SIMULATION DATA ===
  const BAKED = /*__BAKED_DATA__*/ null;
  if (!BAKED) {
    return (
      <div
        style={{
          width,
          height,
          background: "#131110",
          color: "#f2ebe0",
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          fontFamily: "Inter, sans-serif",
          fontSize: Math.min(width, height) * 0.036,
        }}
      >
        Embed baked JSON via build-scene.mjs
      </div>
    );
  }

  // ---------- Pure deterministic helpers (inside Graphic for Plastic lint) ----------
  const clamp = (x, lo, hi) => (x < lo ? lo : x > hi ? hi : x);
  const lerp = (a, b, t) => a + (b - a) * t;
  const smoothstep = (e0, e1, x) => {
    const t = clamp((x - e0) / (e1 - e0), 0, 1);
    return t * t * (3 - 2 * t);
  };
  const easeOutCubic = (u) => 1 - Math.pow(1 - clamp(u, 0, 1), 3);
  const easeInOutCubic = (u) => {
    const x = clamp(u, 0, 1);
    return x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
  };
  const easeOutExpo = (u) => (u >= 1 ? 1 : 1 - Math.pow(2, -10 * clamp(u, 0, 1)));

  // Pure-JS Base64 decoder
  const B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  const b64Lut = new Uint8Array(128);
  for (let i = 0; i < B64.length; i++) b64Lut[B64.charCodeAt(i)] = i;
  function decodeB64(str) {
    const len = str.length;
    let pad = 0;
    if (len >= 1 && str.charCodeAt(len - 1) === 61) pad++;
    if (len >= 2 && str.charCodeAt(len - 2) === 61) pad++;
    const outLen = ((len * 3) >> 2) - pad;
    const out = new Uint8Array(outLen);
    let p = 0;
    for (let i = 0; i < len; i += 4) {
      const n =
        (b64Lut[str.charCodeAt(i)] << 18) |
        (b64Lut[str.charCodeAt(i + 1)] << 12) |
        (b64Lut[str.charCodeAt(i + 2)] << 6) |
        b64Lut[str.charCodeAt(i + 3)];
      if (p < outLen) out[p++] = (n >> 16) & 255;
      if (p < outLen) out[p++] = (n >> 8) & 255;
      if (p < outLen) out[p++] = n & 255;
    }
    return out;
  }

  const meta = BAKED.meta;
  const duration = meta.duration;
  const tSec = clamp(time, 0, duration);
  const fracT = tSec / duration;
  const aspect = width / height;
  const isVertical = aspect < 0.85;
  const unit = Math.min(width, height);

  const totalBalls = meta.totalBalls;
  const title = CONFIG.title ?? meta.wholeLabel ?? "";
  const subtitle = CONFIG.subtitle ?? `${totalBalls} ${meta.unitLabel || "balls"}`;
  const R_BALL = meta.ballRadius;
  const R_JAR = meta.jarRadius;
  const H_JAR = meta.jarHeight;
  const Y_FLOOR = meta.jarFloorY;
  const Y_RIM = meta.jarRimY || H_JAR;
  const vesselType = CONFIG.vessel || meta.vessel || "jar";
  const jarX = meta.jarX;
  const jarZ = meta.jarZ;
  const shares = meta.shares;

  const valPrefix = CONFIG.valuePrefix != null ? CONFIG.valuePrefix : meta.valuePrefix || "";
  const valSuffix = CONFIG.valueSuffix != null ? CONFIG.valueSuffix : meta.valueSuffix || "";
  const valPerBall = CONFIG.valuePerBall != null ? CONFIG.valuePerBall : meta.valuePerBall || 1;

  const shareLabels = shares.map((s, i) =>
    CONFIG.labelOverrides && CONFIG.labelOverrides[i] != null ? CONFIG.labelOverrides[i] : s.label
  );
  const shareColors = shares.map((s, i) =>
    CONFIG.colorOverrides && CONFIG.colorOverrides[i] != null ? CONFIG.colorOverrides[i] : s.color
  );

  // Format readout cleanly in whole steps of CONFIG.countStep, always landing on exact final value!
  function cleanNum(v) {
    return Math.abs(v - Math.round(v)) < 0.001 ? String(Math.round(v)) : v.toFixed(1).replace(/\.0$/, "");
  }
  function formatVal(count, targetCount) {
    const finalRaw = targetCount * valPerBall;
    if (count >= targetCount) return `${valPrefix}${cleanNum(finalRaw)}${valSuffix}`;
    const raw = count * valPerBall;
    const step = CONFIG.countStep > 0 ? CONFIG.countStep : 1;
    const stepped = Math.floor((raw + 1e-6) / step) * step;
    return `${valPrefix}${cleanNum(stepped)}${valSuffix}`;
  }

  // Live counts via .map (avoids persistent-state lint false positive)
  const liveCounts = shares.map((_, j) => {
    let c = 0;
    for (let i = 0; i < BAKED.countEvents.length; i++) {
      const ev = BAKED.countEvents[i];
      if (ev[0] <= tSec && ev[1] === j) c = ev[2];
    }
    return c;
  });
  const lastCountJump = shares.map((_, j) => {
    let t = -10;
    for (let i = 0; i < BAKED.countEvents.length; i++) {
      const ev = BAKED.countEvents[i];
      if (ev[0] <= tSec && ev[1] === j) t = ev[0];
    }
    return t;
  });

  // Decode exact frame + neighboring frame for real velocity-vector sub-frame motion blur!
  const simFrameFloat = clamp(tSec * meta.fps, 0, meta.totalFrames - 1);
  const f0 = Math.floor(simFrameFloat);
  const f1 = Math.min(meta.totalFrames - 1, f0 + 1);
  const fPrev = Math.max(0, f0 - 1);
  const fMix = simFrameFloat - f0;

  const stride = meta.version >= 2 ? 10 : 9;
  const bytes0 = decodeB64(BAKED.frames[f0]);
  const bytes1 = f1 !== f0 ? decodeB64(BAKED.frames[f1]) : bytes0;
  const bytesP = fPrev !== f0 ? decodeB64(BAKED.frames[fPrev]) : bytes0;

  const qx = meta.quant.x;
  const qy = meta.quant.y;
  const qz = meta.quant.z;

  function readPos(bytes, i) {
    const o = i * stride;
    return [
      qx[0] + ((bytes[o] | (bytes[o + 1] << 8)) / 65535) * (qx[1] - qx[0]),
      qy[0] + ((bytes[o + 2] | (bytes[o + 3] << 8)) / 65535) * (qy[1] - qy[0]),
      qz[0] + ((bytes[o + 4] | (bytes[o + 5] << 8)) / 65535) * (qz[1] - qz[0]),
    ];
  }

  const gateAngle = lerp(BAKED.gateAngles[f0], BAKED.gateAngles[f1], fMix);
  const activeGateJar = BAKED.gateJars[f0];

  // ---------- Build primary InstancedMesh buffers + sub-frame motion-blur ghosts ----------
  const matrices = new Float32Array(totalBalls * 16);
  const colors = new Float32Array(totalBalls * 3);
  const tmpM = new Matrix4();
  const tmpP = new Vector3();
  const tmpQ = new Quaternion();
  const tmpS = new Vector3(1, 1, 1);
  const baseJarCols = shareColors.map((hex) => new Color(hex));
  const ballPos = [];

  const mbSteps = clamp(CONFIG.motionBlurSteps | 0, 0, 6);
  const mbMatricesList = [];
  const mbColorsList = [];

  const aoFloor = CONFIG.aoFloor != null ? CONFIG.aoFloor : 0.32;
  const openBlurPx = CONFIG.openBlur != null ? CONFIG.openBlur : isVertical ? 0.0 : 9.5;
  const resolvedEndTitleStart =
    CONFIG.endTitleStart != null ? CONFIG.endTitleStart : Math.max(0.5, duration - Math.min(2.0, duration * 0.16));
  // Default cuts: wide matches approved 24s film; tall cuts fast so ramp is packed by ~1/3!
  const defaultCuts = isVertical
    ? [0.0, 0.08, 0.155, 0.225, 0.40, 0.50, 0.61, 0.73, 0.86, 1.0]
    : [0.0, 0.10, 0.185, 0.285, 0.405, 0.492, 0.618, 0.74, 0.875, 1.0];
  const cuts = CONFIG.cuts || defaultCuts;
  let shotIdx = 0;
  for (let s = 0; s < 9; s++) {
    if (fracT >= cuts[s]) shotIdx = s;
  }

  for (let i = 0; i < totalBalls; i++) {
    const o = i * stride;
    const p0 = readPos(bytes0, i);
    const p1 = readPos(bytes1, i);
    const pP = readPos(bytesP, i);

    const jump = Math.hypot(p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]);
    const useMix = jump > 0.65 ? 0 : fMix;
    const px = lerp(p0[0], p1[0], useMix);
    const py = lerp(p0[1], p1[1], useMix);
    const pz = lerp(p0[2], p1[2], useMix);
    ballPos.push([px, py, pz]);

    // Real per-frame velocity for optical sub-frame motion blur
    const vx = jump > 0.65 ? p0[0] - pP[0] : p1[0] - p0[0];
    const vy = jump > 0.65 ? p0[1] - pP[1] : p1[1] - p0[1];
    const vz = jump > 0.65 ? p0[2] - pP[2] : p1[2] - p0[2];
    const spd = Math.hypot(vx, vy, vz);

    const qx0 = ((bytes0[o + 6] << 24) >> 24) / 127;
    const qy0 = ((bytes0[o + 7] << 24) >> 24) / 127;
    const qz0 = ((bytes0[o + 8] << 24) >> 24) / 127;
    const qw0 = Math.sqrt(Math.max(0, 1 - qx0 * qx0 - qy0 * qy0 - qz0 * qz0));
    const aoByte = stride >= 10 ? bytes0[o + 9] : 230;
    // Baked contact occlusion (rich warm shadow inside piles; configurable floor keeps bright brands punchy)
    const ao = lerp(aoFloor, 1.0, aoByte / 255);

    const visible = py >= 0.04;
    const sc = visible ? 1 : 0;
    tmpS.set(sc, sc, sc);
    tmpQ.set(qx0, qy0, qz0, qw0).normalize();
    tmpP.set(px, py, pz);
    tmpM.compose(tmpP, tmpQ, tmpS);
    tmpM.toArray(matrices, i * 16);

    // Subtle organic glaze variance * baked contact AO (glazed ceramic depth!)
    const bc = baseJarCols[meta.ballJar[i]];
    const lum = ao * (1 + (meta.ballTint[i] - 0.5) * 0.12);
    const cr = clamp(bc.r * lum, 0.01, 1.15);
    const cg = clamp(bc.g * lum, 0.01, 1.15);
    const cb = clamp(bc.b * lum, 0.01, 1.15);
    colors[i * 3] = cr;
    colors[i * 3 + 1] = cg;
    colors[i * 3 + 2] = cb;

    // Emit motion-blur ghost samples ONLY for genuinely fast balls (eliminates banded rings on slow macro rolls!)
    const allowMb = !(shotIdx === 0 && CONFIG.openHook === "macro");
    if (visible && allowMb && mbSteps > 0 && spd > 0.085 && spd < 0.72) {
      const capSpd = Math.min(spd, 0.30);
      const sx = (vx / spd) * capSpd;
      const sy = (vy / spd) * capSpd;
      const sz = (vz / spd) * capSpd;
      for (let m = 1; m <= mbSteps; m++) {
        const offFrac = -0.38 * (m / mbSteps);
        const mx = px + sx * offFrac;
        const my = py + sy * offFrac;
        const mz = pz + sz * offFrac;
        const arrM = new Float32Array(16);
        tmpS.set(0.985, 0.985, 0.985);
        tmpP.set(mx, my, mz);
        tmpM.compose(tmpP, tmpQ, tmpS);
        tmpM.toArray(arrM, 0);
        mbMatricesList.push(arrM);
        mbColorsList.push([cr, cg, cb]);
      }
    }
  }

  const mbCount = mbMatricesList.length;
  const mbMatrices = new Float32Array(Math.max(1, mbCount) * 16);
  const mbColors = new Float32Array(Math.max(1, mbCount) * 3);
  for (let i = 0; i < mbCount; i++) {
    mbMatrices.set(mbMatricesList[i], i * 16);
    mbColors[i * 3] = mbColorsList[i][0];
    mbColors[i * 3 + 1] = mbColorsList[i][1];
    mbColors[i * 3 + 2] = mbColorsList[i][2];
  }

  // ---------- Theme Palette (deep clean studio darks vs quiet limestone gallery) ----------
  const isLight = CONFIG.room === "light";
  const pal = isLight
    ? {
        bg: "#DCD6CC",
        wall: "#D6CFC3",
        wallGrout: "#ABA396",
        floorA: "#CFC8BC",
        floorB: "#8E877C",
        wood: "#6B4F3B",
        woodDark: "#453124",
        tableTop: "#24211E",
        tableAlt: "#1B1917",
        brass: "#C9A159",
        steel: "#343330",
        skylight: "#FFFCF5",
        glassEdgeColor: "#FFFFFF",
        glassDarkColor: "#3A4440",
        glassBaseGreen: "#8FB8A9",
        titleColor: "#1D1916",
        labelInk: "#1B1714",
        labelSub: "rgba(27,23,20,0.72)",
        labelShadow: "0 1px 10px rgba(255,255,255,0.65)",
        vignette: "rgba(42,35,28,0.28)",
        envBase: [0.22, 0.20, 0.18],
        envKey: [4.2, 3.9, 3.4],
        keyInt: 2.2,
        ambInt: 0.48,
      }
    : {
        bg: "#110F0E",
        wall: "#36302B",
        wallGrout: "#1A1614",
        floorA: "#2B2622",
        floorB: "#100E0C",
        wood: "#5C402E",
        woodDark: "#362419",
        tableTop: "#1A1816",
        tableAlt: "#131110",
        brass: "#C89B4F",
        steel: "#1E1D1C",
        skylight: "#FFF5E4",
        glassEdgeColor: "#F2EFE8",
        glassDarkColor: "#101614",
        glassBaseGreen: "#6E9E8D",
        titleColor: "#F5EFE6",
        labelInk: "rgba(255,252,246,0.92)",
        labelSub: "rgba(248,243,234,0.78)",
        labelShadow: "0 2px 14px rgba(0,0,0,0.94), 0 0 4px rgba(0,0,0,0.86)",
        vignette: "rgba(5,4,3,0.58)",
        envBase: [0.032, 0.029, 0.026],
        envKey: [4.8, 4.3, 3.6],
        keyInt: 2.55,
        ambInt: 0.20,
      };

  // ---------- Procedural HDR Environment Map (ONE large soft window highlight + soft bounce — glazed ceramic look!) ----------
  const envW = 128,
    envH = 64;
  const envData = new Float32Array(envW * envH * 4);
  for (let y = 0; y < envH; y++) {
    const v = (y + 0.5) / envH;
    const elev = (v - 0.5) * Math.PI;
    for (let x = 0; x < envW; x++) {
      const u = (x + 0.5) / envW;
      const az = (u - 0.5) * Math.PI * 2;
      const idx = (y * envW + x) * 4;
      // Soft broad overhead skylight disc (creates smooth broad ceramic highlight, NOT pin-prick plastic glare!)
      const oculus = smoothstep(0.68, 1.32, elev);
      // One large warm softbox key window on front-left
      const keyWin = Math.exp(-Math.pow((az + 0.85) / 0.58, 2) - Math.pow((elev - 0.45) / 0.48, 2));
      // Gentle cool rim strip on back-right
      const coolRim = Math.exp(-Math.pow((az - 1.55) / 0.42, 2) - Math.pow((elev - 0.28) / 0.52, 2));
      // Soft dark studio bounce floor
      const bounce = v < 0.48 ? 0.35 : 0.9;
      envData[idx] = pal.envBase[0] * bounce + pal.envKey[0] * oculus * 0.72 + 2.85 * keyWin + 0.75 * coolRim;
      envData[idx + 1] = pal.envBase[1] * bounce + pal.envKey[1] * oculus * 0.72 + 2.45 * keyWin + 1.05 * coolRim;
      envData[idx + 2] = pal.envBase[2] * bounce + pal.envKey[2] * oculus * 0.72 + 1.95 * keyWin + 1.48 * coolRim;
      envData[idx + 3] = 1.0;
    }
  }

  // ---------- Procedural Architectural Textures ----------
  const parseHex = (h) => {
    const c = new Color(h);
    return [Math.round(c.r * 255), Math.round(c.g * 255), Math.round(c.b * 255)];
  };
  const wallRGB = parseHex(pal.wall);
  const groutRGB = parseHex(pal.wallGrout);
  const flARGB = parseHex(pal.floorA);
  const flBRGB = parseHex(pal.floorB);
  const woodRGB = parseHex(pal.wood);
  const woodDRGB = parseHex(pal.woodDark);
  const tblA = parseHex(pal.tableTop);
  const tblB = parseHex(pal.tableAlt);

  // Subtle architectural stone-tile wall
  const tileSize = 128;
  const tileTex = new Uint8Array(tileSize * tileSize * 4);
  for (let y = 0; y < tileSize; y++) {
    const row = y >> 4;
    const ry = y & 15;
    const stagger = (row & 1) * 16;
    for (let x = 0; x < tileSize; x++) {
      const rx = (x + stagger) & 31;
      const col = (x + stagger) >> 5;
      const isGrout = ry === 0 || rx === 0;
      const h = Math.sin(row * 12.9898 + col * 78.233) * 43758.5453;
      const v = ((h - Math.floor(h)) - 0.5) * 18;
      const micro = (Math.sin(x * 0.9 + y * 1.7) * 0.5 + 0.5) * 4;
      const i = (y * tileSize + x) * 4;
      if (isGrout) {
        tileTex[i] = groutRGB[0];
        tileTex[i + 1] = groutRGB[1];
        tileTex[i + 2] = groutRGB[2];
      } else {
        tileTex[i] = clamp(Math.round(wallRGB[0] + v + micro), 0, 255);
        tileTex[i + 1] = clamp(Math.round(wallRGB[1] + v + micro), 0, 255);
        tileTex[i + 2] = clamp(Math.round(wallRGB[2] + v + micro), 0, 255);
      }
      tileTex[i + 3] = 255;
    }
  }

  // Quiet honed checkered marble floor
  const flSize = 128;
  const floorTex = new Uint8Array(flSize * flSize * 4);
  for (let y = 0; y < flSize; y++) {
    for (let x = 0; x < flSize; x++) {
      const chk = (((x >> 6) + (y >> 6)) & 1) === 0;
      const base = chk ? flARGB : flBRGB;
      const vein = Math.sin(x * 0.09 + Math.sin(y * 0.07) * 2.2) * (chk ? 8 : 4);
      const i = (y * flSize + x) * 4;
      floorTex[i] = clamp(Math.round(base[0] + vein), 0, 255);
      floorTex[i + 1] = clamp(Math.round(base[1] + vein), 0, 255);
      floorTex[i + 2] = clamp(Math.round(base[2] + vein), 0, 255);
      floorTex[i + 3] = 255;
    }
  }

  // QUIET honed dark charcoal slate / oiled smoked walnut for table (ZERO loud red waves!)
  const tSize = 128;
  const tableTex = new Uint8Array(tSize * tSize * 4);
  for (let y = 0; y < tSize; y++) {
    for (let x = 0; x < tSize; x++) {
      const hash1 = Math.sin(x * 12.9898 + y * 78.233) * 43758.5453;
      const fine = (hash1 - Math.floor(hash1)) * 0.25;
      const streak = (0.5 + 0.5 * Math.sin(x * 0.14 + Math.sin(y * 0.04) * 0.8)) * 0.35;
      const m = clamp(fine + streak, 0, 1);
      const i = (y * tSize + x) * 4;
      tableTex[i] = Math.round(lerp(tblB[0], tblA[0], m));
      tableTex[i + 1] = Math.round(lerp(tblB[1], tblA[1], m));
      tableTex[i + 2] = Math.round(lerp(tblB[2], tblA[2], m));
      tableTex[i + 3] = 255;
    }
  }

  // Subtle matte dark walnut grain for ramp bed (fine straight architectural grain, zero red sine zebra!)
  const wSize = 128;
  const woodTex = new Uint8Array(wSize * wSize * 4);
  for (let y = 0; y < wSize; y++) {
    for (let x = 0; x < wSize; x++) {
      const g = 0.5 + 0.5 * Math.sin(x * 0.35 + Math.sin(y * 0.05) * 0.65);
      const h = Math.sin(x * 19.3 + y * 4.7) * 43758.5;
      const micro = (h - Math.floor(h)) * 0.18;
      const m = clamp(g * 0.42 + micro, 0, 1);
      const i = (y * wSize + x) * 4;
      woodTex[i] = Math.round(lerp(woodDRGB[0], woodRGB[0], m));
      woodTex[i + 1] = Math.round(lerp(woodDRGB[1], woodRGB[1], m));
      woodTex[i + 2] = Math.round(lerp(woodDRGB[2], woodRGB[2], m));
      woodTex[i + 3] = 255;
    }
  }

  // Feathered soft contact shadow decal
  const cSize = 64;
  const contactTex = new Uint8Array(cSize * cSize * 4);
  for (let y = 0; y < cSize; y++) {
    for (let x = 0; x < cSize; x++) {
      const r = Math.hypot((x - 31.5) / 31.5, (y - 31.5) / 31.5);
      const a = Math.pow(Math.max(0, 1 - r * r), 2.2) * (isLight ? 145 : 230);
      const i = (y * cSize + x) * 4;
      contactTex[i] = 0;
      contactTex[i + 1] = 0;
      contactTex[i + 2] = 0;
      contactTex[i + 3] = Math.round(a);
    }
  }

  // ---------- Build Sweeping Curved Walnut Ramp Geometry ----------
  function buildRampMeshes() {
    const pts = meta.rampPts;
    const n = pts.length;
    const bedPos = [],
      bedNorm = [],
      bedUv = [];
    const railL = [],
      railR = [];
    const glassLPos = [],
      glassRPos = [];
    const worldUp = new Vector3(0, 1, 0);
    const thick = 0.105;
    const wallH = 0.28;

    const frames = pts.map((pt, i) => {
      const prev = pts[Math.max(0, i - 1)].p;
      const next = pts[Math.min(n - 1, i + 1)].p;
      const P = new Vector3(pt.p[0], pt.p[1], pt.p[2]);
      const T = new Vector3(next[0] - prev[0], next[1] - prev[1], next[2] - prev[2]).normalize();
      let R = new Vector3().crossVectors(T, worldUp);
      if (R.length() < 1e-4) R = new Vector3(1, 0, 0);
      R.normalize();
      const N = new Vector3().crossVectors(R, T).normalize();
      return { P, T, R, N, w: pt.w, frac: pt.frac };
    });

    const pushQuad = (arrPos, arrNorm, arrUv, a, b, c, d, nrm, u0, u1) => {
      arrPos.push(a.x, a.y, a.z, b.x, b.y, b.z, c.x, c.y, c.z);
      arrPos.push(a.x, a.y, a.z, c.x, c.y, c.z, d.x, d.y, d.z);
      for (let k = 0; k < 6; k++) arrNorm.push(nrm.x, nrm.y, nrm.z);
      if (arrUv) arrUv.push(0, u0, 1, u0, 1, u1, 0, u0, 1, u1, 0, u1);
    };

    for (let i = 0; i < n - 1; i++) {
      const fA = frames[i],
        fB = frames[i + 1];
      const wA = fA.w + 0.04,
        wB = fB.w + 0.04;
      const aTL = fA.P.clone().addScaledVector(fA.R, -wA);
      const aTR = fA.P.clone().addScaledVector(fA.R, wA);
      const bTL = fB.P.clone().addScaledVector(fB.R, -wB);
      const bTR = fB.P.clone().addScaledVector(fB.R, wB);
      pushQuad(bedPos, bedNorm, bedUv, aTL, aTR, bTR, bTL, fA.N, fA.frac * 6, fB.frac * 6);

      const aBL = aTL.clone().addScaledVector(fA.N, -thick);
      const aBR = aTR.clone().addScaledVector(fA.N, -thick);
      const bBL = bTL.clone().addScaledVector(fB.N, -thick);
      const bBR = bTR.clone().addScaledVector(fB.N, -thick);
      pushQuad(bedPos, bedNorm, bedUv, aBR, aBL, bBL, bBR, fA.N.clone().negate(), fA.frac * 6, fB.frac * 6);
      pushQuad(bedPos, bedNorm, bedUv, aBL, aTL, bTL, bBL, fA.R.clone().negate(), fA.frac * 6, fB.frac * 6);
      pushQuad(bedPos, bedNorm, bedUv, aTR, aBR, bBR, bTR, fA.R, fA.frac * 6, fB.frac * 6);

      const gA1 = aTL.clone().addScaledVector(fA.N, wallH);
      const gB1 = bTL.clone().addScaledVector(fB.N, wallH);
      const gA2 = aTR.clone().addScaledVector(fA.N, wallH);
      const gB2 = bTR.clone().addScaledVector(fB.N, wallH);
      pushQuad(glassLPos, [], null, aTL, gA1, gB1, bTL, fA.R.clone().negate(), 0, 1);
      pushQuad(glassRPos, [], null, aTR, bTR, gB2, gA2, fA.R, 0, 1);

      railL.push(gA1);
      railR.push(gA2);
    }
    const last = frames[n - 1];
    railL.push(last.P.clone().addScaledVector(last.R, -(last.w + 0.04)).addScaledVector(last.N, wallH));
    railR.push(last.P.clone().addScaledVector(last.R, last.w + 0.04).addScaledVector(last.N, wallH));

    const posts = [];
    for (let i = 4; i < n - 3; i += 8) {
      const f = frames[i];
      for (const sgn of [-1, 1]) {
        const bp = f.P.clone().addScaledVector(f.R, sgn * (f.w + 0.042)).addScaledVector(f.N, wallH * 0.45);
        posts.push([bp.x, bp.y, bp.z]);
      }
    }

    const bedGeo = new BufferGeometry();
    bedGeo.setAttribute("position", new BufferAttribute(new Float32Array(bedPos), 3));
    bedGeo.setAttribute("normal", new BufferAttribute(new Float32Array(bedNorm), 3));
    bedGeo.setAttribute("uv", new BufferAttribute(new Float32Array(bedUv), 2));
    const glGeo = new BufferGeometry();
    glGeo.setAttribute("position", new BufferAttribute(new Float32Array([...glassLPos, ...glassRPos]), 3));
    glGeo.computeVertexNormals();
    return {
      bedGeo,
      glGeo,
      railLGeo: new TubeGeometry(new CatmullRomCurve3(railL), 72, 0.025, 10, false),
      railRGeo: new TubeGeometry(new CatmullRomCurve3(railR), 72, 0.025, 10, false),
      posts,
      frames,
    };
  }
  const ramp = buildRampMeshes();

  // ---------- EXACT XY-plane Twin Brass Rails from bake.mjs `chuteFrames`! ----------
  // Every ball center sits at `p + N * R_BALL` with `z = 0`, so twin brass rods at
  // `p ± R * (R_BALL * 0.60) + N * (R_BALL * 0.16)` cradle every single ball to the exact tip!
  const chuteTubes = (meta.chuteFrames || []).map((frames) => {
    const railSpread = R_BALL * 0.60;
    const railLift = R_BALL * 0.14;
    const ptsF = frames.map((cf) => new Vector3(cf.p[0] + cf.N[0] * railLift, cf.p[1] + cf.N[1] * railLift, cf.p[2] + railSpread));
    const ptsB = frames.map((cf) => new Vector3(cf.p[0] + cf.N[0] * railLift, cf.p[1] + cf.N[1] * railLift, cf.p[2] - railSpread));
    const ptsC = frames.map((cf) => new Vector3(cf.p[0] - cf.N[0] * 0.012, cf.p[1] - cf.N[1] * 0.012, cf.p[2]));
    return {
      railFGeo: new TubeGeometry(new CatmullRomCurve3(ptsF), 32, 0.018, 10, false),
      railBGeo: new TubeGeometry(new CatmullRomCurve3(ptsB), 32, 0.018, 10, false),
      spineGeo: new TubeGeometry(new CatmullRomCurve3(ptsC), 32, 0.022, 8, false),
    };
  });

  // Per-vessel specs (backwards-compatible with single-vessel bakes!)
  const vesselList =
    meta.vessels && meta.vessels.length === shares.length
      ? meta.vessels.map((v) => ({ ...v, vessel: CONFIG.vessel || v.vessel }))
      : shares.map((_, i) => ({
          vessel: vesselType,
          radius: R_JAR,
          rimY: Y_RIM,
          floorY: Y_FLOOR,
          topR: meta.vesselTopR || R_JAR,
          botR: meta.vesselBotR || R_JAR,
          x: jarX[i],
          z: jarZ[i],
        }));

  // ---------- Build Vessel Lathe Profiles (`jar` | `tumbler` | `wine` | `bowl`) ----------
  function buildVesselProfile(type, rBase, hRim, floorY) {
    const wall = 0.028;
    if (type === "tumbler") {
      const rBot = rBase * 0.84;
      const rTop = rBase * 1.04;
      const fY = Math.max(floorY, 0.13);
      return [
        new Vector2(0, 0),
        new Vector2(rBot - 0.02, 0),
        new Vector2(rBot + wall, 0.02),
        new Vector2(rTop + wall, hRim - 0.015),
        new Vector2(rTop + wall * 0.4, hRim),
        new Vector2(rTop, hRim - 0.01),
        new Vector2(rBot, fY + 0.01),
        new Vector2(rBot - 0.03, fY),
        new Vector2(0, fY),
      ];
    }
    if (type === "wine") {
      const fY = Math.max(floorY, 0.56);
      const rMax = rBase * 1.08;
      const pts = [
        new Vector2(0, 0),
        new Vector2(rBase * 0.62, 0),
        new Vector2(rBase * 0.60, 0.025),
        new Vector2(0.055, 0.065),
        new Vector2(0.038, fY - 0.06),
      ];
      for (let k = 0; k <= 14; k++) {
        const u = k / 14;
        const y = lerp(fY, hRim, u);
        const r =
          u < 0.38
            ? rBase * 0.42 + (rMax - rBase * 0.42) * Math.sin((u / 0.38) * Math.PI * 0.5)
            : rMax - (rMax - rBase * 0.88) * Math.pow((u - 0.38) / 0.62, 2);
        pts.push(new Vector2(r + wall * 0.8, y));
      }
      pts.push(new Vector2(rBase * 0.88, hRim));
      for (let k = 14; k >= 0; k--) {
        const u = k / 14;
        const y = lerp(fY, hRim, u);
        const r =
          u < 0.38
            ? rBase * 0.42 + (rMax - rBase * 0.42) * Math.sin((u / 0.38) * Math.PI * 0.5)
            : rMax - (rMax - rBase * 0.88) * Math.pow((u - 0.38) / 0.62, 2);
        pts.push(new Vector2(r, y));
      }
      pts.push(new Vector2(0, fY));
      return pts;
    }
    if (type === "bowl") {
      const fY = Math.max(floorY, 0.11);
      const rMax = rBase * 1.18;
      const pts = [new Vector2(0, 0), new Vector2(rBase * 0.54, 0)];
      for (let k = 0; k <= 12; k++) {
        const u = k / 12;
        pts.push(new Vector2(rBase * 0.58 + (rMax - rBase * 0.58) * Math.pow(u, 0.62) + wall, lerp(fY * 0.6, hRim, u)));
      }
      pts.push(new Vector2(rMax, hRim));
      for (let k = 12; k >= 0; k--) {
        const u = k / 12;
        pts.push(new Vector2(rBase * 0.58 + (rMax - rBase * 0.58) * Math.pow(u, 0.62), lerp(fY, hRim, u)));
      }
      pts.push(new Vector2(0, fY));
      return pts;
    }
    // Default "jar"
    const rOut = rBase + wall;
    return [
      new Vector2(0, 0),
      new Vector2(rOut - 0.035, 0),
      new Vector2(rOut, 0.032),
      new Vector2(rOut, hRim - 0.04),
      new Vector2(rOut + 0.025, hRim - 0.012),
      new Vector2(rOut + 0.014, hRim + 0.018),
      new Vector2(rBase - 0.005, hRim + 0.012),
      new Vector2(rBase, hRim - 0.03),
      new Vector2(rBase, floorY + 0.02),
      new Vector2(rBase - 0.03, floorY),
      new Vector2(0, floorY),
    ];
  }
  const vesselProfiles = vesselList.map((v) => buildVesselProfile(v.vessel, v.radius, v.rimY, v.floorY));
  const rimRadius = vesselList[0].topR || R_JAR;

  // Custom Borosilicate Glass Shader: crystal-clear middle, bright Fresnel edges, dark silhouette rim,
  // greenish thick base tint, and ONE smooth curved window reflection!
  const glassVert = `
    varying vec3 vWorldPos;
    varying vec3 vWorldNormal;
    varying float vLocalY;
    void main() {
      vLocalY = position.y;
      vec4 wp = modelMatrix * vec4(position, 1.0);
      vWorldPos = wp.xyz;
      vWorldNormal = normalize(mat3(modelMatrix) * normal);
      gl_Position = projectionMatrix * viewMatrix * wp;
    }
  `;
  const glassFrag = `
    uniform vec3 uEdgeColor;
    uniform vec3 uDarkColor;
    uniform vec3 uBaseGreen;
    uniform float uHeight;
    uniform float uFloorY;
    uniform float uPulse;
    uniform vec3 uPulseColor;
    varying vec3 vWorldPos;
    varying vec3 vWorldNormal;
    varying float vLocalY;
    void main() {
      vec3 N = normalize(vWorldNormal);
      vec3 V = normalize(cameraPosition - vWorldPos);
      float ndv = abs(dot(N, V));
      float fres = pow(1.0 - ndv, 2.75);
      // Thin dark outer refraction edge right at grazing angle (gives real thick glass mass!)
      float darkRim = smoothstep(0.0, 0.22, 1.0 - ndv) * (1.0 - smoothstep(0.75, 0.99, 1.0 - ndv));
      float edgeSilhouette = smoothstep(0.72, 0.95, 1.0 - ndv);
      // ONE long smooth softbox window reflection bent naturally around the glass curve!
      vec3 R = reflect(-V, N);
      float winAz = atan(R.x, R.z);
      float winMain = exp(-pow((winAz + 0.58) / 0.16, 2.0)) * smoothstep(-0.25, 0.15, R.y) * smoothstep(0.85, 0.45, R.y);
      float winSoft = exp(-pow((winAz - 1.12) / 0.26, 2.0)) * smoothstep(-0.15, 0.18, R.y) * smoothstep(0.75, 0.40, R.y) * 0.42;
      // Subtle green borosilicate tint concentrated inside the heavy solid base punt
      float baseTint = smoothstep(uFloorY + 0.18, 0.0, vLocalY);
      float hNorm = clamp(vLocalY / max(0.1, uHeight), 0.0, 1.0);
      float topRim = smoothstep(0.955, 0.998, hNorm);

      vec3 col = mix(uDarkColor, uEdgeColor, smoothstep(0.15, 0.85, fres + winMain));
      col = mix(col, uBaseGreen, baseTint * 0.72);
      col += uEdgeColor * (winMain * 0.92 + winSoft * 0.55);
      col = mix(col, uPulseColor, topRim * uPulse * 0.85);
      col += uEdgeColor * topRim * 0.35;

      // Crystal-clear center (~0.025), thick bright edges (~0.55-0.78), subtle heavy base (~0.45)
      float alpha = 0.022 + fres * 0.46 + edgeSilhouette * 0.26 + darkRim * 0.04 + (winMain * 0.34 + winSoft * 0.14) + baseTint * 0.44 + topRim * 0.48;
      gl_FragColor = vec4(col, clamp(alpha, 0.0, 0.86));
    }
  `;

  // Circular soft sprite texture for dust motes (eliminates harsh tiny squares!)
  const dustSize = 32;
  const dustTex = new Uint8Array(dustSize * dustSize * 4);
  for (let y = 0; y < dustSize; y++) {
    for (let x = 0; x < dustSize; x++) {
      const r = Math.hypot((x - 15.5) / 15.5, (y - 15.5) / 15.5);
      const a = Math.pow(Math.max(0, 1 - r), 2.2) * 255;
      const i = (y * dustSize + x) * 4;
      dustTex[i] = 255;
      dustTex[i + 1] = 255;
      dustTex[i + 2] = 255;
      dustTex[i + 3] = Math.round(a);
    }
  }

  // ---------- 9-Shot Purpose-Composed Cinema Camera Rig (16:9 AND 9:16 Tall!) ----------
  const sStart = cuts[shotIdx] * duration;
  const sEnd = cuts[shotIdx + 1] * duration;
  const u = clamp((tSec - sStart) / Math.max(0.001, sEnd - sStart), 0, 1);
  const ue = easeInOutCubic(u);
  const uo = easeOutCubic(u);

  const heroFirst = ballPos[0] || [-2.5, 4.5, -2.5];
  const heroLast = ballPos[totalBalls - 1] || [1.8, 1.2, 0];
  const minX = Math.min(...vesselList.map((v, i) => jarX[i] - v.topR));
  const maxX = Math.max(...vesselList.map((v, i) => jarX[i] + v.topR));
  const vesselSpan = maxX - minX + 0.16;
  const targetLastX = jarX[meta.ballJar[totalBalls - 1]];

  let eye = [0, 2.0, 7.5];
  let look = [0, 1.4, 0];
  let fov = 36;
  let dofBlur = 0;
  let dofMode = "radial";

  if (isVertical) {
    // === 9:16 TALL PORTRAIT CAMERA RIG ===
    // Exact math: vessels stand at 62%–80% height, span 8%–88% width, ramp fills upper 55%, ZERO empty floor!
    const vFov = 50;
    const wPerD = 2 * Math.tan(((vFov * Math.PI) / 180) * 0.5) * aspect;
    const tightDist = vesselSpan / (0.80 * wPerD); // spans 80% width inside 8%..88%!
    const heroLookY = tightDist * 2 * Math.tan(((vFov * Math.PI) / 180) * 0.5) * 0.30; // puts table y=0 at ~80% down!
    const heroLookX = 0.08; // slight breathing room on right edge for social buttons
    if (shotIdx === 0) {
      if (CONFIG.openHook === "flood") {
        // Thumb-stop flood framing right on frame 1!
        eye = [0.22, 4.85, 5.2];
        look = [0.0, 4.35, -0.65];
        fov = 48;
      } else {
        // Sharp opening macro on Ball #1 (no blur by default on 9:16; opt-in via CONFIG.openBlur)
        const b0 = heroFirst;
        eye = [b0[0] + lerp(0.32, 0.42, ue), b0[1] + lerp(0.18, 0.30, ue), b0[2] + lerp(1.32, 1.68, ue)];
        look = [b0[0], b0[1], b0[2]];
        fov = 38;
        dofBlur = openBlurPx > 0 ? (1 - smoothstep(0.08, 0.52, u)) * openBlurPx : 0;
        dofMode = "full";
      }
    } else if (shotIdx === 1) {
      // Hero Ball #1 arriving at gate & seeding vessel 1 (all vessels inside safe margins!)
      eye = [heroLookX, heroLookY * 0.92, tightDist * 0.98];
      look = [heroLookX, heroLookY * 0.92, -0.1];
      fov = vFov;
    } else if (shotIdx === 2) {
      // Equal/next-10 seeding: vessels at 62%–80% height, ramp filling upper 55%
      eye = [lerp(heroLookX + 0.35, heroLookX - 0.25, ue), heroLookY, tightDist];
      look = [heroLookX, heroLookY, -0.1];
      fov = vFov;
    } else if (shotIdx === 3) {
      // Ramp flood rushing dramatically down the upper 55% of the tall phone frame!
      eye = [lerp(0.35, -0.25, ue), lerp(5.3, 4.6, ue), lerp(5.4, 5.9, ue)];
      look = [0.0, lerp(5.1, 4.2, ue), -0.65];
      fov = 48;
    } else if (shotIdx === 4) {
      // High overhead tight look straight through the brass fan into ALL vessels + packed ramp (ceiling raised to 13.0!)
      eye = [heroLookX, lerp(10.6, 10.0, ue), lerp(2.55, 2.15, ue)];
      look = [heroLookX, 2.0, -0.55];
      fov = 50;
    } else if (shotIdx === 5) {
      // Slow-motion macro right at the brass rail lips & glass rims!
      eye = [lerp(-0.95, 0.95, ue), Y_RIM + lerp(0.55, 0.42, ue), lerp(5.1, 4.7, ue)];
      look = [lerp(-0.18, 0.18, ue), Y_RIM + 0.14, 0.0];
      fov = 42;
    } else if (shotIdx === 6) {
      // Full-width low front glide: all vessels 62%–80% height, bold numbers on slate plinth!
      eye = [lerp(heroLookX - 0.35, heroLookX + 0.35, ue), heroLookY * 0.96, tightDist];
      look = [heroLookX, heroLookY * 0.96, 0.0];
      fov = vFov;
    } else if (shotIdx === 7) {
      // Quiet tracking cut following the lone last ball (with optional hesitation above hesitateOver!)
      const follow = smoothstep(0.0, 0.80, u);
      eye = [lerp(0.35, heroLookX, follow), lerp(4.1, heroLookY * 0.94, follow), lerp(6.8, tightDist * 0.96, follow)];
      look = [lerp(heroLast[0] * 0.35, heroLookX, follow), lerp(heroLast[1], heroLookY * 0.92, follow), lerp(heroLast[2], 0.0, follow)];
      fov = lerp(44, vFov, follow);
    } else {
      // Calm callback portrait end: vessels 62%–80% height, ramp upper 55%, title cleanly above ramp!
      const settle = easeOutExpo(u);
      eye = [heroLookX, heroLookY, lerp(tightDist * 0.98, tightDist * 1.03, settle)];
      look = [heroLookX, heroLookY + 0.15, -0.1];
      fov = vFov;
    }
  } else {
    // === 16:9 WIDE CINEMA CAMERA RIG ===
    if (shotIdx === 0) {
      // Shot 1: Macro straight ahead of Ball #1 rolling towards us — OUT OF FOCUS into razor-sharp focus!
      const b0 = heroFirst;
      eye = [b0[0] + lerp(1.15, 1.32, ue), b0[1] + lerp(0.18, 0.30, ue), b0[2] - lerp(0.68, 0.42, ue)];
      look = [b0[0], b0[1] + 0.02, b0[2]];
      fov = lerp(32, 36, ue);
      dofBlur = (1 - smoothstep(0.10, 0.56, u)) * 9.5;
      dofMode = "full";
    } else if (shotIdx === 1) {
      // Shot 2: Intimate tracking of Ball #1 down the walnut curve, through brass gate into Jar 1
      eye = [lerp(-1.55, -1.15, ue), lerp(4.45, 2.55, ue), lerp(2.15, 5.45, ue)];
      look = [lerp(heroFirst[0] * 0.5, jarX[0] * 0.72, smoothstep(0.35, 0.95, u)), lerp(heroFirst[1], 1.15, smoothstep(0.45, 1.0, u)), lerp(heroFirst[2], 0.0, smoothstep(0.45, 1.0, u))];
      fov = 38;
      dofBlur = 0;
    } else if (shotIdx === 2) {
      // Shot 3: Wide front-3/4 showcasing the 5 jars seeding & brass gate swinging
      eye = [lerp(2.45, -1.35, ue), lerp(2.95, 2.28, ue), lerp(8.45, 7.95, ue)];
      look = [0.0, 1.38, -0.25];
      fov = 36;
      dofBlur = 0;
    } else if (shotIdx === 3) {
      // Shot 4: Flood erupts! Dramatic low macro beside the wide walnut ramp watching 3-4 balls abreast!
      eye = [lerp(2.65, 2.05, uo), lerp(4.52, 4.02, ue), lerp(0.15, -0.35, ue)];
      look = [lerp(-0.55, 0.25, ue), lerp(4.15, 3.65, ue), lerp(-2.55, -1.95, ue)];
      fov = 40;
      dofBlur = 0;
    } else if (shotIdx === 4) {
      // Shot 5: Dramatic top-down looking right through the sweeping brass fan into all 5 filling jars
      eye = [lerp(-0.22, 0.22, ue), lerp(7.45, 6.85, ue), lerp(2.25, 1.95, ue)];
      look = [0.0, 0.85, -0.05];
      fov = 42;
      dofBlur = 0;
    } else if (shotIdx === 5) {
      // Shot 6: Slow-motion macro right at the brass twin-rail lips & crystal glass rims!
      eye = [lerp(-1.65, 1.45, ue), Y_RIM + lerp(0.45, 0.28, ue), lerp(4.85, 4.55, ue)];
      look = [lerp(-0.35, 0.35, ue), Y_RIM + 0.02, 0.0];
      fov = 33;
      dofBlur = 0;
    } else if (shotIdx === 6) {
      // Shot 7: Low front table glide across all 5 glass jars showing exact share heights & etched glass labels
      eye = [lerp(-1.65, 1.35, ue), lerp(1.38, 1.56, ue), lerp(8.35, 7.85, ue)];
      look = [lerp(-0.2, 0.2, ue), Y_RIM * 0.56, 0.0];
      fov = 35;
      dofBlur = 0;
    } else if (shotIdx === 7) {
      // Shot 8: Quiet tracking cut following the lone last ball down the empty ramp into its final pocket
      const follow = smoothstep(0.0, 0.82, u);
      eye = [lerp(1.55, targetLastX * 0.62 + 0.85, follow), lerp(4.15, Y_RIM * 0.88, follow), lerp(1.85, 4.95, follow)];
      look = [lerp(heroLast[0] * 0.72, targetLastX, smoothstep(0.45, 0.9, u)), lerp(heroLast[1], Y_RIM * 0.52, smoothstep(0.55, 0.92, u)), lerp(heroLast[2], 0.0, smoothstep(0.5, 0.9, u))];
      fov = lerp(37, 35, follow);
      dofBlur = 0;
    } else {
      // Shot 9: Serene wide callback pullback framing the full room, empty ramp & all 5 settled jars
      const settle = easeOutExpo(u);
      eye = [lerp(0.28, 0.0, settle), lerp(1.85, 2.22, settle), lerp(8.55, 9.45, settle)];
      look = [0.0, lerp(1.22, 1.58, settle), lerp(0.0, -0.22, settle)];
      fov = 36;
      dofBlur = 0;
    }
  }

  // Subtle living breathing micro-drift
  eye = [eye[0] + Math.sin(tSec * 0.42) * 0.015, eye[1] + Math.cos(tSec * 0.35) * 0.01, eye[2]];

  // ---------- Exact Camera Projection (for crisp etched vessel labels!) ----------
  const camPos = new Vector3(eye[0], eye[1], eye[2]);
  const camTarget = new Vector3(look[0], look[1], look[2]);
  const fwd = new Vector3().subVectors(camTarget, camPos).normalize();
  const right = new Vector3().crossVectors(fwd, new Vector3(0, 1, 0)).normalize();
  const up = new Vector3().crossVectors(right, fwd).normalize();
  const tanHalfFov = Math.tan(((fov * Math.PI) / 180) * 0.5);

  function projectPoint(wx, wy, wz) {
    const v = new Vector3(wx - camPos.x, wy - camPos.y, wz - camPos.z);
    const cz = v.dot(fwd);
    if (cz <= 0.1) return null;
    const ndcX = v.dot(right) / (cz * tanHalfFov * aspect);
    const ndcY = v.dot(up) / (cz * tanHalfFov);
    return { x: (ndcX * 0.5 + 0.5) * width, y: (0.5 - ndcY * 0.5) * height, depth: cz, scale: 1 / cz };
  }

  // Etched glass print visible when viewing vessel fronts cleanly (hidden in macro Ball #1, flood ramp, top-down & slow-mo macro)
  const labelOpacity =
    shotIdx === 0 || shotIdx === 3 || shotIdx === 4 || shotIdx === 5
      ? 0.0
      : shotIdx === 1
      ? smoothstep(0.62, 0.96, u) * 0.92
      : 0.98;

  // Title ONLY at the calm ending (last <= 2.0s by default!)
  const endTitleOp = smoothstep(resolvedEndTitleStart, Math.min(duration - 0.15, resolvedEndTitleStart + 0.55), tSec);
  const chuteActiveFade = 1 - smoothstep(duration * 0.86, duration * 0.92, tSec);

  // Subtle floating dust motes in skylight shaft
  const dustCount = CONFIG.dustMotes ? 52 : 0;
  const dustPositions = new Float32Array(dustCount * 3);
  for (let i = 0; i < dustCount; i++) {
    const a = i * 2.39996;
    const rr = 0.7 + ((i * 37) % 100) / 100 * 3.6;
    const by = 0.7 + ((i * 53) % 100) / 100 * 6.0;
    dustPositions[i * 3] = Math.cos(a) * rr + Math.sin(tSec * 0.22 + i * 1.1) * 0.14;
    dustPositions[i * 3 + 1] = by - (((tSec * 0.04 + i * 0.13) % 1) * 0.95) + 0.45;
    dustPositions[i * 3 + 2] = Math.sin(a) * rr * 0.85 - 0.5;
  }

  const sconceAngles = [-1.08, -0.46, 0.46, 1.08];
  const tableWidth = Math.max(4.8, vesselSpan + 0.92);

  return (
    <div style={{ position: "relative", width, height, overflow: "hidden", background: pal.bg }}>
      <div
        style={{
          position: "absolute",
          inset: 0,
          transform: dofMode === "full" && dofBlur > 0.25 ? "scale(1.045)" : "none",
          filter: dofMode === "full" && dofBlur > 0.25 ? `blur(${(dofBlur * CONFIG.dofStrength).toFixed(2)}px)` : "none",
        }}
      >
        <Canvas
          shadows="percentage"
          gl={{ toneMappingExposure: CONFIG.exposure }}
          camera={{ position: eye, lookAt: look, fov, near: 0.1, far: 45 }}
        >
        <color attach="background" args={[pal.bg]} />
        <fog attach="fog" args={[pal.bg, isLight ? 13 : 9.8, isLight ? 26 : 22]} />

        <dataTexture
          attach="environment"
          args={[envData, envW, envH, RGBAFormat, FloatType]}
          mapping={EquirectangularReflectionMapping}
          needsUpdate
        />

        {/* Warm key + cool rim + soft studio bounce */}
        <ambientLight intensity={pal.ambInt} color={isLight ? "#fff9ef" : "#d8cbb8"} />
        <hemisphereLight args={[isLight ? "#ffffff" : "#ffecd0", isLight ? "#9c9488" : "#1d1814", isLight ? 0.65 : 0.34]} />
        <spotLight
          castShadow
          position={[0.45, 9.2, 1.85]}
          intensity={isLight ? 78 : 112}
          angle={0.72}
          penumbra={0.9}
          color="#fff1da"
          shadow-mapSize={[1024, 1024]}
          shadow-bias={-0.0003}
          shadow-radius={4}
        />
        <directionalLight
          castShadow
          position={[-4.8, 6.4, 4.6]}
          intensity={pal.keyInt}
          color="#ffe6c7"
          shadow-mapSize={[1024, 1024]}
          shadow-camera-left={-6}
          shadow-camera-right={6}
          shadow-camera-top={7}
          shadow-camera-bottom={-3}
          shadow-camera-far={24}
          shadow-bias={-0.0003}
          shadow-radius={4}
        />
        <directionalLight position={[5.6, 3.8, -3.6]} intensity={isLight ? 0.85 : 1.55} color="#a9c8f5" />
        <pointLight position={[0, 1.15, 1.8]} intensity={isLight ? 0.5 : 1.15} distance={8} color="#ffdfb5" />

        {/* === ARCHITECTURAL STUDIO ROOM (tall walls + raised ceiling at y=13.0 so overhead cameras stay clear!) === */}
        <mesh position={[0, 6.2, -0.5]}>
          <cylinderGeometry args={[6.8, 6.8, 16.0, 56, 1, true]} />
          <meshStandardMaterial side={BackSide} roughness={0.88} metalness={0.01} envMapIntensity={0.22}>
            <dataTexture
              attach="map"
              args={[tileTex, tileSize, tileSize, RGBAFormat]}
              colorSpace={SRGBColorSpace}
              wrapS={RepeatWrapping}
              wrapT={RepeatWrapping}
              repeat={[14, 9]}
              magFilter={LinearFilter}
              needsUpdate
            />
          </meshStandardMaterial>
        </mesh>

        {/* Coffered circular ceiling around skylight oculus (raised high for 9:16 overhead shots!) */}
        <mesh position={[0, 13.0, -0.5]} rotation={[Math.PI / 2, 0, 0]}>
          <ringGeometry args={[2.35, 7.0, 48]} />
          <meshStandardMaterial
            color={isLight ? "#C9C2B6" : "#342C25"}
            emissive={isLight ? "#DDD5C8" : "#221B16"}
            emissiveIntensity={isLight ? 0.25 : 0.35}
            roughness={0.88}
          />
        </mesh>
        <group position={[0, 13.05, -0.5]}>
          <mesh rotation={[Math.PI / 2, 0, 0]}>
            <circleGeometry args={[2.38, 48]} />
            <meshBasicMaterial color={pal.skylight} toneMapped={false} side={DoubleSide} />
          </mesh>
          {[0, 1, 2, 3, 4, 5].map((k) => (
            <mesh key={k} rotation={[0, (k * Math.PI) / 6, 0]} position={[0, -0.04, 0]}>
              <boxGeometry args={[4.76, 0.06, 0.07]} />
              <meshStandardMaterial color={pal.steel} metalness={0.75} roughness={0.35} />
            </mesh>
          ))}
          <mesh rotation={[Math.PI / 2, 0, 0]} position={[0, -0.04, 0]}>
            <torusGeometry args={[2.34, 0.09, 12, 48]} />
            <meshStandardMaterial color={pal.steel} metalness={0.75} roughness={0.35} />
          </mesh>
        </group>

        {/* Smooth vertical-fade Skylight Haze */}
        <mesh position={[0, 5.6, -0.5]}>
          <cylinderGeometry args={[2.3, 4.4, 8.2, 40, 1, true]} />
          <shaderMaterial
            transparent
            depthWrite={false}
            blending={AdditiveBlending}
            side={DoubleSide}
            uniforms={{
              uColor: { value: new Color(isLight ? "#FFF8EB" : "#FFE2B2") },
              uOp: { value: isLight ? 0.025 : 0.048 },
            }}
            vertexShader="varying vec2 vUv; varying vec3 vN; varying vec3 vV; void main(){ vUv=uv; vec4 wp=modelMatrix*vec4(position,1.0); vN=normalize(mat3(modelMatrix)*normal); vV=normalize(cameraPosition-wp.xyz); gl_Position=projectionMatrix*viewMatrix*wp; }"
            fragmentShader="uniform vec3 uColor; uniform float uOp; varying vec2 vUv; varying vec3 vN; varying vec3 vV; void main(){ float vFade = smoothstep(0.0, 0.65, vUv.y) * smoothstep(1.0, 0.85, vUv.y); float edge = pow(abs(dot(normalize(vN), normalize(vV))), 0.9); gl_FragColor = vec4(uColor, uOp * vFade * edge); }"
          />
        </mesh>

        {/* Wall sconces */}
        {sconceAngles.map((ang, i) => {
          const sx = Math.sin(ang) * 6.45;
          const sz = -Math.cos(ang) * 6.45 - 0.5;
          return (
            <group key={i} position={[sx, 3.4 + (i % 2) * 1.25, sz]} rotation={[0, -ang, 0]}>
              <mesh>
                <cylinderGeometry args={[0.14, 0.14, 0.24, 16]} />
                <meshStandardMaterial color={pal.brass} metalness={0.85} roughness={0.28} />
              </mesh>
              <mesh position={[0, 0, 0.1]}>
                <sphereGeometry args={[0.12, 16, 12]} />
                <meshBasicMaterial color="#FFE2B3" toneMapped={false} />
              </mesh>
              <pointLight position={[0, 0, 0.65]} intensity={isLight ? 0.6 : 3.2} distance={5.8} color="#FFCF8F" />
            </group>
          );
        })}

        {/* Upper recessed doorway */}
        {!isVertical && (
          <group position={[-4.22, 5.95, -1.55]} rotation={[0, 0.62, 0]}>
            <mesh>
              <boxGeometry args={[1.38, 1.52, 0.24]} />
              <meshStandardMaterial color={pal.steel} roughness={0.4} metalness={0.6} />
            </mesh>
            <mesh position={[0, -0.02, 0.08]}>
              <boxGeometry args={[1.16, 1.32, 0.18]} />
              <meshBasicMaterial color="#070605" />
            </mesh>
          </group>
        )}

        {/* Quiet honed checkered marble floor */}
        <mesh position={[0, -0.92, 0]} rotation={[-Math.PI / 2, 0, 0]} receiveShadow>
          <circleGeometry args={[7.6, 64]} />
          <meshStandardMaterial roughness={0.38} metalness={0.05} envMapIntensity={0.28}>
            <dataTexture
              attach="map"
              args={[floorTex, flSize, flSize, RGBAFormat]}
              colorSpace={SRGBColorSpace}
              wrapS={RepeatWrapping}
              wrapT={RepeatWrapping}
              repeat={[6, 6]}
              magFilter={LinearFilter}
              needsUpdate
            />
          </meshStandardMaterial>
        </mesh>

        {/* === QUIET HONED DARK SLATE / SMOKED WALNUT PLINTH TABLE (deep fascia at 9:16 holds etched numbers!) === */}
        <group position={[0, 0, 0]}>
          <mesh position={[0, isVertical ? -0.44 : -0.105, 0]} receiveShadow castShadow>
            <boxGeometry args={[tableWidth, isVertical ? 0.88 : 0.21, 2.04]} />
            <meshStandardMaterial roughness={0.46} metalness={0.06} envMapIntensity={0.34}>
              <dataTexture
                attach="map"
                args={[tableTex, tSize, tSize, RGBAFormat]}
                colorSpace={SRGBColorSpace}
                wrapS={RepeatWrapping}
                wrapT={RepeatWrapping}
                repeat={[3, 1]}
                magFilter={LinearFilter}
                needsUpdate
              />
            </meshStandardMaterial>
          </mesh>
          {/* Thin brushed brass inlay front reveal */}
          <mesh position={[0, isVertical ? -0.04 : -0.105, 1.024]}>
            <boxGeometry args={[tableWidth + 0.01, 0.028, 0.012]} />
            <meshStandardMaterial color={pal.brass} metalness={0.92} roughness={0.24} />
          </mesh>
          {!isVertical &&
            [-tableWidth * 0.36, tableWidth * 0.36].map((lx) => (
              <mesh key={lx} position={[lx, -0.56, 0]} castShadow receiveShadow>
                <boxGeometry args={[0.42, 0.72, 1.32]} />
                <meshStandardMaterial color={pal.steel} roughness={0.5} metalness={0.62} />
              </mesh>
            ))}
        </group>

        {/* === WIDE SWEEPING SATIN WALNUT RAMP (fine quiet grain!) === */}
        <mesh geometry={ramp.bedGeo} castShadow receiveShadow>
          <meshStandardMaterial roughness={0.54} metalness={0.03} envMapIntensity={0.28}>
            <dataTexture
              attach="map"
              args={[woodTex, wSize, wSize, RGBAFormat]}
              colorSpace={SRGBColorSpace}
              wrapS={RepeatWrapping}
              wrapT={RepeatWrapping}
              repeat={[1, 4]}
              magFilter={LinearFilter}
              needsUpdate
            />
          </meshStandardMaterial>
        </mesh>
        <mesh geometry={ramp.glGeo} renderOrder={4}>
          <meshPhysicalMaterial
            color="#E4EFEA"
            roughness={0.06}
            metalness={0.04}
            transparent
            opacity={0.11}
            clearcoat={1}
            clearcoatRoughness={0.06}
            side={DoubleSide}
            depthWrite={false}
          />
        </mesh>
        <mesh geometry={ramp.railLGeo} castShadow>
          <meshStandardMaterial color={pal.brass} metalness={0.92} roughness={0.24} />
        </mesh>
        <mesh geometry={ramp.railRGeo} castShadow>
          <meshStandardMaterial color={pal.brass} metalness={0.92} roughness={0.24} />
        </mesh>
        {ramp.posts.map((p, i) => (
          <mesh key={i} position={p}>
            <cylinderGeometry args={[0.016, 0.016, 0.28, 8]} />
            <meshStandardMaterial color={pal.brass} metalness={0.88} roughness={0.26} />
          </mesh>
        ))}

        {/* === SCULPTURAL BRASS SORTING GATE (cleanly mounted behind the XY-plane rail fan!) === */}
        <group position={[meta.gatePivot[0], meta.gatePivot[1], meta.gatePivot[2]]}>
          <mesh position={[0, 0.14, -0.22]}>
            <boxGeometry args={[0.58, 0.28, 0.14]} />
            <meshStandardMaterial color={pal.steel} metalness={0.78} roughness={0.34} />
          </mesh>
          <mesh position={[0, -meta.gatePivot[1] * 0.5, -0.78]}>
            <cylinderGeometry args={[0.052, 0.062, meta.gatePivot[1] + 0.35, 16]} />
            <meshStandardMaterial color={pal.steel} metalness={0.78} roughness={0.34} />
          </mesh>
          <mesh position={[0, 0.14, -0.48]}>
            <boxGeometry args={[0.18, 0.14, 0.62]} />
            <meshStandardMaterial color={pal.steel} metalness={0.78} roughness={0.34} />
          </mesh>
          {/* Brass pivot hub */}
          <mesh position={[0, 0, -0.06]} rotation={[Math.PI / 2, 0, 0]}>
            <cylinderGeometry args={[0.13, 0.13, 0.32, 24]} />
            <meshStandardMaterial color={pal.brass} metalness={0.92} roughness={0.22} />
          </mesh>
          {/* Active share dot on hub */}
          <mesh position={[0, 0, 0.12]}>
            <sphereGeometry args={[0.042, 16, 12]} />
            <meshBasicMaterial color={chuteActiveFade > 0.05 ? (shareColors[activeGateJar] || CONFIG.accent) : pal.brass} toneMapped={false} />
          </mesh>
          {/* Pivoting brass diverter arm seated cleanly behind the twin rails */}
          <group position={[0, 0, -0.14]} rotation={[0, 0, gateAngle]}>
            <mesh position={[0, -0.24, 0]}>
              <boxGeometry args={[0.18, 0.42, 0.08]} />
              <meshStandardMaterial color={pal.brass} metalness={0.92} roughness={0.22} />
            </mesh>
          </group>
        </group>

        {/* === EXACT XY-PLANE TWIN BRASS GUIDE RAILS (cradling every ball to the exit tip!) === */}
        {chuteTubes.map((ch, i) => {
          const isLit = i === activeGateJar && chuteActiveFade > 0.02;
          return (
            <group key={i}>
              <mesh geometry={ch.railFGeo}>
                <meshStandardMaterial color={pal.brass} metalness={0.92} roughness={0.22} />
              </mesh>
              <mesh geometry={ch.railBGeo}>
                <meshStandardMaterial color={pal.brass} metalness={0.92} roughness={0.22} />
              </mesh>
              <mesh geometry={ch.spineGeo}>
                <meshStandardMaterial
                  color={isLit ? shareColors[i] : pal.brass}
                  metalness={0.82}
                  roughness={0.26}
                  emissive={isLit ? shareColors[i] : "#000000"}
                  emissiveIntensity={isLit ? 0.22 * chuteActiveFade : 0}
                />
              </mesh>
            </group>
          );
        })}

        {/* === GLAZED CERAMIC BALLS (baked contact AO + broad soft skylight glaze!) === */}
        <instancedMesh args={[undefined, undefined, totalBalls]} frustumCulled={false} renderOrder={2} castShadow receiveShadow>
          <instancedBufferAttribute attach="instanceMatrix" args={[matrices, 16]} />
          <instancedBufferAttribute attach="instanceColor" args={[colors, 3]} />
          <sphereGeometry args={[R_BALL, 28, 22]} />
          <meshPhysicalMaterial
            roughness={0.23}
            metalness={0.02}
            clearcoat={0.88}
            clearcoatRoughness={0.14}
            reflectivity={0.85}
            envMapIntensity={1.22}
          />
        </instancedMesh>

        {/* === SUB-FRAME MOTION BLUR TRAILS (only on fast-moving & falling balls!) === */}
        {mbCount > 0 && (
          <instancedMesh key={`mb-${mbCount}`} args={[undefined, undefined, mbCount]} frustumCulled={false} renderOrder={1}>
            <instancedBufferAttribute attach="instanceMatrix" args={[mbMatrices, 16]} />
            <instancedBufferAttribute attach="instanceColor" args={[mbColors, 3]} />
            <sphereGeometry args={[R_BALL, 14, 12]} />
            <meshStandardMaterial transparent opacity={0.11} depthWrite={false} roughness={0.35} />
          </instancedMesh>
        )}

        {/* === BOROSILICATE GLASS VESSELS (mixed per-share jar | tumbler | wine | bowl!) === */}
        {vesselList.map((vs, i) => {
          const jx = jarX[i];
          const isJumping = tSec - lastCountJump[i] < 0.16 && tSec >= lastCountJump[i];
          const rimPulse = isJumping ? 1 - (tSec - lastCountJump[i]) / 0.16 : 0;
          return (
            <group key={i} position={[jx, 0, jarZ[i]]}>
              {/* Grounded feathered contact shadow */}
              <mesh position={[0, 0.005, 0]} rotation={[-Math.PI / 2, 0, 0]}>
                <planeGeometry args={[vs.topR * 2.65, vs.topR * 2.65]} />
                <meshBasicMaterial transparent depthWrite={false}>
                  <dataTexture attach="map" args={[contactTex, cSize, cSize, RGBAFormat]} magFilter={LinearFilter} needsUpdate />
                </meshBasicMaterial>
              </mesh>
              {/* Soft subtle colored caustic glow inside base */}
              <mesh position={[0, 0.007, 0]} rotation={[-Math.PI / 2, 0, 0]}>
                <circleGeometry args={[vs.botR * 0.92, 32]} />
                <meshBasicMaterial
                  color={shareColors[i]}
                  transparent
                  opacity={Math.min(0.18, (liveCounts[i] / Math.max(1, shares[i].count)) * 0.14)}
                  blending={AdditiveBlending}
                  depthWrite={false}
                />
              </mesh>
              {/* Subtle brushed brass coaster ring */}
              <mesh position={[0, 0.008, 0]} rotation={[-Math.PI / 2, 0, 0]}>
                <ringGeometry args={[vs.botR * 0.92, vs.botR * 1.04, 48]} />
                <meshStandardMaterial color={pal.brass} metalness={0.88} roughness={0.28} />
              </mesh>
              {/* Custom Fresnel Borosilicate Glass Shader */}
              <mesh renderOrder={6}>
                <latheGeometry args={[vesselProfiles[i], 48]} />
                <shaderMaterial
                  vertexShader={glassVert}
                  fragmentShader={glassFrag}
                  transparent
                  depthWrite={false}
                  uniforms={{
                    uEdgeColor: { value: new Color(pal.glassEdgeColor) },
                    uDarkColor: { value: new Color(pal.glassDarkColor) },
                    uBaseGreen: { value: new Color(pal.glassBaseGreen) },
                    uHeight: { value: vs.rimY },
                    uFloorY: { value: vs.floorY },
                    uPulse: { value: rimPulse },
                    uPulseColor: { value: new Color(shareColors[i]) },
                  }}
                />
              </mesh>
              {/* Thin crisp glass top rim lip */}
              <mesh position={[0, vs.rimY, 0]} rotation={[Math.PI / 2, 0, 0]} renderOrder={8}>
                <torusGeometry args={[vs.topR + 0.014, 0.012, 10, 48]} />
                <meshStandardMaterial
                  color={rimPulse > 0.02 ? shareColors[i] : pal.glassEdgeColor}
                  emissive={rimPulse > 0.02 ? shareColors[i] : pal.glassEdgeColor}
                  emissiveIntensity={0.08 + rimPulse * 0.55}
                  roughness={0.08}
                  metalness={0.25}
                  transparent
                  opacity={0.72}
                />
              </mesh>
            </group>
          );
        })}

        {/* Floating dust motes (circular soft sprite — zero harsh white squares!) */}
        {dustCount > 0 && (
          <points>
            <bufferGeometry>
              <bufferAttribute attach="attributes-position" args={[dustPositions, 3]} />
            </bufferGeometry>
            <pointsMaterial
              size={0.045}
              color={isLight ? "#FFFFFF" : "#FFE7C2"}
              transparent
              opacity={isLight ? 0.22 : 0.34}
              alphaTest={0.01}
              depthWrite={false}
              blending={AdditiveBlending}
            >
              <dataTexture attach="map" args={[dustTex, dustSize, dustSize, RGBAFormat]} magFilter={LinearFilter} needsUpdate />
            </pointsMaterial>
          </points>
        )}
        </Canvas>
      </div>

      {/* === SOFT VIGNETTE === */}
      <div
        style={{
          position: "absolute",
          inset: 0,
          pointerEvents: "none",
          background: `radial-gradient(ellipse 84% 78% at 50% 48%, transparent 50%, ${pal.vignette} 100%)`,
        }}
      />

      {/* === FINE DETERMINISTIC FILM GRAIN (integer-pixel tiled dot matrix, zero Skia drift) === */}
      {CONFIG.grainOpacity > 0 && (
        <div
          style={{
            position: "absolute",
            inset: 0,
            pointerEvents: "none",
            opacity: CONFIG.grainOpacity,
            backgroundImage:
              "radial-gradient(rgba(255,255,255,0.34) 0.5px, transparent 0.6px), radial-gradient(rgba(0,0,0,0.36) 0.5px, transparent 0.6px)",
            backgroundSize: "4px 4px, 5px 5px",
            backgroundPosition: "0px 0px, 2px 3px",
          }}
        />
      )}

      {/* === LABELS: 9:16 ON DARK SLATE PLINTH IN FRONT OF VESSELS (>=7% W num, >=3.6% W name); 16:9 ON GLASS ABOVE PILE === */}
      {labelOpacity > 0.02 && (() => {
        const pileTops = (meta.checks && meta.checks.jarTopY) || [Y_FLOOR + (Y_RIM - Y_FLOOR) * 0.6];
        const maxPileY = Math.max(...pileTops);
        const widePrintY = clamp(lerp(maxPileY, Y_RIM, 0.56), maxPileY + 0.16, Y_RIM - 0.14);
        return vesselList.map((vs, i) => {
          const jx = jarX[i];
          const printY = isVertical ? -0.34 : widePrintY;
          const printZ = isVertical ? 1.04 : jarZ[i] + vs.topR + 0.04;
          const pt = projectPoint(jx, printY, printZ);
          if (!pt || pt.x < width * 0.05 || pt.x > width * 0.94 || pt.y < -80 || pt.y > height + 80) return null;

          const textStr = formatVal(liveCounts[i], shares[i].count);
          const numSize = isVertical
            ? clamp(width * 0.072 * (textStr.length >= 4 ? 0.88 : 1.0), 66, 98)
            : clamp(Math.max(height * 0.056, unit * 0.056) * clamp(pt.scale * 7.8, 0.76, 1.12), 28, 88);
          const lblSize = isVertical
            ? clamp(width * 0.036, 36, 48)
            : clamp(numSize * 0.30, 19, 34);
          const isJumping = tSec - lastCountJump[i] < 0.14 && tSec >= lastCountJump[i];
          const popScale = isJumping ? 1 + (1 - (tSec - lastCountJump[i]) / 0.14) * 0.08 : 1;

          return (
            <div
              key={i}
              style={{
                position: "absolute",
                left: pt.x,
                top: pt.y,
                transform: `translate(-50%, -50%) scale(${popScale.toFixed(3)})`,
                opacity: labelOpacity,
                textAlign: "center",
                pointerEvents: "none",
                whiteSpace: "nowrap",
              }}
            >
              <div
                style={{
                  fontFamily: `"${CONFIG.displayFont}", Inter, sans-serif`,
                  fontWeight: 700,
                  fontSize: numSize,
                  lineHeight: 0.96,
                  color: pal.labelInk,
                  fontVariantNumeric: "tabular-nums",
                  letterSpacing: "-0.04em",
                  textShadow: pal.labelShadow,
                }}
              >
                {textStr}
              </div>
              <div
                style={{
                  marginTop: Math.max(4, numSize * 0.08),
                  fontFamily: `"${CONFIG.bodyFont}", Inter, sans-serif`,
                  fontWeight: 600,
                  fontSize: lblSize,
                  letterSpacing: isVertical ? "0.08em" : "0.14em",
                  textTransform: "uppercase",
                  color: pal.labelSub,
                  textShadow: pal.labelShadow,
                }}
              >
                {shareLabels[i]}
              </div>
            </div>
          );
        });
      })()}

      {/* === CALM ENDING TITLE + OPTIONAL BRAND MARK (any length, inside phone safe zone!) === */}
      {endTitleOp > 0.01 && (() => {
        const titleLen = title.length;
        const maxTitlePx = width * (isVertical ? 0.78 : 0.72);
        const rawTitleSize = unit * (isVertical ? 0.094 : 0.068);
        const fitTitleSize = clamp(Math.min(rawTitleSize, maxTitlePx / Math.max(4, titleLen * 0.56)), 32, rawTitleSize);
        const markSize = fitTitleSize * 0.92;
        const vbParts = (CONFIG.markViewBox || "0 0 100 100").trim().split(/[\s,]+/).map(Number);
        const vbAspect = vbParts.length === 4 && vbParts[2] > 0 && vbParts[3] > 0 ? vbParts[2] / vbParts[3] : 1;
        const markW = vbAspect >= 1 ? Math.min(markSize * vbAspect, width * 0.36) : markSize * vbAspect;
        const markH = vbAspect >= 1 ? markW / vbAspect : markSize;
        const markFill = CONFIG.markColor || CONFIG.accent || pal.titleColor;
        const logoUrl = assets && assets.logo ? assets.logo.url : null;
        return (
          <div
            style={{
              position: "absolute",
              left: 0,
              right: 0,
              top: isVertical ? "13%" : "7.5%",
              transform: `translateY(${(1 - endTitleOp) * unit * 0.014}px)`,
              display: "flex",
              flexDirection: "column",
              alignItems: "center",
              textAlign: "center",
              opacity: endTitleOp,
              pointerEvents: "none",
              // The band starts above the title and fades in, so it never shows an edge on the wall
              marginTop: -unit * 0.07,
              padding: `${unit * 0.088}px ${width * 0.08}px ${unit * 0.05}px`,
              background: ((c) => `linear-gradient(180deg, rgba(${c},0) 0%, rgba(${c},0.8) 38%, rgba(${c},0.68) 68%, rgba(${c},0) 100%)`)(
                isLight ? "220,214,204" : "17,15,14"
              ),
            }}
          >
            {(logoUrl || CONFIG.markPath) && (
              <div style={{ marginBottom: fitTitleSize * 0.16 }}>
                {logoUrl ? (
                  <img src={logoUrl} style={{ height: markSize, width: "auto", objectFit: "contain", display: "block" }} />
                ) : (
                  <svg
                    width={markW}
                    height={markH}
                    viewBox={CONFIG.markViewBox || "0 0 100 100"}
                    preserveAspectRatio="xMidYMid meet"
                    style={{ display: "block", overflow: "visible" }}
                  >
                    <path d={CONFIG.markPath} fill={markFill} />
                  </svg>
                )}
              </div>
            )}
            <div
              style={{
                fontFamily: `"${CONFIG.displayFont}", Inter, sans-serif`,
                fontWeight: 600,
                fontSize: fitTitleSize,
                letterSpacing: "-0.03em",
                color: pal.titleColor,
                textShadow: pal.labelShadow,
                lineHeight: 1.05,
              }}
            >
              {title}
            </div>
            {subtitle && (
              <div
                style={{
                  marginTop: unit * 0.01,
                  fontFamily: `"${CONFIG.bodyFont}", Inter, sans-serif`,
                  fontWeight: 500,
                  fontSize: unit * (isVertical ? 0.034 : 0.022),
                  letterSpacing: "0.14em",
                  textTransform: "uppercase",
                  color: pal.labelSub,
                  textShadow: pal.labelShadow,
                }}
              >
                {subtitle}
              </div>
            )}
          </div>
        );
      })()}
    </div>
  );
}
