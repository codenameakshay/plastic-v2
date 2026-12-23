// Product Orbit — Scene 2: Dual-Tone Hero, Beat-Synced Colourway Swaps & Three-Colour Flower Orbit
// Target: 1920x1080 (adapts to 1080x1920), 50 fps, 4.32 s (216 frames)
// Edit CONFIG only. Times are seconds from the start of THIS clip.
import { Canvas } from "@react-three/fiber";
import {
  CatmullRomCurve3,
  Color,
  DataTexture,
  EquirectangularReflectionMapping,
  FloatType,
  LinearFilter,
  LinearMipmapLinearFilter,
  RepeatWrapping,
  RGBAFormat,
  Shape,
  SRGBColorSpace,
  Vector2,
  Vector3,
} from "three";

export default function Graphic({ time, width, height }: { time: number; width: number; height: number }) {
  const CONFIG = {
    accent: "#E09F1F", // Saffron
    studioBg: "#F6F6F6",
    body: "tall" as "tall" | "square" | "round", // outer silhouette: "tall" (3:4 pebble), "square", or "round" (72-segment circle)
    loop: true, // true: woven side lanyard loop; false: clean unbroken shell
    surface: "polymer" as "polymer" | "metal", // "polymer": bead-blasted matte grain; "metal": satin aluminium (soft highlights, no grain)
    face: {
      slot: "grille" as "grille" | "bar" | "none", // top feature: "grille" (11 slots), "bar" (capacitive touch bar), or "none"
      dial: "audio" as "audio" | "sun" | "ring" | "none", // upper-middle dial: "audio" (OLED EQ), "sun" (sunrise), "ring" (lens/aperture), or "none"
      button: true, // lower-center concave accent button; turning slot, dial, and button all off gives a clean designed front
    },
    glbModel: "", // Plastic sandbox lacks Three.js GLTFLoader; use `body`, `loop`, `surface`, `face`, & `dims`
    factBig: "DUAL-TONE",
    factSmall: "DESIGN",
    fontMono: "IBM Plex Mono",
    colours: [
      { name: "Bone", body: "#F5F2EA", accent: "", loop: "#D6CFC0" }, // empty accent inherits CONFIG.accent
      { name: "Forest", body: "#203A2F", accent: "#E86B58", loop: "#315747" },
      { name: "Plum", body: "#44263D", accent: "#8ABCE6", loop: "#633D5A" },
    ],
    dims: {
      tall: { w: 1.72, h: 2.30, d: 0.54, radii: [0.58, 0.34, 0.58, 0.38] as [number, number, number, number] },
      square: { w: 2.02, h: 2.02, d: 0.54, radii: [0.62, 0.36, 0.62, 0.40] as [number, number, number, number] },
      round: { w: 2.12, h: 2.12, d: 0.54, radii: [1.05, 1.05, 1.05, 1.05] as [number, number, number, number] },
    },
    // Internal beat cuts (relative to scene start 4.08s):
    // 0.00-0.84 hero tilt+sharp whip, 0.84-1.56 stacked fan, 1.56-2.64 3 colourway match cuts, 2.64-4.32 flower orbit
    cuts: [0.0, 0.84, 1.56, 1.92, 2.28, 2.64, 4.32],
  };

  const colours = CONFIG.colours.map((c, idx) => ({
    ...c,
    accent: c.accent || (idx === 0 ? CONFIG.accent : c.accent),
    loop: c.loop || c.body,
  }));

  const isPortrait = height > width;
  const shortSide = Math.min(width, height);
  const portraitDist = isPortrait ? (CONFIG.loop ? 1.92 : 1.66) : 1.0;
  const isMetal = CONFIG.surface === "metal";
  const isCleanFront = CONFIG.face.slot === "none" && CONFIG.face.dial === "none" && !CONFIG.face.button;

  const clamp01 = (v: number) => Math.max(0, Math.min(1, v));
  const hexRgb = (hex: string): [number, number, number] => {
    const h = hex.replace("#", "");
    const n = parseInt(h.length === 3 ? h.split("").map((c) => c + c).join("") : h, 16);
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  const easeOutQuint = (u: number) => 1 - Math.pow(1 - clamp01(u), 5);
  const easeOutCubic = (u: number) => 1 - Math.pow(1 - clamp01(u), 3);
  const easeInCubic = (u: number) => Math.pow(clamp01(u), 3);

  // High-contrast sculpted studio HDR softbox rig
  const envW = 128;
  const envH = 64;
  const envData = Float32Array.from({ length: envW * envH * 4 }, (_, idx) => {
    const c = idx % 4;
    if (c === 3) return 1.0;
    const p = idx >> 2;
    const u = ((p % envW) + 0.5) / envW;
    const v = (Math.floor(p / envW) + 0.5) / envH;
    const az = (u - 0.5) * 2 * Math.PI;
    const el = (v - 0.5) * Math.PI;
    const smoothRect = (x: number, y: number, x0: number, x1: number, y0: number, y1: number, f: number) => {
      const sx = clamp01((x - x0) / f) * clamp01((x1 - x) / f);
      const sy = clamp01((y - y0) / f) * clamp01((y1 - y) / f);
      const s = sx * sy;
      return s * s * (3 - 2 * s);
    };
    let val = 0.10 + 0.13 * Math.max(0, Math.sin(el)) + 0.06 * Math.max(0, -Math.sin(az));
    val += 7.4 * smoothRect(az, el, -1.55, 0.18, 0.36, 1.38, 0.22);
    val += 12.8 * smoothRect(az, el, -2.58, -2.06, -0.28, 1.18, 0.11);
    val += 5.2 * smoothRect(az, el, 1.88, 2.34, 0.12, 1.08, 0.12);
    const negRight = smoothRect(az, el, 0.62, 2.02, -0.96, 0.62, 0.22);
    const negBottom = smoothRect(az, el, -1.45, 1.75, -1.48, -0.14, 0.24);
    val = val * (1 - 0.95 * negRight) * (1 - 0.80 * negBottom);
    const tint = c === 0 ? 1.0 : c === 1 ? 0.998 : 0.992;
    return Math.max(0.015, val * tint);
  });

  const makeGrainTexture = () => {
    const s = 128;
    const raw = new Float32Array(s * s);
    for (let y = 0; y < s; y++) {
      for (let x = 0; x < s; x++) {
        let h = ((x * 374761393 + y * 668265263) ^ 0x5bf03635) >>> 0;
        h = Math.imul(h ^ (h >>> 13), 1274126177) >>> 0;
        raw[y * s + x] = ((h ^ (h >>> 16)) >>> 0) / 4294967295;
      }
    }
    const data = new Uint8Array(s * s * 4);
    for (let y = 0; y < s; y++) {
      const ym = ((y - 1 + s) % s) * s;
      const y0 = y * s;
      const yp = ((y + 1) % s) * s;
      for (let x = 0; x < s; x++) {
        const xm = (x - 1 + s) % s;
        const xp = (x + 1) % s;
        const v = raw[y0 + x] * 0.44 + (raw[y0 + xm] + raw[y0 + xp] + raw[ym + x] + raw[yp + x]) * 0.14;
        const g = Math.max(0, Math.min(255, Math.round(v * 255)));
        const i = (y0 + x) * 4;
        data[i] = g;
        data[i + 1] = g;
        data[i + 2] = g;
        data[i + 3] = 255;
      }
    }
    const tex = new DataTexture(data, s, s, RGBAFormat);
    tex.wrapS = RepeatWrapping;
    tex.wrapT = RepeatWrapping;
    tex.repeat.set(5.5, 5.5);
    tex.minFilter = LinearMipmapLinearFilter;
    tex.magFilter = LinearFilter;
    tex.generateMipmaps = true;
    tex.needsUpdate = true;
    return tex;
  };

  const makeSpeakerBandTexture = (bodyHex: string, slotStyle: "grille" | "bar") => {
    const w = 256;
    const h = 64;
    const [br, bg, bb] = hexRgb(bodyHex);
    const dark = new Color(bodyHex).getHSL({ h: 0, s: 0, l: 0 }).l < 0.38;
    const data = new Uint8Array(w * h * 4);
    const numSlots = 11;
    for (let y = 0; y < h; y++) {
      const py = ((y + 0.5) / h - 0.5) * 2;
      for (let x = 0; x < w; x++) {
        const nx = (x + 0.5) / w;
        const px = (nx - 0.5) * 2;
        const ax = Math.max(0, Math.abs(px) * 4 - 3.0);
        const dPill = Math.hypot(ax, py) - (slotStyle === "bar" ? 0.86 : 0.88);
        const i = (y * w + x) * 4;
        if (dPill > 0.06) {
          data[i + 3] = 0;
          continue;
        }
        const alpha = clamp01((0.04 - dPill) / 0.08);
        if (slotStyle === "bar") {
          const rimShade = dark ? 1.42 + 0.20 * py : 0.82 + 0.10 * py;
          let r = Math.min(255, Math.round(br * rimShade));
          let g = Math.min(255, Math.round(bg * rimShade));
          let b = Math.min(255, Math.round(bb * rimShade));
          const groove = clamp01((0.30 - Math.abs(py)) / 0.16) * clamp01((0.84 - Math.abs(px)) / 0.08);
          if (groove > 0) {
            const gr = dark ? 236 : 78;
            const gg = dark ? 228 : 78;
            const gb = dark ? 214 : 80;
            const mix = groove * 0.42;
            r = Math.round(r * (1 - mix) + gr * mix);
            g = Math.round(g * (1 - mix) + gg * mix);
            b = Math.round(b * (1 - mix) + gb * mix);
          }
          data[i] = Math.max(0, Math.min(255, r));
          data[i + 1] = Math.max(0, Math.min(255, g));
          data[i + 2] = Math.max(0, Math.min(255, b));
          data[i + 3] = Math.round(alpha * 255);
          continue;
        }
        const rimShade = dark ? 1.55 + 0.24 * py : 0.78 + 0.12 * py;
        let r = Math.min(255, Math.round(br * rimShade));
        let g = Math.min(255, Math.round(bg * rimShade));
        let b = Math.min(255, Math.round(bb * rimShade));
        const slotArea = (nx - 0.10) / 0.80;
        if (slotArea >= 0 && slotArea <= 1) {
          const cell = slotArea * numSlots;
          const frac = (cell - Math.floor(cell) - 0.5) * 2;
          const dx = Math.max(0, Math.abs(frac) - 0.26);
          const dy = Math.max(0, Math.abs(py) - 0.52);
          const slotMask = clamp01((0.05 - (Math.hypot(dx, dy) - 0.12)) / 0.10);
          if (slotMask > 0) {
            r = Math.round(r * (1 - slotMask) + (dark ? 6 : 16) * slotMask);
            g = Math.round(g * (1 - slotMask) + (dark ? 7 : 18) * slotMask);
            b = Math.round(b * (1 - slotMask) + (dark ? 9 : 21) * slotMask);
          }
        }
        data[i] = r;
        data[i + 1] = g;
        data[i + 2] = b;
        data[i + 3] = Math.round(alpha * 255);
      }
    }
    const tex = new DataTexture(data, w, h, RGBAFormat);
    tex.colorSpace = SRGBColorSpace;
    tex.minFilter = LinearMipmapLinearFilter;
    tex.magFilter = LinearFilter;
    tex.generateMipmaps = true;
    tex.needsUpdate = true;
    return tex;
  };

  const makeRoundScreenTexture = (accentHex: string, t: number, dialStyle: "audio" | "sun" | "ring") => {
    const s = 128;
    const [ar, ag, ab] = hexRgb(accentHex);
    const data = new Uint8Array(s * s * 4);
    const barHeights = [-2, -1, 0, 1, 2].map((bi) => 0.10 + 0.22 * (0.5 + 0.5 * Math.sin(t * 7.5 + bi * 1.35)));
    const pulse = 0.5 + 0.5 * Math.sin(t * 2.2);
    for (let y = 0; y < s; y++) {
      const ny = ((y + 0.5) / s) * 2 - 1;
      for (let x = 0; x < s; x++) {
        const nx = ((x + 0.5) / s) * 2 - 1;
        const rad = Math.hypot(nx, ny);
        const i = (y * s + x) * 4;
        if (rad > 1.0) {
          data[i + 3] = 0;
          continue;
        }
        const edgeA = clamp01((1.0 - rad) / 0.04);
        let r = dialStyle === "sun" ? 16 : 13;
        let g = dialStyle === "sun" ? 18 : 15;
        let b = dialStyle === "sun" ? 22 : 19;
        if (dialStyle === "sun") {
          if (rad > 0.89) {
            r = 82;
            g = 84;
            b = 88;
          } else {
            const ringDist = Math.abs(rad - 0.74);
            if (ringDist < 0.034) {
              const ang = Math.atan2(nx, ny);
              const sweep = ((ang + Math.PI * 2) % (Math.PI * 2)) / (Math.PI * 2);
              const active = sweep < 0.68;
              const m = clamp01((0.034 - ringDist) / 0.018) * (active ? 0.78 : 0.16);
              r = Math.round(r * (1 - m) + (active ? ar * (1 - sweep) + 242 * sweep : 140) * m);
              g = Math.round(g * (1 - m) + (active ? ag * (1 - sweep) + 193 * sweep : 146) * m);
              b = Math.round(b * (1 - m) + (active ? ab * (1 - sweep) + 78 * sweep : 158) * m);
            }
            const dSun = Math.hypot(nx, ny - (-0.06 + 0.05 * pulse));
            if (ny >= -0.12 && dSun < 0.44) {
              const glow = Math.pow(clamp01((0.44 - dSun) / 0.44), 1.6);
              const core = clamp01((0.23 - dSun) / 0.05);
              r = Math.min(255, Math.round(r + (ar * 0.45 + 133) * glow * 0.85 + 140 * core));
              g = Math.min(255, Math.round(g + (ag * 0.35 + 129) * glow * 0.82 + 118 * core));
              b = Math.min(255, Math.round(b + (ab * 0.25 + 81) * glow * 0.75 + 74 * core));
            }
            if (Math.abs(ny + 0.14) < 0.028 && Math.abs(nx) < 0.54) {
              const m = clamp01((0.028 - Math.abs(ny + 0.14)) / 0.014);
              r = Math.round(r * (1 - m) + 240 * m);
              g = Math.round(g * (1 - m) + 232 * m);
              b = Math.round(b * (1 - m) + 216 * m);
            }
          }
        } else if (dialStyle === "ring") {
          if (rad > 0.86) {
            const sheen = 58 + 30 * (0.5 + 0.5 * (ny * 0.7 - nx * 0.7));
            r = Math.round(sheen);
            g = Math.round(sheen + 2);
            b = Math.round(sheen + 6);
            const dPip = Math.hypot(nx, ny - 0.93);
            if (dPip < 0.06) {
              r = ar;
              g = ag;
              b = ab;
            }
          } else if (rad > 0.68) {
            const step = 28 + 12 * Math.pow(0.5 + 0.5 * Math.sin((rad - 0.68) * 60), 2);
            const edgeHi = clamp01((0.024 - Math.abs(rad - 0.70)) / 0.014);
            r = Math.min(255, Math.round(step + 86 * edgeHi));
            g = Math.min(255, Math.round(step + 2 + 90 * edgeHi));
            b = Math.min(255, Math.round(step + 5 + 98 * edgeHi));
          } else {
            const ang = Math.atan2(ny, nx);
            const hexDist = rad * Math.cos(((ang + Math.PI * 2 + 0.25) % (Math.PI / 3)) - Math.PI / 6);
            const inAp = hexDist < 0.26;
            r = inAp ? 6 : 14;
            g = inAp ? 9 : 20;
            b = inAp ? 14 : 28;
            const irisRim = clamp01((0.022 - Math.abs(hexDist - 0.26)) / 0.012);
            r += Math.round(56 * irisRim);
            g += Math.round(62 * irisRim);
            b += Math.round(72 * irisRim);
            const dGlint = Math.hypot(nx + 0.24, ny - 0.26);
            if (dGlint < 0.30 && rad < 0.64) {
              const gm = Math.pow(clamp01((0.30 - dGlint) / 0.30), 2.1) * 0.75;
              r = Math.min(255, Math.round(r + 75 * gm));
              g = Math.min(255, Math.round(g + 165 * gm));
              b = Math.min(255, Math.round(b + 215 * gm));
            }
            const dGlint2 = Math.hypot(nx - 0.22, ny + 0.22);
            if (dGlint2 < 0.14) {
              const g2 = Math.pow(clamp01((0.14 - dGlint2) / 0.14), 2.0) * 0.65;
              r = Math.min(255, Math.round(r + 220 * g2));
              g = Math.min(255, Math.round(g + 195 * g2));
              b = Math.min(255, Math.round(b + 245 * g2));
            }
          }
        } else if (rad > 0.89) {
          r = 72;
          g = 74;
          b = 78;
        } else {
          const ringDist = Math.abs(rad - 0.75);
          if (ringDist < 0.032) {
            const ang = Math.atan2(nx, ny);
            const arcSweep = ((ang + Math.PI * 2) % (Math.PI * 2)) / (Math.PI * 2);
            const active = arcSweep < 0.62;
            const m = clamp01((0.032 - ringDist) / 0.018) * (active ? 0.55 : 0.16);
            r = Math.round(r * (1 - m) + (active ? ar : 140) * m);
            g = Math.round(g * (1 - m) + (active ? ag : 148) * m);
            b = Math.round(b * (1 - m) + (active ? ab : 160) * m);
          }
          const dRec = Math.hypot(nx, ny - 0.42);
          if (dRec < 0.11) {
            const m = clamp01((0.095 - dRec) / 0.03);
            r = Math.round(r * (1 - m) + ar * m);
            g = Math.round(g * (1 - m) + ag * m);
            b = Math.round(b * (1 - m) + ab * m);
          }
          for (let bi = 0; bi < 5; bi++) {
            const bx = (bi - 2) * 0.175;
            const dx = Math.abs(nx - bx);
            const dy = Math.abs(ny + 0.10);
            if (dx < 0.044 && dy < barHeights[bi]) {
              r = 240;
              g = 243;
              b = 248;
            }
          }
        }
        data[i] = Math.max(0, Math.min(255, r));
        data[i + 1] = Math.max(0, Math.min(255, g));
        data[i + 2] = Math.max(0, Math.min(255, b));
        data[i + 3] = Math.round(edgeA * 255);
      }
    }
    const tex = new DataTexture(data, s, s, RGBAFormat);
    tex.colorSpace = SRGBColorSpace;
    tex.minFilter = LinearMipmapLinearFilter;
    tex.magFilter = LinearFilter;
    tex.generateMipmaps = true;
    tex.needsUpdate = true;
    return tex;
  };

  const makeCleanContourTexture = (bodyHex: string, bodyType: "tall" | "square" | "round") => {
    const s = 128;
    const [br, bg, bb] = hexRgb(bodyHex);
    const dark = new Color(bodyHex).getHSL({ h: 0, s: 0, l: 0 }).l < 0.38;
    const data = new Uint8Array(s * s * 4);
    for (let y = 0; y < s; y++) {
      const ny = ((y + 0.5) / s) * 2 - 1;
      for (let x = 0; x < s; x++) {
        const nx = ((x + 0.5) / s) * 2 - 1;
        let d = 0;
        if (bodyType === "round") {
          d = Math.hypot(nx, ny) - 0.84;
        } else {
          const rx = Math.max(0, Math.abs(nx) - 0.56);
          const ry = Math.max(0, Math.abs(ny) - 0.56);
          d = Math.hypot(rx, ry) - 0.28;
        }
        const i = (y * s + x) * 4;
        const lineA = clamp01((0.028 - Math.abs(d)) / 0.018);
        if (lineA <= 0.01) {
          data[i + 3] = 0;
          continue;
        }
        const shade = dark ? 1.55 : 0.74;
        data[i] = Math.min(255, Math.round(br * shade));
        data[i + 1] = Math.min(255, Math.round(bg * shade));
        data[i + 2] = Math.min(255, Math.round(bb * shade));
        data[i + 3] = Math.round(lineA * 185);
      }
    }
    const tex = new DataTexture(data, s, s, RGBAFormat);
    tex.colorSpace = SRGBColorSpace;
    tex.needsUpdate = true;
    return tex;
  };

  const makeWovenLoopTexture = (baseHex: string, accentHex: string) => {
    const s = 64;
    const [br, bg, bb] = hexRgb(baseHex);
    const [ar, ag, ab] = hexRgb(accentHex);
    const colData = new Uint8Array(s * s * 4);
    for (let y = 0; y < s; y++) {
      for (let x = 0; x < s; x++) {
        const u = (x / s) * 14;
        const v = (y / s) * 8;
        const diag1 = Math.sin((u + v) * Math.PI);
        const weave = 0.5 + 0.5 * Math.max(diag1, Math.sin((u - v) * Math.PI));
        const fleck = Math.sin((u * 0.5 + v * 0.5) * Math.PI) > 0.72 && diag1 > 0.35 ? 0.50 : 0;
        const shade = 0.74 + 0.32 * weave;
        const i = (y * s + x) * 4;
        colData[i] = Math.min(255, Math.round((br * (1 - fleck) + ar * fleck) * shade));
        colData[i + 1] = Math.min(255, Math.round((bg * (1 - fleck) + ag * fleck) * shade));
        colData[i + 2] = Math.min(255, Math.round((bb * (1 - fleck) + ab * fleck) * shade));
        colData[i + 3] = 255;
      }
    }
    const tex = new DataTexture(colData, s, s, RGBAFormat);
    tex.colorSpace = SRGBColorSpace;
    tex.wrapS = RepeatWrapping;
    tex.wrapT = RepeatWrapping;
    tex.repeat.set(5, 2);
    tex.needsUpdate = true;
    return tex;
  };

  const makePebbleShape = (w: number, h: number, radii: [number, number, number, number]) => {
    const hw = w / 2;
    const hh = h / 2;
    const s = new Shape();
    if (Math.min(...radii) >= Math.min(hw, hh) - 0.04) {
      s.absarc(0, 0, Math.min(hw, hh), 0, Math.PI * 2, false);
      return s;
    }
    const maxR = Math.min(hw - 0.02, hh - 0.02);
    const [rTL, rTR, rBR, rBL] = radii.map((r) => Math.max(0.04, Math.min(r, maxR)));
    s.moveTo(-hw + rBL, -hh);
    s.lineTo(hw - rBR, -hh);
    s.absarc(hw - rBR, -hh + rBR, rBR, -Math.PI / 2, 0, false);
    s.lineTo(hw, hh - rTR);
    s.absarc(hw - rTR, hh - rTR, rTR, 0, Math.PI / 2, false);
    s.lineTo(-hw + rTL, hh);
    s.absarc(-hw + rTL, hh - rTL, rTL, Math.PI / 2, Math.PI, false);
    s.lineTo(-hw, -hh + rBL);
    s.absarc(-hw + rBL, -hh + rBL, rBL, Math.PI, Math.PI * 1.5, false);
    return s;
  };

  const makeButtonProfile = (radius: number) => {
    const pts: [number, number][] = [
      [0.001, -0.045],
      [radius * 0.99, -0.045],
      [radius * 1.0, 0.0],
      [radius * 1.0, 0.056],
      [radius * 0.975, 0.078],
      [radius * 0.90, 0.084],
      [radius * 0.78, 0.068],
      [radius * 0.56, 0.044],
      [radius * 0.34, 0.030],
      [radius * 0.14, 0.024],
      [0.0005, 0.023],
    ];
    return pts.map(([r, y]) => new Vector2(r, y));
  };

  const bt = CONFIG.body;
  const dim = CONFIG.dims[bt];
  const bevelS = 0.11;
  const bevelT = 0.11;
  const halfD = dim.d * 0.5;
  const frontDepth = halfD - bevelT - 0.004;
  const frontFaceZ = halfD;
  const insetRadii = dim.radii.map((r) => Math.max(0.06, r - bevelS)) as [number, number, number, number];
  const shellShape = makePebbleShape(dim.w - bevelS * 2, dim.h - bevelS * 2, insetRadii);
  const seamShape = makePebbleShape(dim.w - 0.024, dim.h - 0.024, dim.radii.map((r) => Math.max(0.05, r - 0.012)) as [number, number, number, number]);

  const spkY = bt === "tall" ? 0.76 : bt === "square" ? 0.64 : 0.62;
  const spkW = bt === "tall" ? 0.72 : bt === "square" ? 0.78 : 0.68;
  const scrY = bt === "tall" ? 0.32 : bt === "square" ? 0.25 : 0.24;
  const scrRad = bt === "tall" ? 0.195 : bt === "square" ? 0.19 : 0.175;
  const btnPos: [number, number] = bt === "tall" ? [0, -0.42] : bt === "square" ? [0, -0.35] : [0, -0.34];
  const btnRad = bt === "tall" ? 0.39 : bt === "square" ? 0.37 : 0.36;
  const btnProfile = makeButtonProfile(btnRad);

  const loopAnchorX = bt === "round" ? Math.cos(0.38) * (dim.w * 0.5) : dim.w * 0.5;
  const loopAnchorY = bt === "round" ? Math.sin(0.38) * (dim.h * 0.5) : dim.h * 0.21;
  const loopCurve = new CatmullRomCurve3([
    new Vector3(loopAnchorX - 0.04, loopAnchorY + 0.016, 0),
    new Vector3(loopAnchorX + 0.07, loopAnchorY + 0.022, 0.004),
    new Vector3(loopAnchorX + 0.24, loopAnchorY + 0.095, 0.016),
    new Vector3(loopAnchorX + 0.45, loopAnchorY - 0.05, 0.024),
    new Vector3(loopAnchorX + 0.44, loopAnchorY - 0.34, 0.008),
    new Vector3(loopAnchorX + 0.23, loopAnchorY - 0.42, -0.012),
    new Vector3(loopAnchorX + 0.07, loopAnchorY - 0.022, -0.004),
    new Vector3(loopAnchorX - 0.04, loopAnchorY - 0.016, 0),
  ]);

  const grainTex = isMetal ? undefined : makeGrainTexture();
  const shellCurveSegs = bt === "round" ? 72 : 36;
  const seamCurveSegs = bt === "round" ? 72 : 28;

  const renderRecorder = (opts: {
    key: string;
    bodyColor: string;
    accentColor: string;
    loopColor: string;
    position?: [number, number, number];
    rotation?: [number, number, number];
    scale?: number;
  }) => {
    const isDark = new Color(opts.bodyColor).getHSL({ h: 0, s: 0, l: 0 }).l < 0.38;
    const spkTex = CONFIG.face.slot !== "none" ? makeSpeakerBandTexture(opts.bodyColor, CONFIG.face.slot) : undefined;
    const scrTex = CONFIG.face.dial !== "none" ? makeRoundScreenTexture(opts.accentColor, time, CONFIG.face.dial) : undefined;
    const cleanTex = isCleanFront ? makeCleanContourTexture(opts.bodyColor, bt) : undefined;
    const lMap = CONFIG.loop ? makeWovenLoopTexture(opts.loopColor, opts.accentColor) : undefined;

    return (
      <group key={opts.key} position={opts.position || [0, 0, 0]} rotation={opts.rotation || [0, 0, 0]} scale={opts.scale ?? 1}>
        <mesh position={[0, 0, 0.004]}>
          <extrudeGeometry
            args={[
              shellShape,
              { depth: frontDepth, bevelEnabled: true, bevelThickness: bevelT, bevelSize: bevelS, bevelSegments: 20, curveSegments: shellCurveSegs },
            ]}
          />
          <meshPhysicalMaterial
            color={opts.bodyColor}
            roughness={isMetal ? 0.27 : 0.36}
            metalness={isMetal ? (isDark ? 0.68 : 0.54) : 0.0}
            clearcoat={isMetal ? 0.14 : isDark ? 0.26 : 0.20}
            clearcoatRoughness={isMetal ? 0.34 : 0.26}
            bumpMap={grainTex}
            bumpScale={isMetal ? 0 : 0.0068}
            envMapIntensity={isMetal ? (isDark ? 1.65 : 1.52) : 1.36}
          />
        </mesh>
        <mesh position={[0, 0, -frontDepth - 0.004]}>
          <extrudeGeometry
            args={[
              shellShape,
              { depth: frontDepth, bevelEnabled: true, bevelThickness: bevelT, bevelSize: bevelS, bevelSegments: 20, curveSegments: shellCurveSegs },
            ]}
          />
          <meshPhysicalMaterial
            color={opts.bodyColor}
            roughness={isMetal ? 0.27 : 0.36}
            metalness={isMetal ? (isDark ? 0.68 : 0.54) : 0.0}
            clearcoat={isMetal ? 0.14 : isDark ? 0.26 : 0.20}
            clearcoatRoughness={isMetal ? 0.34 : 0.26}
            bumpMap={grainTex}
            bumpScale={isMetal ? 0 : 0.0068}
            envMapIntensity={isMetal ? (isDark ? 1.65 : 1.52) : 1.36}
          />
        </mesh>
        <mesh position={[0, 0, -0.008]}>
          <extrudeGeometry args={[seamShape, { depth: 0.016, bevelEnabled: false, curveSegments: seamCurveSegs }]} />
          <meshStandardMaterial
            color={isMetal ? (isDark ? "#12151a" : "#8c919a") : isDark ? "#0d0f12" : "#b4b0a7"}
            roughness={isMetal ? 0.32 : 0.72}
            metalness={isMetal ? 0.72 : 0}
          />
        </mesh>
        {spkTex && (
          <mesh position={[0, spkY, frontFaceZ + 0.0014]}>
            <planeGeometry args={[spkW, 0.095]} />
            <meshStandardMaterial map={spkTex} transparent alphaTest={0.02} roughness={0.44} metalness={0.08} polygonOffset polygonOffsetFactor={-2} />
          </mesh>
        )}
        {scrTex && (
          <>
            <mesh position={[0, scrY, frontFaceZ - 0.009]} rotation={[Math.PI / 2, 0, 0]}>
              <cylinderGeometry args={[scrRad + 0.011, scrRad + 0.013, 0.022, 40]} />
              <meshStandardMaterial
                color={CONFIG.face.dial === "ring" ? "#22252c" : isDark ? "#1a1d22" : "#9c9890"}
                roughness={CONFIG.face.dial === "ring" ? 0.24 : 0.34}
                metalness={CONFIG.face.dial === "ring" ? 0.85 : 0.55}
              />
            </mesh>
            <mesh position={[0, scrY, frontFaceZ + 0.0024]}>
              <circleGeometry args={[scrRad, 40]} />
              <meshPhysicalMaterial
                map={scrTex}
                roughness={CONFIG.face.dial === "ring" ? 0.04 : 0.07}
                clearcoat={1.0}
                clearcoatRoughness={0.04}
                envMapIntensity={CONFIG.face.dial === "ring" ? 1.85 : 1.45}
                polygonOffset
                polygonOffsetFactor={-2}
              />
            </mesh>
          </>
        )}
        {CONFIG.face.button && (
          <>
            <mesh position={[btnPos[0], btnPos[1], frontFaceZ - 0.014]} rotation={[Math.PI / 2, 0, 0]}>
              <cylinderGeometry args={[btnRad + 0.018, btnRad + 0.020, 0.030, 48]} />
              <meshStandardMaterial color={isDark ? "#0d0f12" : "#8c8880"} roughness={0.68} metalness={0.14} />
            </mesh>
            <mesh position={[btnPos[0], btnPos[1], frontFaceZ]} rotation={[Math.PI / 2, 0, 0]}>
              <latheGeometry args={[btnProfile, 56]} />
              <meshPhysicalMaterial color={opts.accentColor} roughness={0.21} metalness={0.28} clearcoat={0.78} clearcoatRoughness={0.10} envMapIntensity={1.55} />
            </mesh>
          </>
        )}
        {cleanTex && (
          <>
            <mesh position={[0, 0, frontFaceZ + 0.0014]}>
              <planeGeometry args={[dim.w - bevelS * 2.2, dim.h - bevelS * 2.2]} />
              <meshStandardMaterial map={cleanTex} transparent alphaTest={0.02} roughness={isMetal ? 0.30 : 0.45} metalness={isMetal ? 0.45 : 0.05} polygonOffset polygonOffsetFactor={-2} />
            </mesh>
            <mesh position={[0, btnPos[1] * 0.82, frontFaceZ - 0.006]} rotation={[Math.PI / 2, 0, 0]}>
              <cylinderGeometry args={[0.056, 0.060, 0.018, 28]} />
              <meshStandardMaterial color={isDark ? "#14171c" : "#8a8e96"} roughness={0.38} metalness={0.65} />
            </mesh>
            <mesh position={[0, btnPos[1] * 0.82, frontFaceZ + 0.004]} rotation={[Math.PI / 2, 0, 0]}>
              <cylinderGeometry args={[0.042, 0.042, 0.014, 28]} />
              <meshPhysicalMaterial color={opts.accentColor} roughness={0.18} metalness={0.25} clearcoat={0.9} clearcoatRoughness={0.08} />
            </mesh>
          </>
        )}
        {lMap && (
          <>
            <mesh position={[loopAnchorX - 0.010, loopAnchorY, 0]} rotation={[0, 0, Math.PI / 2]}>
              <cylinderGeometry args={[0.076, 0.082, 0.12, 18]} />
              <meshStandardMaterial color="#cfd3da" roughness={0.24} metalness={0.90} envMapIntensity={1.5} />
            </mesh>
            <mesh>
              <tubeGeometry args={[loopCurve, 44, 0.040, 10, false]} />
              <meshStandardMaterial map={lMap} roughness={0.88} metalness={0.02} envMapIntensity={0.75} />
            </mesh>
          </>
        )}
        <mesh position={[-dim.w * 0.5 + 0.008, 0.04, 0]}>
          <boxGeometry args={[0.048, 0.26, 0.095]} />
          <meshStandardMaterial color="#d2d5dc" roughness={0.26} metalness={0.88} envMapIntensity={1.4} />
        </mesh>
        <mesh position={[0, -dim.h * 0.5 + 0.018, 0]}>
          <boxGeometry args={[0.26, 0.042, 0.095]} />
          <meshStandardMaterial color="#181a1f" roughness={0.75} metalness={0.42} />
        </mesh>
      </group>
    );
  };

  const [c0, c1, c2, c3, c4, c5, c6] = CONFIG.cuts;
  let camPos: [number, number, number] = [0, 0, 5.4 * portraitDist];
  let camLook: [number, number, number] = [0, 0, 0];
  let fov = 30;
  const items: JSX.Element[] = [];

  // Exact button vector for 120-degree flower petal kissing math
  const btnAng = Math.atan2(btnPos[1], btnPos[0]);
  const btnDist = Math.hypot(btnPos[0], btnPos[1]);

  if (time < c1) {
    // 0.00 - 0.84 s: Dual-tone hero tilted dynamically, accelerating into a crisp, razor-sharp whip-spin (zero ghost copies!)
    const u = clamp01((time - c0) / (c1 - c0));
    const e = easeOutQuint(u);
    const whip = easeInCubic(clamp01((u - 0.72) / 0.28));
    camPos = [0.22 * portraitDist, -0.15 * portraitDist, (5.40 - 0.22 * e) * portraitDist];
    const rot: [number, number, number] = [
      -0.22 + 0.14 * e + 0.36 * whip,
      0.48 - 0.22 * e + 1.48 * whip,
      0.32 + 0.12 * e + 0.72 * whip,
    ];
    items.push(
      renderRecorder({
        key: "hero-a",
        bodyColor: colours[0].body,
        accentColor: colours[0].accent,
        loopColor: colours[0].loop,
        rotation: rot,
      })
    );
  } else if (time < c2) {
    // 0.84 - 1.56 s: Whip-spin settles angled showing Forest+Coral & Plum+PaleBlue peeking stacked behind Bone+Saffron
    const u = clamp01((time - c1) / (c2 - c1));
    const e = easeOutQuint(u);
    camPos = [0.08 * portraitDist, -0.05 * portraitDist, (6.15 + 0.15 * e) * portraitDist];
    const baseRot: [number, number, number] = [0.12 - 0.06 * e, -0.26 + 0.15 * e, -0.28 - 0.08 * e];
    items.push(
      renderRecorder({
        key: "fan-0",
        bodyColor: colours[0].body,
        accentColor: colours[0].accent,
        loopColor: colours[0].loop,
        position: [0.06, -0.06, 0.26],
        rotation: [baseRot[0] + 0.42 * (1 - e), baseRot[1] - 0.90 * (1 - e), baseRot[2]],
        scale: 0.90,
      })
    );
    items.push(
      renderRecorder({
        key: "fan-1",
        bodyColor: colours[1].body,
        accentColor: colours[1].accent,
        loopColor: colours[1].loop,
        position: [-0.28 * e, 0.28 * e, -0.26],
        rotation: [baseRot[0], baseRot[1] + 0.10, baseRot[2] + 0.14 * e],
        scale: 0.86,
      })
    );
    items.push(
      renderRecorder({
        key: "fan-2",
        bodyColor: colours[2].body,
        accentColor: colours[2].accent,
        loopColor: colours[2].loop,
        position: [-0.50 * e, 0.50 * e, -0.76],
        rotation: [baseRot[0], baseRot[1] + 0.18, baseRot[2] + 0.24 * e],
        scale: 0.82,
      })
    );
  } else if (time < c5) {
    // 1.56 - 2.64 s: Three beat-locked colourway match-cuts (Bone+Saffron -> Forest+Coral -> Plum+PaleBlue)
    const segIdx = time < c3 ? 0 : time < c4 ? 1 : 2;
    const segStart = segIdx === 0 ? c2 : segIdx === 1 ? c3 : c4;
    const segEnd = segIdx === 0 ? c3 : segIdx === 1 ? c4 : c5;
    const uAll = clamp01((time - c2) / (c5 - c2));
    const uSeg = clamp01((time - segStart) / (segEnd - segStart));
    const beatPunch = easeOutQuint(uSeg);
    const col = colours[segIdx];
    camPos = [0.78 * portraitDist, -0.06 * portraitDist, (5.55 - 0.18 * beatPunch - 0.12 * uAll) * portraitDist];
    camLook = [isPortrait ? (CONFIG.loop ? 0.18 : 0) : 0.24, -0.02, 0];
    items.push(
      renderRecorder({
        key: `swap-${segIdx}`,
        bodyColor: col.body,
        accentColor: col.accent,
        loopColor: col.loop,
        position: [0, -0.02 + 0.08 * uAll, 0],
        rotation: [-0.14 + 0.06 * uAll, -0.44 + 0.20 * uAll + 0.06 * (1 - beatPunch), -0.16 + 0.08 * uAll],
        scale: 0.94,
      })
    );
  } else {
    // 2.64 - 4.32 s: Three-colour geometric flower orbit — zero-overlap 120-degree triad framing the 3 accent buttons!
    const u = clamp01((time - c5) / (c6 - c5));
    const converge = easeOutQuint(clamp01(u / 0.34));
    const spin = -0.32 + 0.92 * easeOutCubic(u) + 0.35 * u;
    const exitKick = easeInCubic(clamp01((u - 0.86) / 0.14));
    camPos = [0, 0, (8.45 - 0.28 * converge - 0.65 * exitKick) * portraitDist];
    fov = 32;
    const unitScale = bt === "tall" ? 0.76 : 0.75;
    const kissRad = 0.80 + 0.68 * (1 - converge);
    const bodyRad = kissRad + btnDist * unitScale;

    for (let i = 0; i < 3; i++) {
      const ang = (i * Math.PI * 2) / 3 + spin + 0.55;
      const col = colours[i];
      items.push(
        renderRecorder({
          key: `flower-${i}`,
          bodyColor: col.body,
          accentColor: col.accent,
          loopColor: col.loop,
          position: [Math.cos(ang) * bodyRad, Math.sin(ang) * bodyRad, i * 0.04],
          rotation: [0.05, -0.04, ang + Math.PI - btnAng],
          scale: unitScale,
        })
      );
    }
  }

  const labelIn = easeOutCubic(clamp01((time - 0.05) / 0.28));
  const labelOut = 1 - easeInCubic(clamp01((time - 2.48) / 0.16));
  const labelOpacity = time < c5 ? labelIn * labelOut : 0;
  const bigFontSize = Math.min(shortSide * (isPortrait ? 0.056 : 0.049), (width * 0.44) / Math.max(6, CONFIG.factBig.length * 0.72));
  const smallFontSize = Math.max(15, bigFontSize * 0.56);

  return (
    <div style={{ width, height, position: "relative", background: CONFIG.studioBg, overflow: "hidden" }}>
      <Canvas
        gl={{ antialias: true, alpha: true, toneMappingExposure: 1.06 }}
        camera={{ position: camPos, lookAt: camLook, fov }}
        style={{ position: "absolute", inset: 0, width: "100%", height: "100%" }}
      >
        <dataTexture
          attach="environment"
          args={[envData, envW, envH, RGBAFormat, FloatType]}
          mapping={EquirectangularReflectionMapping}
          minFilter={LinearFilter}
          magFilter={LinearFilter}
          needsUpdate
        />
        <ambientLight intensity={0.04} />
        <directionalLight position={[-3.6, 4.9, 3.8]} intensity={2.85} color="#fffef9" />
        <directionalLight position={[4.5, -2.2, 1.6]} intensity={0.05} color="#cfd6e4" />
        <directionalLight position={[-4.8, 2.6, -3.4]} intensity={4.0} color="#ffffff" />
        <directionalLight position={[3.8, 3.4, -3.8]} intensity={2.0} color="#ffffff" />
        {items}
      </Canvas>

      {/* Lower-right Swiss mono fact label */}
      {labelOpacity > 0.01 && (
        <div
          style={{
            position: "absolute",
            right: isPortrait ? "8%" : "5.2%",
            bottom: isPortrait ? "9%" : "7.5%",
            textAlign: "right",
            opacity: labelOpacity,
            transform: `translateY(${(1 - labelIn) * 14}px)`,
            fontFamily: `"${CONFIG.fontMono}", monospace`,
            pointerEvents: "none",
          }}
        >
          <div
            style={{
              fontSize: bigFontSize,
              fontWeight: 500,
              letterSpacing: "0.11em",
              color: "#3A3C40",
              lineHeight: 1.15,
              textTransform: "uppercase",
            }}
          >
            {CONFIG.factBig}
          </div>
          <div
            style={{
              fontSize: smallFontSize,
              fontWeight: 300,
              letterSpacing: "0.13em",
              color: "#7A7E86",
              marginTop: shortSide * 0.008,
              textTransform: "uppercase",
            }}
          >
            {CONFIG.factSmall}
          </div>
        </div>
      )}
    </div>
  );
}
