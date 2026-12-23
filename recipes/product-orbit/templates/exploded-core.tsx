// Product Orbit — Scene 3: Weightless Approach & Rich 8-Layer Exploded Internal Hardware Stack
// Target: 1920x1080 (adapts to 1080x1920), 50 fps, 4.44 s (222 frames)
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
  Path,
  RepeatWrapping,
  RGBAFormat,
  Shape,
  SRGBColorSpace,
  Vector2,
  Vector3,
} from "three";

export default function Graphic({ time, width, height }: { time: number; width: number; height: number }) {
  const CONFIG = {
    productName: "PEBBLE ONE",
    // Battery label text (used when "cell" is in `parts`). Supported characters: A-Z, 0-9, space, '.', '-', '+' (other chars render as space).
    cellLabel: "LI-ION CELL", // Secondary cell chemistry/module line ("" omits the line)
    cellSpec: "3.85V 1480MAH 5.7WH",
    cellVoltage: "3.85V", // Printed between "+ ... -" on the cell label (same supported character set; "" omits the line)
    // Internal parts between front shell and rear shell, front to back. Spacing adapts automatically to the list length.
    // Available kinds: "gasket" | "coil" | "magnet" | "board" | "cell" | "frame" | "led" | "lens" | "insulation"
    parts: ["gasket", "coil", "magnet", "board", "cell", "frame"] as Array<
      "gasket" | "coil" | "magnet" | "board" | "cell" | "frame" | "led" | "lens" | "insulation"
    >,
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
    glbModel: "", // Plastic sandbox lacks Three.js GLTFLoader; use `body`, `loop`, `surface`, `face`, `parts`, & `dims`
    bodyColor: "#F5F2EA", // Warm Bone
    loopColor: "#D6CFC0",
    accentOverride: "", // empty inherits CONFIG.accent
    factBig: "COPPER COIL",
    factSmall: "32-BIT CAPTURE",
    fontMono: "IBM Plex Mono",
    dims: {
      tall: { w: 1.72, h: 2.30, d: 0.54, radii: [0.58, 0.34, 0.58, 0.38] as [number, number, number, number] },
      square: { w: 2.02, h: 2.02, d: 0.54, radii: [0.62, 0.36, 0.62, 0.40] as [number, number, number, number] },
      round: { w: 2.12, h: 2.12, d: 0.54, radii: [1.05, 1.05, 1.05, 1.05] as [number, number, number, number] },
    },
    explodeStart: 1.48,
    closeStart: 4.02,
    duration: 4.44,
  };

  const accent = CONFIG.accentOverride || CONFIG.accent;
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
  const easeInOutCubic = (u: number) => {
    const x = clamp01(u);
    return x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
  };
  const easeInCubic = (u: number) => Math.pow(clamp01(u), 3);

  // High-contrast studio HDR softbox rig tuned for bone polymer, fine copper rings, chrome & anodized metal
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
    val += 7.4 * smoothRect(az, el, -1.55, 0.20, 0.36, 1.38, 0.22);
    val += 12.8 * smoothRect(az, el, -2.58, -2.06, -0.28, 1.18, 0.11);
    val += 5.2 * smoothRect(az, el, 1.82, 2.32, 0.12, 1.08, 0.13);
    const negRight = smoothRect(az, el, 0.62, 2.02, -0.96, 0.62, 0.22);
    const negBottom = smoothRect(az, el, -1.45, 1.75, -1.48, -0.14, 0.24);
    val = val * (1 - 0.95 * negRight) * (1 - 0.80 * negBottom);
    const tint = c === 0 ? 1.0 : c === 1 ? 0.998 : 0.992;
    return Math.max(0.015, val * tint);
  });

  // Fine bead-blasted polymer grain bump texture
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

  // Flush top feature texture: "grille" (11 acoustic slots) or "bar" (capacitive satin touch bar)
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
            r = Math.round(r * (1 - slotMask) + 15 * slotMask);
            g = Math.round(g * (1 - slotMask) + 17 * slotMask);
            b = Math.round(b * (1 - slotMask) + 20 * slotMask);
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

  // Flush round dial texture: "audio" (OLED), "sun" (sunrise horizon), or "ring" (optical lens/aperture)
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
          const sheen = 72;
          r = sheen;
          g = sheen + 2;
          b = sheen + 6;
        } else {
          const dRec = Math.hypot(nx, ny - 0.42);
          if (dRec < 0.10) {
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

  // Woven loop texture
  const makeWovenLoopTextures = (baseHex: string, accentHex: string) => {
    const s = 64;
    const [br, bg, bb] = hexRgb(baseHex);
    const [ar, ag, ab] = hexRgb(accentHex);
    const colData = new Uint8Array(s * s * 4);
    for (let y = 0; y < s; y++) {
      for (let x = 0; x < s; x++) {
        const u = (x / s) * 14;
        const v = (y / s) * 8;
        const weave = 0.5 + 0.5 * Math.max(Math.sin((u + v) * Math.PI), Math.sin((u - v) * Math.PI));
        const fleck = Math.sin((u * 0.5 + v * 0.5) * Math.PI) > 0.72 ? 0.48 : 0;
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

  // Procedural printed label DataTexture for the battery cell (uses CONFIG.productName, CONFIG.cellLabel, CONFIG.cellSpec & CONFIG.cellVoltage)
  const makeCellLabelTexture = (title: string, label: string, spec: string, voltage: string, accentHex: string) => {
    const w = 512;
    const h = 512;
    const data = new Uint8Array(w * h * 4);
    const [ar, ag, ab] = hexRgb(accentHex);

    // Brushed aluminum-foil cell base with subtle horizontal grain
    for (let y = 0; y < h; y++) {
      const band = 196 + Math.round(12 * Math.sin(y * 0.24) + 6 * Math.sin(y * 0.93));
      for (let x = 0; x < w; x++) {
        const i = (y * w + x) * 4;
        const vig = 1 - 0.08 * Math.pow((x / w - 0.5) * 2, 2);
        const v = Math.round(band * vig);
        data[i] = v;
        data[i + 1] = v + 2;
        data[i + 2] = v + 6;
        data[i + 3] = 255;
      }
    }

    const fillRect = (x0: number, y0: number, rw: number, rh: number, r: number, g: number, b: number) => {
      const xa = Math.max(0, Math.floor(x0));
      const xb = Math.min(w, Math.ceil(x0 + rw));
      const ya = Math.max(0, Math.floor(y0));
      const yb = Math.min(h, Math.ceil(y0 + rh));
      for (let py = ya; py < yb; py++) {
        // Flip Y because DataTexture default flipY=false puts row 0 at bottom
        const ry = h - 1 - py;
        for (let px = xa; px < xb; px++) {
          const i = (ry * w + px) * 4;
          data[i] = r;
          data[i + 1] = g;
          data[i + 2] = b;
          data[i + 3] = 255;
        }
      }
    };

    // Crisp 5x7 uppercase monospace bitmap font for deterministic industrial silkscreen printing
    const FONT: Record<string, string[]> = {
      A: ["01110", "10001", "10001", "11111", "10001", "10001", "10001"],
      B: ["11110", "10001", "10001", "11110", "10001", "10001", "11110"],
      C: ["01110", "10001", "10000", "10000", "10000", "10001", "01110"],
      D: ["11100", "10010", "10001", "10001", "10001", "10010", "11100"],
      E: ["11111", "10000", "10000", "11110", "10000", "10000", "11111"],
      F: ["11111", "10000", "10000", "11110", "10000", "10000", "10000"],
      G: ["01110", "10001", "10000", "10111", "10001", "10001", "01110"],
      H: ["10001", "10001", "10001", "11111", "10001", "10001", "10001"],
      I: ["01110", "00100", "00100", "00100", "00100", "00100", "01110"],
      J: ["00111", "00010", "00010", "00010", "10010", "10010", "01100"],
      K: ["10001", "10010", "10100", "11000", "10100", "10010", "10001"],
      L: ["10000", "10000", "10000", "10000", "10000", "10000", "11111"],
      M: ["10001", "11011", "10101", "10101", "10001", "10001", "10001"],
      N: ["10001", "11001", "10101", "10011", "10001", "10001", "10001"],
      O: ["01110", "10001", "10001", "10001", "10001", "10001", "01110"],
      P: ["11110", "10001", "10001", "11110", "10000", "10000", "10000"],
      Q: ["01110", "10001", "10001", "10001", "10101", "10010", "01101"],
      R: ["11110", "10001", "10001", "11110", "10100", "10010", "10001"],
      S: ["01111", "10000", "10000", "01110", "00001", "00001", "11110"],
      T: ["11111", "00100", "00100", "00100", "00100", "00100", "00100"],
      U: ["10001", "10001", "10001", "10001", "10001", "10001", "01110"],
      V: ["10001", "10001", "10001", "10001", "10001", "01010", "00100"],
      W: ["10001", "10001", "10001", "10101", "10101", "11011", "10001"],
      X: ["10001", "10001", "01010", "00100", "01010", "10001", "10001"],
      Y: ["10001", "10001", "01010", "00100", "00100", "00100", "00100"],
      Z: ["11111", "00001", "00010", "00100", "01000", "10000", "11111"],
      "0": ["01110", "10011", "10101", "10101", "11001", "10001", "01110"],
      "1": ["00100", "01100", "00100", "00100", "00100", "00100", "01110"],
      "2": ["01110", "10001", "00001", "00110", "01000", "10000", "11111"],
      "3": ["11110", "00001", "00001", "01110", "00001", "00001", "11110"],
      "4": ["00010", "00110", "01010", "10010", "11111", "00010", "00010"],
      "5": ["11111", "10000", "11110", "00001", "00001", "10001", "01110"],
      "6": ["01110", "10000", "11110", "10001", "10001", "10001", "01110"],
      "7": ["11111", "00001", "00010", "00100", "01000", "01000", "01000"],
      "8": ["01110", "10001", "10001", "01110", "10001", "10001", "01110"],
      "9": ["01110", "10001", "10001", "01111", "00001", "00001", "01110"],
      ".": ["00000", "00000", "00000", "00000", "00000", "01100", "01100"],
      "-": ["00000", "00000", "00000", "11111", "00000", "00000", "00000"],
      "+": ["00000", "00100", "00100", "11111", "00100", "00100", "00000"],
      " ": ["00000", "00000", "00000", "00000", "00000", "00000", "00000"],
    };

    const drawText = (str: string, cx: number, y: number, scale: number, r: number, g: number, b: number) => {
      const s = str.toUpperCase();
      const charW = 6 * scale;
      const startX = cx - (s.length * charW - scale) / 2;
      for (let ci = 0; ci < s.length; ci++) {
        const glyph = FONT[s[ci]] || FONT[" "];
        for (let gy = 0; gy < 7; gy++) {
          for (let gx = 0; gx < 5; gx++) {
            if (glyph[gy][gx] === "1") {
              fillRect(startX + ci * charW + gx * scale, y + gy * scale, scale, scale, r, g, b);
            }
          }
        }
      }
    };

    // Matte dark charcoal label panel centered on the aluminum pouch cell
    fillRect(46, 54, 420, 404, 34, 37, 42);
    // Accent header stripe
    fillRect(46, 54, 420, 18, ar, ag, ab);
    // Thin white technical rules
    fillRect(70, 182, 372, 3, 98, 104, 114);
    fillRect(70, 312, 372, 3, 98, 104, 114);
    // Printed product name from CONFIG (left-shifted slightly so full name reads cleanly behind PCB in 3/4 view)
    const titleScale = Math.max(4, Math.min(7, Math.floor(330 / (Math.max(4, title.length) * 6))));
    drawText(title, 232, 114, titleScale, 240, 242, 246);
    if (label) {
      const labelScale = Math.max(2, Math.min(3, Math.floor(340 / (Math.max(11, label.length) * 6))));
      drawText(label, 232, 206, labelScale, 165, 170, 180);
    }
    const specScale = Math.max(3, Math.min(4, Math.floor(340 / (Math.max(8, spec.length) * 6))));
    drawText(spec, 232, 252, specScale, 234, 236, 242);
    if (voltage) {
      drawText(`+  ${voltage}  -`, 232, 340, 4, ar, ag, ab);
    }
    // Minimal industrial barcode strips at bottom of label
    for (let k = 0; k < 28; k++) {
      const bw = (k * 7 + 3) % 4 === 0 ? 7 : 3;
      fillRect(92 + k * 12, 396, bw, 36, 182, 186, 194);
    }

    const tex = new DataTexture(data, w, h, RGBAFormat);
    tex.colorSpace = SRGBColorSpace;
    tex.minFilter = LinearMipmapLinearFilter;
    tex.magFilter = LinearFilter;
    tex.generateMipmaps = true;
    tex.needsUpdate = true;
    return tex;
  };

  // Subtle PCB copper trace & solder-mask silkscreen texture (256x256)
  const makePcbTexture = () => {
    const s = 256;
    const data = new Uint8Array(s * s * 4);
    for (let y = 0; y < s; y++) {
      for (let x = 0; x < s; x++) {
        const i = (y * s + x) * 4;
        // Deep matte emerald-charcoal solder mask
        let r = 20;
        let g = 36;
        let b = 33;
        // Orthogonal + 45deg copper micro-traces under solder mask
        const trace =
          (x % 24 === 6 && y > 28 && y < 228) ||
          (y % 28 === 10 && x > 24 && x < 232) ||
          ((x + y) % 46 === 0 && x > 48 && x < 208 && y > 48 && y < 208);
        if (trace) {
          r = 34;
          g = 62;
          b = 54;
        }
        // White silkscreen border frame
        const border = x === 14 || x === s - 15 || y === 14 || y === s - 15;
        if (border && x >= 14 && x <= s - 15 && y >= 14 && y <= s - 15) {
          r = 148;
          g = 158;
          b = 156;
        }
        data[i] = r;
        data[i + 1] = g;
        data[i + 2] = b;
        data[i + 3] = 255;
      }
    }
    const tex = new DataTexture(data, s, s, RGBAFormat);
    tex.colorSpace = SRGBColorSpace;
    tex.needsUpdate = true;
    return tex;
  };

  // Asymmetric pebble silhouette using true circular arcs (clean single circle for round body)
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

  // CNC Mid-Frame shape with hollowed-out center cavity
  const makeFrameShape = (w: number, h: number, radii: [number, number, number, number]) => {
    const outer = makePebbleShape(w, h, radii);
    const hole = new Path();
    const hw = w * 0.36;
    const hh = h * 0.36;
    const hr = 0.14;
    hole.moveTo(-hw + hr, -hh);
    hole.lineTo(hw - hr, -hh);
    hole.absarc(hw - hr, -hh + hr, hr, -Math.PI / 2, 0, false);
    hole.lineTo(hw, hh - hr);
    hole.absarc(hw - hr, hh - hr, hr, 0, Math.PI / 2, false);
    hole.lineTo(-hw + hr, hh);
    hole.absarc(-hw + hr, hh - hr, hr, Math.PI / 2, Math.PI, false);
    hole.lineTo(-hw, -hh + hr);
    hole.absarc(-hw + hr, -hh + hr, hr, Math.PI, Math.PI * 1.5, false);
    outer.holes.push(hole);
    return outer;
  };

  // Sculpted matte silicone acoustic gasket profile (completely separated from coil — ZERO Z-fighting)
  const makeGasketProfile = () => {
    const pts: [number, number][] = [
      [0.34, -0.055],
      [0.54, -0.055],
      [0.62, -0.020],
      [0.62, 0.045],
      [0.56, 0.075],
      [0.44, 0.075],
      [0.39, 0.035],
      [0.34, 0.035],
      [0.34, -0.055],
    ];
    return pts.map(([r, y]) => new Vector2(r, y));
  };

  // Hollow precision machined coil end-flange profile (open bore, zero flat solid plug)
  const makeCoilFlangeProfile = () => {
    const pts: [number, number][] = [
      [0.36, -0.014],
      [0.545, -0.014],
      [0.555, -0.006],
      [0.555, 0.006],
      [0.545, 0.014],
      [0.36, 0.014],
      [0.35, 0.006],
      [0.35, -0.006],
      [0.36, -0.014],
    ];
    return pts.map(([r, y]) => new Vector2(r, y));
  };

  // Machined dark magnetic yoke cup profile for the neodymium magnet stage
  const makeMagnetYokeProfile = () => {
    const pts: [number, number][] = [
      [0.001, -0.13],
      [0.54, -0.13],
      [0.58, -0.09],
      [0.58, 0.09],
      [0.52, 0.11],
      [0.48, 0.09],
      [0.48, -0.05],
      [0.24, -0.05],
      [0.24, 0.12],
      [0.21, 0.14],
      [0.001, 0.14],
    ];
    return pts.map(([r, y]) => new Vector2(r, y));
  };

  // Matte-black machined optical lens barrel profile (for "lens" part)
  const makeLensBarrelProfile = () => {
    const pts: [number, number][] = [
      [0.36, -0.18],
      [0.50, -0.18],
      [0.54, -0.14],
      [0.54, -0.04],
      [0.57, -0.02],
      [0.57, 0.12],
      [0.54, 0.16],
      [0.51, 0.18],
      [0.44, 0.18],
      [0.42, 0.12],
      [0.38, 0.08],
      [0.38, -0.14],
      [0.36, -0.18],
    ];
    return pts.map(([r, y]) => new Vector2(r, y));
  };

  // Double-wall stainless steel insulated inner cup profile (for "insulation" part)
  const makeInsulationCupProfile = () => {
    const pts: [number, number][] = [
      [0.001, -0.20],
      [0.46, -0.20],
      [0.53, -0.16],
      [0.54, -0.10],
      [0.54, 0.15],
      [0.525, 0.19],
      [0.495, 0.19],
      [0.48, 0.15],
      [0.47, -0.11],
      [0.42, -0.15],
      [0.001, -0.15],
    ];
    return pts.map(([r, y]) => new Vector2(r, y));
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

  // Instanced tiny SMD capacitors & gold pads on the PCB
  const makeSmdMatrices = (pw: number, ph: number) => {
    const pts: [number, number, number, number][] = [
      [-pw * 0.34, ph * 0.28, 0.11, 0.045], [-pw * 0.34, ph * 0.18, 0.11, 0.045], [-pw * 0.34, ph * 0.08, 0.11, 0.045],
      [-pw * 0.34, -ph * 0.02, 0.11, 0.045], [-pw * 0.34, -ph * 0.18, 0.07, 0.13], [-pw * 0.22, -ph * 0.34, 0.08, 0.045],
      [-pw * 0.08, -ph * 0.34, 0.08, 0.045], [pw * 0.08, -ph * 0.34, 0.08, 0.045], [pw * 0.22, -ph * 0.34, 0.08, 0.045],
      [pw * 0.34, -ph * 0.18, 0.08, 0.12], [pw * 0.34, ph * 0.02, 0.10, 0.055], [pw * 0.34, ph * 0.14, 0.10, 0.055],
      [pw * 0.18, ph * 0.34, 0.09, 0.05], [pw * 0.02, ph * 0.34, 0.09, 0.05], [-pw * 0.14, ph * 0.34, 0.09, 0.05],
    ];
    const mats: number[] = [];
    for (const [x, y, sx, sy] of pts) {
      mats.push(sx, 0, 0, 0, 0, sy, 0, 0, 0, 0, 0.036, 0, x, y, 0.068, 1);
    }
    return { matrices: Float32Array.from(mats), count: pts.length };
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

  const pcbW = dim.w * 0.72;
  const pcbH = dim.h * 0.72;
  const pcbShape = makePebbleShape(pcbW, pcbH, dim.radii.map((r) => Math.max(0.08, r * 0.55)) as [number, number, number, number]);
  const cellW = dim.w * 0.66;
  const cellH = dim.h * 0.64;
  const cellShape = makePebbleShape(cellW, cellH, [0.10, 0.10, 0.10, 0.10]);
  const frameShape = makeFrameShape(dim.w * 0.88, dim.h * 0.88, dim.radii.map((r) => Math.max(0.10, r * 0.80)) as [number, number, number, number]);
  const gasketProfile = makeGasketProfile();
  const coilFlangeProfile = makeCoilFlangeProfile();
  const yokeProfile = makeMagnetYokeProfile();
  const lensBarrelProfile = makeLensBarrelProfile();
  const insulationCupProfile = makeInsulationCupProfile();
  const smd = makeSmdMatrices(pcbW, pcbH);

  // Corner micro-screw XY coordinates
  const sx = dim.w * 0.33;
  const sy = dim.h * 0.33;
  const screwCoords: [number, number][] = [
    [-sx, sy],
    [sx, sy],
    [sx, -sy],
    [-sx, -sy],
  ];

  // Fine copper wire coil turns (14 individual clean torus rings, ZERO surface overlap!)
  const coilTurns = Array.from({ length: 14 }, (_, k) => -0.143 + k * 0.022);
  // 12 warm SMD LEDs arranged around white MCPCB disc (for "led" part)
  const ledAngles = Array.from({ length: 12 }, (_, k) => (k / 12) * Math.PI * 2);

  const grainTex = isMetal ? undefined : makeGrainTexture();
  const speakerTex = CONFIG.face.slot !== "none" ? makeSpeakerBandTexture(CONFIG.bodyColor, CONFIG.face.slot) : undefined;
  const screenTex = CONFIG.face.dial !== "none" ? makeRoundScreenTexture(accent, time, CONFIG.face.dial) : undefined;
  const cleanContourTex = isCleanFront ? makeCleanContourTexture(CONFIG.bodyColor, bt) : undefined;
  const loopMap = CONFIG.loop ? makeWovenLoopTextures(CONFIG.loopColor, accent) : undefined;
  const cellLabelTex = makeCellLabelTexture(CONFIG.productName, CONFIG.cellLabel, CONFIG.cellSpec, CONFIG.cellVoltage, accent);
  const pcbTex = makePcbTexture();
  const isDark = new Color(CONFIG.bodyColor).getHSL({ h: 0, s: 0, l: 0 }).l < 0.38;
  const shellCurveSegs = bt === "round" ? 72 : 32;
  const pcbCurveSegs = bt === "round" ? 72 : 24;
  const frameCurveSegs = bt === "round" ? 72 : 28;

  // Phase 1 (0..1.48s): single unit tumbles weightless into diagonal axis alignment and pushes in
  // Phase 2 (1.48..4.44s): dramatic axial explosion along local Z, slow macro orbit, crisp snap shut
  let explode = 0;
  let camPos: [number, number, number] = [0, 0, 5.4];
  let camLook: [number, number, number] = [0, 0, 0];
  let objRot: [number, number, number] = [0, 0, 0];
  let fov = 30;
  let dofStrength = 0;

  if (time < CONFIG.explodeStart) {
    const u = clamp01(time / CONFIG.explodeStart);
    const e = easeOutQuint(u);
    const preOpen = easeInCubic(clamp01((u - 0.72) / 0.28));
    explode = 0.20 * preOpen;
    camPos = [(-0.45 - 1.15 * preOpen) * portraitDist, (0.20 + 0.45 * preOpen) * portraitDist, (5.85 - 0.95 * e - 0.50 * preOpen) * portraitDist];
    camLook = [isPortrait && CONFIG.loop ? 0.14 : 0, 0, 0.06 * preOpen];
    objRot = [-0.26 * e - 0.12 * preOpen, -0.65 * (1 - e) + 0.58 * e, -0.44 * (1 - e) - 0.24 * e];
    fov = 31;
    dofStrength = 0.22 * preOpen;
  } else {
    const u = clamp01((time - CONFIG.explodeStart) / (CONFIG.duration - CONFIG.explodeStart));
    const openE = easeOutQuint(clamp01((time - CONFIG.explodeStart) / 0.85));
    const closeE = easeInOutCubic(clamp01((time - CONFIG.closeStart) / (CONFIG.duration - CONFIG.closeStart)));
    explode = (0.20 + 0.84 * openE) * (1 - closeE);

    const orbit = easeOutCubic(u);
    const expDist = isPortrait ? 3.22 : 1.0;
    camPos = [
      (-3.45 + 0.52 * orbit - 0.65 * closeE) * expDist,
      (1.18 - 0.26 * orbit) * expDist,
      (4.75 - 0.25 * openE + 0.18 * orbit + 0.90 * closeE) * expDist,
    ];
    camLook = [isPortrait ? 0.10 * explode : -0.32 * (1 - closeE), isPortrait ? -0.06 : -0.17, 0.14 * explode];
    objRot = [-0.22 + 0.08 * orbit, 0.72 - 0.28 * orbit - 0.42 * closeE, -0.26 + 0.10 * orbit];
    fov = 29;
    dofStrength = 0.34 * (1 - closeE);
  }

  // Dynamic axial spacing from CONFIG.parts (preserves exact legacy positions when default 6-part stack is used in 16:9)
  const defaultParts = ["gasket", "coil", "magnet", "board", "cell", "frame"];
  const isDefaultParts =
    CONFIG.parts.length === defaultParts.length && CONFIG.parts.every((p, i) => p === defaultParts[i]);
  const nParts = CONFIG.parts.length;
  const expZ = isPortrait ? explode * (nParts > 6 ? 0.66 : 0.74) : explode;

  let frontZ: number;
  let backZ: number;
  let partZs: number[];
  let screwsFrontZ: number;
  let screwsBackZ: number;

  if (isDefaultParts) {
    frontZ = expZ * 2.50;
    partZs = [
      Math.max(0, expZ - 0.12) * 1.72,
      Math.max(0, expZ - 0.12) * 1.10,
      Math.max(0, expZ - 0.10) * 0.50,
      -expZ * 0.12,
      -expZ * 0.82,
      -expZ * 1.44,
    ];
    backZ = -expZ * 2.08;
    screwsFrontZ = Math.max(0, expZ - 0.12) * 1.42;
    screwsBackZ = -expZ * 1.76;
  } else {
    const gap = nParts <= 3 ? 0.80 : nParts <= 5 ? 0.70 : nParts <= 6 ? 0.64 : Math.max(0.46, 4.1 / (nParts + 1));
    const span = gap * (nParts + 1);
    const frontMul = 0.21 + span * 0.5;
    const backMul = 0.21 - span * 0.5;
    frontZ = expZ * frontMul;
    backZ = expZ * backMul;
    partZs = CONFIG.parts.map((_, idx) => {
      const mul = frontMul - gap * (idx + 1);
      return mul > 0 ? Math.max(0, expZ - 0.10) * mul : expZ * mul;
    });
    const firstMid = nParts >= 2 ? (partZs[0] + partZs[1]) * 0.5 : (frontZ + (partZs[0] ?? backZ)) * 0.5;
    const lastMid = nParts >= 1 ? (partZs[nParts - 1] + backZ) * 0.5 : backZ * 0.5;
    screwsFrontZ = firstMid;
    screwsBackZ = lastMid;
  }

  const showInternals = explode > 0.02;

  const renderPart = (
    kind: "gasket" | "coil" | "magnet" | "board" | "cell" | "frame" | "led" | "lens" | "insulation",
    z: number,
    key: string
  ) => {
    switch (kind) {
      case "gasket":
        return (
          <group key={key} position={[0, 0, z]} rotation={[Math.PI / 2, 0, 0]} visible={showInternals}>
            <mesh>
              <latheGeometry args={[gasketProfile, 64]} />
              <meshPhysicalMaterial color="#1f2228" roughness={0.62} metalness={0.08} clearcoat={0.22} clearcoatRoughness={0.35} envMapIntensity={1.1} />
            </mesh>
            <mesh position={[0, -0.055, 0]}>
              <sphereGeometry args={[0.37, 44, 22, 0, Math.PI * 2, 0, Math.PI * 0.44]} />
              <meshPhysicalMaterial color="#2a2d35" roughness={0.38} metalness={0.25} clearcoat={0.45} clearcoatRoughness={0.18} envMapIntensity={1.3} />
            </mesh>
            <mesh position={[0, 0.074, 0]} rotation={[Math.PI / 2, 0, 0]}>
              <torusGeometry args={[0.50, 0.022, 18, 64]} />
              <meshStandardMaterial color="#e2e6ee" metalness={0.96} roughness={0.12} envMapIntensity={1.7} />
            </mesh>
          </group>
        );
      case "coil":
        return (
          <group key={key} position={[0, 0, z]} rotation={[Math.PI / 2, 0, 0]} visible={showInternals}>
            <mesh>
              <cylinderGeometry args={[0.45, 0.45, 0.34, 56, 1, true]} />
              <meshStandardMaterial color="#1b1e24" metalness={0.86} roughness={0.26} envMapIntensity={1.4} />
            </mesh>
            <mesh>
              <cylinderGeometry args={[0.36, 0.36, 0.34, 48, 1, true]} />
              <meshStandardMaterial color="#121419" metalness={0.82} roughness={0.34} />
            </mesh>
            <mesh position={[0, 0.168, 0]}>
              <latheGeometry args={[coilFlangeProfile, 64]} />
              <meshStandardMaterial color="#cfd4de" metalness={0.95} roughness={0.14} envMapIntensity={1.75} />
            </mesh>
            <mesh position={[0, -0.168, 0]}>
              <latheGeometry args={[coilFlangeProfile, 64]} />
              <meshStandardMaterial color="#23262e" metalness={0.88} roughness={0.24} envMapIntensity={1.45} />
            </mesh>
            {coilTurns.map((ty, idx) => (
              <mesh key={idx} position={[0, ty, 0]} rotation={[Math.PI / 2, 0, 0]}>
                <torusGeometry args={[0.505, 0.0115, 12, 72]} />
                <meshStandardMaterial color="#e6893b" metalness={0.95} roughness={0.15} envMapIntensity={1.85} />
              </mesh>
            ))}
          </group>
        );
      case "magnet":
        return (
          <group key={key} position={[0, 0, z]} rotation={[Math.PI / 2, 0, 0]} visible={showInternals}>
            <mesh>
              <latheGeometry args={[yokeProfile, 64]} />
              <meshPhysicalMaterial color="#1b1e25" metalness={0.90} roughness={0.20} clearcoat={0.55} clearcoatRoughness={0.14} envMapIntensity={1.65} />
            </mesh>
            <mesh position={[0, 0.02, 0]}>
              <cylinderGeometry args={[0.455, 0.455, 0.11, 56]} />
              <meshStandardMaterial color="#dce2ec" metalness={0.98} roughness={0.09} envMapIntensity={1.9} />
            </mesh>
            <mesh position={[0, 0.085, 0]}>
              <cylinderGeometry args={[0.20, 0.22, 0.10, 48]} />
              <meshStandardMaterial color="#2c303a" metalness={0.92} roughness={0.18} envMapIntensity={1.6} />
            </mesh>
          </group>
        );
      case "board":
        return (
          <group key={key} position={[0, 0, z]} visible={showInternals}>
            <mesh>
              <extrudeGeometry
                args={[pcbShape, { depth: 0.048, bevelEnabled: true, bevelThickness: 0.008, bevelSize: 0.008, bevelSegments: 2, curveSegments: pcbCurveSegs }]}
              />
              <meshStandardMaterial map={pcbTex} roughness={0.52} metalness={0.20} />
            </mesh>
            <mesh position={[0, 0.02, 0.076]}>
              <boxGeometry args={[0.36, 0.36, 0.048]} />
              <meshStandardMaterial color="#101216" roughness={0.34} metalness={0.35} />
            </mesh>
            <mesh position={[-0.12, 0.14, 0.102]}>
              <circleGeometry args={[0.022, 16]} />
              <meshBasicMaterial color={accent} toneMapped={false} />
            </mesh>
            <mesh position={[0, -0.44, 0.084]}>
              <boxGeometry args={[0.46, 0.24, 0.064]} />
              <meshStandardMaterial color="#cfd5df" metalness={0.94} roughness={0.18} envMapIntensity={1.65} />
            </mesh>
            <mesh position={[-0.24, 0.56, 0.074]}>
              <boxGeometry args={[0.16, 0.12, 0.044]} />
              <meshStandardMaterial color="#e0b550" metalness={0.95} roughness={0.16} envMapIntensity={1.7} />
            </mesh>
            <mesh position={[0.24, 0.56, 0.074]}>
              <boxGeometry args={[0.16, 0.12, 0.044]} />
              <meshStandardMaterial color="#e0b550" metalness={0.95} roughness={0.16} envMapIntensity={1.7} />
            </mesh>
            <mesh position={[0, 0.02, 0.060]}>
              <ringGeometry args={[0.26, 0.30, 36]} />
              <meshStandardMaterial color="#e2b858" metalness={0.96} roughness={0.15} />
            </mesh>
            <instancedMesh args={[undefined, undefined, smd.count]}>
              <instancedBufferAttribute attach="instanceMatrix" args={[smd.matrices, 16]} />
              <boxGeometry args={[1, 1, 1]} />
              <meshStandardMaterial color="#d9b258" metalness={0.92} roughness={0.20} />
            </instancedMesh>
          </group>
        );
      case "cell":
        return (
          <group key={key} position={[0, 0, z]} visible={showInternals}>
            <mesh>
              <extrudeGeometry
                args={[cellShape, { depth: 0.12, bevelEnabled: true, bevelThickness: 0.020, bevelSize: 0.020, bevelSegments: 4, curveSegments: 20 }]}
              />
              <meshStandardMaterial color="#cfd4dd" metalness={0.88} roughness={0.22} envMapIntensity={1.55} />
            </mesh>
            <mesh position={[0, -0.02, 0.143]}>
              <planeGeometry args={[cellW * 0.88, cellH * 0.84]} />
              <meshStandardMaterial map={cellLabelTex} roughness={0.44} metalness={0.18} polygonOffset polygonOffsetFactor={-2} />
            </mesh>
            <mesh position={[0, cellH * 0.44, 0.135]}>
              <boxGeometry args={[cellW * 0.78, 0.11, 0.024]} />
              <meshPhysicalMaterial color="#c97d1a" roughness={0.22} metalness={0.12} clearcoat={0.85} clearcoatRoughness={0.12} />
            </mesh>
          </group>
        );
      case "frame":
        return (
          <group key={key} position={[0, 0, z]} visible={showInternals}>
            <mesh>
              <extrudeGeometry
                args={[frameShape, { depth: 0.095, bevelEnabled: true, bevelThickness: 0.014, bevelSize: 0.014, bevelSegments: 4, curveSegments: frameCurveSegs }]}
              />
              <meshStandardMaterial color="#c6cbd5" metalness={0.88} roughness={0.24} envMapIntensity={1.65} />
            </mesh>
          </group>
        );
      case "led":
        // Ring of 12 small warm SMD LEDs on a white ceramic MCPCB disc with aluminium heatsink rim
        return (
          <group key={key} position={[0, 0, z]} rotation={[Math.PI / 2, 0, 0]} visible={showInternals}>
            {/* White ceramic MCPCB disc */}
            <mesh>
              <cylinderGeometry args={[0.58, 0.58, 0.056, 64]} />
              <meshPhysicalMaterial color="#f4f3ee" roughness={0.30} metalness={0.04} clearcoat={0.24} clearcoatRoughness={0.28} envMapIntensity={1.25} />
            </mesh>
            {/* Brushed aluminium heatsink outer rim */}
            <mesh position={[0, -0.012, 0]} rotation={[Math.PI / 2, 0, 0]}>
              <torusGeometry args={[0.585, 0.024, 16, 64]} />
              <meshStandardMaterial color="#cfd5df" metalness={0.92} roughness={0.20} envMapIntensity={1.65} />
            </mesh>
            {/* Subtle fine copper circular bus trace on white disc */}
            <mesh position={[0, 0.030, 0]} rotation={[-Math.PI / 2, 0, 0]}>
              <ringGeometry args={[0.37, 0.42, 56]} />
              <meshStandardMaterial color="#d8a24c" metalness={0.86} roughness={0.24} />
            </mesh>
            {/* Central diffuser / driver hub */}
            <mesh position={[0, 0.032, 0]}>
              <cylinderGeometry args={[0.17, 0.19, 0.034, 40]} />
              <meshStandardMaterial color="#e6e4de" roughness={0.38} metalness={0.10} />
            </mesh>
            {/* 12 warm SMD LED emitters seated evenly on the ring */}
            {ledAngles.map((ang, li) => (
              <group key={li} position={[Math.cos(ang) * 0.395, 0.036, Math.sin(ang) * 0.395]} rotation={[0, -ang, 0]}>
                <mesh>
                  <boxGeometry args={[0.078, 0.022, 0.078]} />
                  <meshStandardMaterial color="#2a2d34" roughness={0.40} metalness={0.35} />
                </mesh>
                <mesh position={[0, 0.016, 0]}>
                  <cylinderGeometry args={[0.028, 0.031, 0.016, 16]} />
                  <meshStandardMaterial color="#ffda75" emissive="#ffb838" emissiveIntensity={1.45} roughness={0.18} />
                </mesh>
              </group>
            ))}
          </group>
        );
      case "lens":
        // Optical convex glass lens seated inside a matte-black anodized barrel with chrome bayonet rear ring
        return (
          <group key={key} position={[0, 0, z]} rotation={[Math.PI / 2, 0, 0]} visible={showInternals}>
            {/* Matte-black machined aluminium lens barrel */}
            <mesh>
              <latheGeometry args={[lensBarrelProfile, 64]} />
              <meshPhysicalMaterial color="#181b21" roughness={0.34} metalness={0.72} clearcoat={0.26} clearcoatRoughness={0.24} envMapIntensity={1.55} />
            </mesh>
            {/* Thin anodized accent trim ring around outer barrel */}
            <mesh position={[0, 0.10, 0]} rotation={[Math.PI / 2, 0, 0]}>
              <torusGeometry args={[0.574, 0.012, 12, 64]} />
              <meshStandardMaterial color={accent} metalness={0.62} roughness={0.22} envMapIntensity={1.6} />
            </mesh>
            {/* Chrome rear mount bayonet ring */}
            <mesh position={[0, -0.178, 0]} rotation={[Math.PI / 2, 0, 0]}>
              <torusGeometry args={[0.45, 0.022, 14, 56]} />
              <meshStandardMaterial color="#dce1ea" metalness={0.96} roughness={0.14} envMapIntensity={1.8} />
            </mesh>
            {/* Deep dark inner optical aperture baffle */}
            <mesh position={[0, -0.02, 0]}>
              <cylinderGeometry args={[0.37, 0.37, 0.06, 48]} />
              <meshStandardMaterial color="#0b0d12" roughness={0.65} metalness={0.25} />
            </mesh>
            {/* Secondary inner coated glass element */}
            <mesh position={[0, -0.46, 0]}>
              <sphereGeometry args={[0.62, 40, 20, 0, Math.PI * 2, 0, Math.PI * 0.20]} />
              <meshPhysicalMaterial color="#3a7aa8" transparent opacity={0.42} roughness={0.05} metalness={0.15} clearcoat={1.0} clearcoatRoughness={0.03} envMapIntensity={2.0} />
            </mesh>
            {/* Convex multi-coated front optical glass element */}
            <mesh position={[0, -0.46, 0]}>
              <sphereGeometry args={[0.72, 48, 24, 0, Math.PI * 2, 0, Math.PI * 0.20]} />
              <meshPhysicalMaterial color="#b4d8f2" transparent opacity={0.56} roughness={0.03} metalness={0.10} clearcoat={1.0} clearcoatRoughness={0.02} envMapIntensity={2.25} />
            </mesh>
          </group>
        );
      case "insulation":
        // Double-wall vacuum-insulated brushed stainless steel inner cup with copper thermal band & silicone O-ring
        return (
          <group key={key} position={[0, 0, z]} rotation={[Math.PI / 2, 0, 0]} visible={showInternals}>
            {/* Hollow brushed stainless steel inner cup */}
            <mesh>
              <latheGeometry args={[insulationCupProfile, 64]} />
              <meshStandardMaterial color="#d4dae3" metalness={0.94} roughness={0.20} envMapIntensity={1.75} />
            </mesh>
            {/* Copper thermal foil band wrapped around outer waist */}
            <mesh position={[0, -0.02, 0]}>
              <cylinderGeometry args={[0.546, 0.546, 0.11, 56, 1, true]} />
              <meshStandardMaterial color="#d98648" metalness={0.92} roughness={0.22} envMapIntensity={1.7} />
            </mesh>
            {/* Matte charcoal silicone O-ring seal seated at cup lip */}
            <mesh position={[0, 0.186, 0]} rotation={[Math.PI / 2, 0, 0]}>
              <torusGeometry args={[0.51, 0.018, 14, 56]} />
              <meshStandardMaterial color="#23262d" roughness={0.72} metalness={0.06} />
            </mesh>
          </group>
        );
    }
  };

  const labelIn = easeOutCubic(clamp01((time - (CONFIG.explodeStart + 0.18)) / 0.34));
  const labelOut = 1 - easeInCubic(clamp01((time - (CONFIG.closeStart - 0.12)) / 0.22));
  const labelOpacity = time >= CONFIG.explodeStart ? labelIn * labelOut : 0;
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
        <directionalLight position={[-4.8, 2.6, -3.4]} intensity={4.2} color="#ffffff" />
        <directionalLight position={[3.8, 3.4, -3.8]} intensity={2.2} color="#ffffff" />

        <group rotation={objRot}>
          {/* 1. FRONT SHELL (slides forward along +Z) */}
          <group position={[0, 0, frontZ]}>
            <mesh position={[0, 0, 0.004]}>
              <extrudeGeometry
                args={[
                  shellShape,
                  { depth: frontDepth, bevelEnabled: true, bevelThickness: bevelT, bevelSize: bevelS, bevelSegments: 14, curveSegments: shellCurveSegs },
                ]}
              />
              <meshPhysicalMaterial
                color={CONFIG.bodyColor}
                roughness={isMetal ? 0.27 : isDark ? 0.36 : 0.38}
                metalness={isMetal ? (isDark ? 0.68 : 0.54) : 0.0}
                clearcoat={isMetal ? 0.14 : isDark ? 0.26 : 0.20}
                clearcoatRoughness={isMetal ? 0.34 : 0.26}
                bumpMap={grainTex}
                bumpScale={isMetal ? 0 : 0.0038}
                envMapIntensity={isMetal ? (isDark ? 1.65 : 1.52) : 1.32}
              />
            </mesh>
            {speakerTex && (
              <mesh position={[0, spkY, frontFaceZ + 0.0014]}>
                <planeGeometry args={[spkW, 0.095]} />
                <meshStandardMaterial map={speakerTex} transparent alphaTest={0.02} roughness={0.44} metalness={0.08} polygonOffset polygonOffsetFactor={-2} />
              </mesh>
            )}
            {screenTex && (
              <>
                <mesh position={[0, scrY, frontFaceZ - 0.009]} rotation={[Math.PI / 2, 0, 0]}>
                  <cylinderGeometry args={[scrRad + 0.011, scrRad + 0.013, 0.022, 44]} />
                  <meshStandardMaterial
                    color={CONFIG.face.dial === "ring" ? "#22252c" : isDark ? "#1a1d22" : "#9c9890"}
                    roughness={CONFIG.face.dial === "ring" ? 0.24 : 0.34}
                    metalness={CONFIG.face.dial === "ring" ? 0.85 : 0.55}
                  />
                </mesh>
                <mesh position={[0, scrY, frontFaceZ + 0.0024]}>
                  <circleGeometry args={[scrRad, 44]} />
                  <meshPhysicalMaterial
                    map={screenTex}
                    roughness={CONFIG.face.dial === "ring" ? 0.04 : 0.07}
                    clearcoat={1.0}
                    clearcoatRoughness={0.04}
                    envMapIntensity={CONFIG.face.dial === "ring" ? 1.85 : 1.0}
                    polygonOffset
                    polygonOffsetFactor={-2}
                  />
                </mesh>
              </>
            )}
            {CONFIG.face.button && (
              <>
                <mesh position={[btnPos[0], btnPos[1], frontFaceZ - 0.014]} rotation={[Math.PI / 2, 0, 0]}>
                  <cylinderGeometry args={[btnRad + 0.018, btnRad + 0.020, 0.030, 52]} />
                  <meshStandardMaterial color={isDark ? "#0d0f12" : "#8c8880"} roughness={0.68} metalness={0.14} />
                </mesh>
                <mesh position={[btnPos[0], btnPos[1], frontFaceZ]} rotation={[Math.PI / 2, 0, 0]}>
                  <latheGeometry args={[btnProfile, 56]} />
                  <meshPhysicalMaterial color={accent} roughness={0.21} metalness={0.28} clearcoat={0.78} clearcoatRoughness={0.10} envMapIntensity={1.55} />
                </mesh>
              </>
            )}
            {cleanContourTex && (
              <>
                <mesh position={[0, 0, frontFaceZ + 0.0014]}>
                  <planeGeometry args={[dim.w - bevelS * 2.2, dim.h - bevelS * 2.2]} />
                  <meshStandardMaterial map={cleanContourTex} transparent alphaTest={0.02} roughness={isMetal ? 0.30 : 0.45} metalness={isMetal ? 0.45 : 0.05} polygonOffset polygonOffsetFactor={-2} />
                </mesh>
                <mesh position={[0, btnPos[1] * 0.82, frontFaceZ - 0.006]} rotation={[Math.PI / 2, 0, 0]}>
                  <cylinderGeometry args={[0.056, 0.060, 0.018, 28]} />
                  <meshStandardMaterial color={isDark ? "#14171c" : "#8a8e96"} roughness={0.38} metalness={0.65} />
                </mesh>
                <mesh position={[0, btnPos[1] * 0.82, frontFaceZ + 0.004]} rotation={[Math.PI / 2, 0, 0]}>
                  <cylinderGeometry args={[0.042, 0.042, 0.014, 28]} />
                  <meshPhysicalMaterial color={accent} roughness={0.18} metalness={0.25} clearcoat={0.9} clearcoatRoughness={0.08} />
                </mesh>
              </>
            )}
          </group>

          {/* 2..N+1. CONFIGURABLE INTERNAL PARTS (front to back) */}
          {CONFIG.parts.map((partKind, idx) => renderPart(partKind, partZs[idx], `part-${idx}-${partKind}`))}

          {/* LAST: REAR SHELL (slides backward along -Z, carrying the optional anchored woven loop) */}
          <group position={[0, 0, backZ]}>
            <mesh position={[0, 0, -frontDepth - 0.004]}>
              <extrudeGeometry
                args={[
                  shellShape,
                  { depth: frontDepth, bevelEnabled: true, bevelThickness: bevelT, bevelSize: bevelS, bevelSegments: 14, curveSegments: shellCurveSegs },
                ]}
              />
              <meshPhysicalMaterial
                color={CONFIG.bodyColor}
                roughness={isMetal ? 0.27 : isDark ? 0.36 : 0.38}
                metalness={isMetal ? (isDark ? 0.68 : 0.54) : 0.0}
                clearcoat={isMetal ? 0.14 : isDark ? 0.26 : 0.20}
                clearcoatRoughness={isMetal ? 0.34 : 0.26}
                bumpMap={grainTex}
                bumpScale={isMetal ? 0 : 0.0038}
                envMapIntensity={isMetal ? (isDark ? 1.65 : 1.52) : 1.32}
              />
            </mesh>
            {loopMap && (
              <>
                <mesh position={[loopAnchorX - 0.015, loopAnchorY, -0.04]} rotation={[0, 0, Math.PI / 2]}>
                  <cylinderGeometry args={[0.068, 0.074, 0.11, 20]} />
                  <meshStandardMaterial color="#cfd3da" roughness={0.24} metalness={0.90} envMapIntensity={1.5} />
                </mesh>
                <mesh position={[0, 0, -0.04]}>
                  <tubeGeometry args={[loopCurve, 48, 0.040, 12, false]} />
                  <meshStandardMaterial map={loopMap} roughness={0.88} metalness={0.02} envMapIntensity={0.75} />
                </mesh>
              </>
            )}
            <mesh position={[0, -dim.h * 0.5 + 0.018, -0.02]}>
              <boxGeometry args={[0.26, 0.042, 0.095]} />
              <meshStandardMaterial color="#181a1f" roughness={0.75} metalness={0.42} />
            </mesh>
          </group>

          {/* PRECISION MACHINED MICRO-SCREWS (front acoustic & rear chassis fasteners floating cleanly along Z) */}
          {showInternals &&
            screwCoords.map(([x, y], si) => (
              <group key={`sc-${si}`}>
                {/* Rear chassis star-head stainless screw */}
                <group position={[x, y, screwsBackZ]} rotation={[Math.PI / 2, 0, 0]}>
                  <mesh position={[0, -0.06, 0]}>
                    <cylinderGeometry args={[0.046, 0.046, 0.028, 18]} />
                    <meshStandardMaterial color="#e2e6ee" metalness={0.97} roughness={0.12} envMapIntensity={1.8} />
                  </mesh>
                  <mesh position={[0, 0.02, 0]}>
                    <cylinderGeometry args={[0.024, 0.022, 0.14, 14]} />
                    <meshStandardMaterial color="#aeb4c0" metalness={0.94} roughness={0.24} envMapIntensity={1.5} />
                  </mesh>
                </group>
                {/* Front internal driver bracket micro-screw */}
                <group position={[x * 0.84, y * 0.84, screwsFrontZ]} rotation={[Math.PI / 2, 0, 0]}>
                  <mesh position={[0, 0.04, 0]}>
                    <cylinderGeometry args={[0.036, 0.036, 0.022, 16]} />
                    <meshStandardMaterial color="#e2e6ee" metalness={0.97} roughness={0.12} envMapIntensity={1.8} />
                  </mesh>
                  <mesh position={[0, -0.02, 0]}>
                    <cylinderGeometry args={[0.018, 0.016, 0.11, 12]} />
                    <meshStandardMaterial color="#aeb4c0" metalness={0.94} roughness={0.24} envMapIntensity={1.5} />
                  </mesh>
                </group>
              </group>
            ))}
        </group>
      </Canvas>

      {/* Subtle deterministic macro studio depth-of-field edge haze */}
      <div
        style={{
          position: "absolute",
          inset: 0,
          pointerEvents: "none",
          opacity: dofStrength,
          background: `radial-gradient(ellipse 56% 56% at 54% 50%, rgba(246,246,246,0) 58%, rgba(246,246,246,0.52) 100%)`,
        }}
      />

      {/* Lower-left wide mono fact label */}
      {labelOpacity > 0.01 && (
        <div
          style={{
            position: "absolute",
            left: isPortrait ? "8%" : "5.2%",
            bottom: isPortrait ? "9%" : "4.5%",
            textAlign: "left",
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
              letterSpacing: "0.10em",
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
              fontWeight: 400,
              letterSpacing: "0.11em",
              color: "#60646C",
              marginTop: shortSide * 0.009,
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
