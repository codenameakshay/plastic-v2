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
    cellSpec: "3.85V 1480MAH 5.7WH",
    accent: "#E09F1F", // Saffron
    studioBg: "#F6F6F6",
    body: "tall" as "tall" | "square" | "round",
    glbModel: "", // Plastic sandbox lacks Three.js GLTFLoader; use `body` & `dims`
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
  const portraitDist = isPortrait ? 1.52 : 1.0;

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

  // Flush slim speaker slot band texture
  const makeSpeakerBandTexture = (bodyHex: string) => {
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
        const dPill = Math.hypot(ax, py) - 0.88;
        const i = (y * w + x) * 4;
        if (dPill > 0.06) {
          data[i + 3] = 0;
          continue;
        }
        const alpha = clamp01((0.04 - dPill) / 0.08);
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

  // Flush round OLED screen texture
  const makeRoundScreenTexture = (accentHex: string, t: number) => {
    const s = 128;
    const [ar, ag, ab] = hexRgb(accentHex);
    const data = new Uint8Array(s * s * 4);
    const barHeights = [-2, -1, 0, 1, 2].map((bi) => 0.10 + 0.22 * (0.5 + 0.5 * Math.sin(t * 7.5 + bi * 1.35)));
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
        let r = 13;
        let g = 15;
        let b = 19;
        if (rad > 0.89) {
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
        data[i] = r;
        data[i + 1] = g;
        data[i + 2] = b;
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

  // Procedural printed label DataTexture for the lithium battery cell (uses CONFIG.productName & CONFIG.cellSpec)
  const makeCellLabelTexture = (title: string, spec: string, accentHex: string) => {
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
    drawText("LI-ION CELL", 232, 206, 3, 165, 170, 180);
    const specScale = Math.max(3, Math.min(4, Math.floor(340 / (Math.max(8, spec.length) * 6))));
    drawText(spec, 232, 252, specScale, 234, 236, 242);
    drawText("+  3.85V  -", 232, 340, 4, ar, ag, ab);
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

  const grainTex = makeGrainTexture();
  const speakerTex = makeSpeakerBandTexture(CONFIG.bodyColor);
  const screenTex = makeRoundScreenTexture(accent, time);
  const loopMap = makeWovenLoopTextures(CONFIG.loopColor, accent);
  const cellLabelTex = makeCellLabelTexture(CONFIG.productName, CONFIG.cellSpec, accent);
  const pcbTex = makePcbTexture();
  const isDark = new Color(CONFIG.bodyColor).getHSL({ h: 0, s: 0, l: 0 }).l < 0.38;

  // Phase 1 (0..1.48s): single unit tumbles weightless into diagonal axis alignment and pushes in
  // Phase 2 (1.48..4.44s): dramatic 8-layer axial explosion along local Z, slow macro orbit, crisp snap shut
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
    camLook = [0, 0, 0.06 * preOpen];
    objRot = [-0.26 * e - 0.12 * preOpen, -0.65 * (1 - e) + 0.58 * e, -0.44 * (1 - e) - 0.24 * e];
    fov = 31;
    dofStrength = 0.22 * preOpen;
  } else {
    const u = clamp01((time - CONFIG.explodeStart) / (CONFIG.duration - CONFIG.explodeStart));
    const openE = easeOutQuint(clamp01((time - CONFIG.explodeStart) / 0.85));
    const closeE = easeInOutCubic(clamp01((time - CONFIG.closeStart) / (CONFIG.duration - CONFIG.closeStart)));
    explode = (0.20 + 0.84 * openE) * (1 - closeE);

    const orbit = easeOutCubic(u);
    // Angled 3/4 macro vantage framing ALL 8 evenly spaced layers cleanly across upper/right stage
    // while leaving lower-left clean white for COPPER COIL / 32-BIT CAPTURE
    camPos = [
      (-3.45 + 0.52 * orbit - 0.65 * closeE) * portraitDist,
      (1.18 - 0.26 * orbit) * portraitDist,
      (4.75 - 0.25 * openE + 0.18 * orbit + 0.90 * closeE) * portraitDist,
    ];
    camLook = [isPortrait ? 0 : -0.32 * (1 - closeE), -0.17, 0.14 * explode];
    objRot = [-0.22 + 0.08 * orbit, 0.72 - 0.28 * orbit - 0.42 * closeE, -0.26 + 0.10 * orbit];
    fov = 29;
    dofStrength = 0.34 * (1 - closeE);
  }

  // Evenly spaced 8-layer axial explosion along local Z (gap ~0.62 per stage, zero collision!)
  const frontZ = explode * 2.50;
  const gasketZ = Math.max(0, explode - 0.12) * 1.72;
  const coilZ = Math.max(0, explode - 0.12) * 1.10;
  const magnetZ = Math.max(0, explode - 0.10) * 0.50;
  const pcbZ = -explode * 0.12;
  const cellZ = -explode * 0.82;
  const frameZ = -explode * 1.44;
  const backZ = -explode * 2.08;
  const screwsFrontZ = Math.max(0, explode - 0.12) * 1.42;
  const screwsBackZ = -explode * 1.76;

  const showInternals = explode > 0.02;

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
                  { depth: frontDepth, bevelEnabled: true, bevelThickness: bevelT, bevelSize: bevelS, bevelSegments: 14, curveSegments: 32 },
                ]}
              />
              <meshPhysicalMaterial
                color={CONFIG.bodyColor}
                roughness={isDark ? 0.36 : 0.38}
                metalness={0.0}
                clearcoat={isDark ? 0.26 : 0.20}
                clearcoatRoughness={0.26}
                bumpMap={grainTex}
                bumpScale={0.0038}
                envMapIntensity={1.32}
              />
            </mesh>
            <mesh position={[0, spkY, frontFaceZ + 0.0014]}>
              <planeGeometry args={[spkW, 0.095]} />
              <meshStandardMaterial map={speakerTex} transparent alphaTest={0.02} roughness={0.44} metalness={0.08} polygonOffset polygonOffsetFactor={-2} />
            </mesh>
            <mesh position={[0, scrY, frontFaceZ - 0.009]} rotation={[Math.PI / 2, 0, 0]}>
              <cylinderGeometry args={[scrRad + 0.011, scrRad + 0.013, 0.022, 44]} />
              <meshStandardMaterial color={isDark ? "#1a1d22" : "#9c9890"} roughness={0.34} metalness={0.55} />
            </mesh>
            <mesh position={[0, scrY, frontFaceZ + 0.0024]}>
              <circleGeometry args={[scrRad, 44]} />
              <meshPhysicalMaterial map={screenTex} roughness={0.07} clearcoat={1.0} clearcoatRoughness={0.04} polygonOffset polygonOffsetFactor={-2} />
            </mesh>
            <mesh position={[btnPos[0], btnPos[1], frontFaceZ - 0.014]} rotation={[Math.PI / 2, 0, 0]}>
              <cylinderGeometry args={[btnRad + 0.018, btnRad + 0.020, 0.030, 52]} />
              <meshStandardMaterial color={isDark ? "#0d0f12" : "#8c8880"} roughness={0.68} metalness={0.14} />
            </mesh>
            <mesh position={[btnPos[0], btnPos[1], frontFaceZ]} rotation={[Math.PI / 2, 0, 0]}>
              <latheGeometry args={[btnProfile, 56]} />
              <meshPhysicalMaterial color={accent} roughness={0.21} metalness={0.28} clearcoat={0.78} clearcoatRoughness={0.10} envMapIntensity={1.55} />
            </mesh>
          </group>

          {/* 2. ACOUSTIC SILICONE GASKET & DIAPHRAGM SURROUND (seated seamlessly together, zero gap) */}
          <group position={[0, 0, gasketZ]} rotation={[Math.PI / 2, 0, 0]} visible={showInternals}>
            <mesh>
              <latheGeometry args={[gasketProfile, 64]} />
              <meshPhysicalMaterial color="#1f2228" roughness={0.62} metalness={0.08} clearcoat={0.22} clearcoatRoughness={0.35} envMapIntensity={1.1} />
            </mesh>
            {/* Central acoustic dome cap seated snugly inside gasket inner lip */}
            <mesh position={[0, -0.055, 0]}>
              <sphereGeometry args={[0.37, 44, 22, 0, Math.PI * 2, 0, Math.PI * 0.44]} />
              <meshPhysicalMaterial color="#2a2d35" roughness={0.38} metalness={0.25} clearcoat={0.45} clearcoatRoughness={0.18} envMapIntensity={1.3} />
            </mesh>
            {/* Brushed chrome retaining bezel ring cleanly seated on front shoulder */}
            <mesh position={[0, 0.074, 0]} rotation={[Math.PI / 2, 0, 0]}>
              <torusGeometry args={[0.50, 0.022, 18, 64]} />
              <meshStandardMaterial color="#e2e6ee" metalness={0.96} roughness={0.12} envMapIntensity={1.7} />
            </mesh>
          </group>

          {/* 3. FINE-WOUND COPPER VOICE COIL (14 individual clean torus wire rings + hollow machined flanges) */}
          <group position={[0, 0, coilZ]} rotation={[Math.PI / 2, 0, 0]} visible={showInternals}>
            {/* Inner hollow anodized aluminum bobbin sleeve */}
            <mesh>
              <cylinderGeometry args={[0.45, 0.45, 0.34, 56, 1, true]} />
              <meshStandardMaterial color="#1b1e24" metalness={0.86} roughness={0.26} envMapIntensity={1.4} />
            </mesh>
            <mesh>
              <cylinderGeometry args={[0.36, 0.36, 0.34, 48, 1, true]} />
              <meshStandardMaterial color="#121419" metalness={0.82} roughness={0.34} />
            </mesh>
            {/* Clean front & rear hollow machined coil end-flanges */}
            <mesh position={[0, 0.168, 0]}>
              <latheGeometry args={[coilFlangeProfile, 64]} />
              <meshStandardMaterial color="#cfd4de" metalness={0.95} roughness={0.14} envMapIntensity={1.75} />
            </mesh>
            <mesh position={[0, -0.168, 0]}>
              <latheGeometry args={[coilFlangeProfile, 64]} />
              <meshStandardMaterial color="#23262e" metalness={0.88} roughness={0.24} envMapIntensity={1.45} />
            </mesh>
            {/* 14 fine concentric copper winding rings with clean edges & zero overlap */}
            {coilTurns.map((ty, idx) => (
              <mesh key={idx} position={[0, ty, 0]} rotation={[Math.PI / 2, 0, 0]}>
                <torusGeometry args={[0.505, 0.0115, 12, 72]} />
                <meshStandardMaterial color="#e6893b" metalness={0.95} roughness={0.15} envMapIntensity={1.85} />
              </mesh>
            ))}
          </group>

          {/* 4. NEODYMIUM MAGNET RING & MACHINED POLE YOKE */}
          <group position={[0, 0, magnetZ]} rotation={[Math.PI / 2, 0, 0]} visible={showInternals}>
            {/* Dark gunmetal yoke cup */}
            <mesh>
              <latheGeometry args={[yokeProfile, 64]} />
              <meshPhysicalMaterial color="#1b1e25" metalness={0.90} roughness={0.20} clearcoat={0.55} clearcoatRoughness={0.14} envMapIntensity={1.65} />
            </mesh>
            {/* Gleaming nickel-plated neodymium magnet ring seated cleanly inside yoke */}
            <mesh position={[0, 0.02, 0]}>
              <cylinderGeometry args={[0.455, 0.455, 0.11, 56]} />
              <meshStandardMaterial color="#dce2ec" metalness={0.98} roughness={0.09} envMapIntensity={1.9} />
            </mesh>
            {/* Central dark chamfered pole piece */}
            <mesh position={[0, 0.085, 0]}>
              <cylinderGeometry args={[0.20, 0.22, 0.10, 48]} />
              <meshStandardMaterial color="#2c303a" metalness={0.92} roughness={0.18} envMapIntensity={1.6} />
            </mesh>
          </group>

          {/* 5. DETAILED LOGIC PCB BOARD (traces, QFN DSP chip, brushed RF shield, gold MEMS mics, SMDs) */}
          <group position={[0, 0, pcbZ]} visible={showInternals}>
            <mesh>
              <extrudeGeometry
                args={[pcbShape, { depth: 0.048, bevelEnabled: true, bevelThickness: 0.008, bevelSize: 0.008, bevelSegments: 2, curveSegments: 24 }]}
              />
              <meshStandardMaterial map={pcbTex} roughness={0.52} metalness={0.20} />
            </mesh>
            {/* Main matte-black QFN DSP silicon package */}
            <mesh position={[0, 0.02, 0.076]}>
              <boxGeometry args={[0.36, 0.36, 0.048]} />
              <meshStandardMaterial color="#101216" roughness={0.34} metalness={0.35} />
            </mesh>
            {/* Laser-etched accent pin-1 indicator dot on DSP */}
            <mesh position={[-0.12, 0.14, 0.102]}>
              <circleGeometry args={[0.022, 16]} />
              <meshBasicMaterial color={accent} toneMapped={false} />
            </mesh>
            {/* Brushed nickel RF / DAC shield can */}
            <mesh position={[0, -0.44, 0.084]}>
              <boxGeometry args={[0.46, 0.24, 0.064]} />
              <meshStandardMaterial color="#cfd5df" metalness={0.94} roughness={0.18} envMapIntensity={1.65} />
            </mesh>
            {/* Dual gold-plated MEMS microphone cans at upper corners */}
            <mesh position={[-0.24, 0.56, 0.074]}>
              <boxGeometry args={[0.16, 0.12, 0.044]} />
              <meshStandardMaterial color="#e0b550" metalness={0.95} roughness={0.16} envMapIntensity={1.7} />
            </mesh>
            <mesh position={[0.24, 0.56, 0.074]}>
              <boxGeometry args={[0.16, 0.12, 0.044]} />
              <meshStandardMaterial color="#e0b550" metalness={0.95} roughness={0.16} envMapIntensity={1.7} />
            </mesh>
            {/* Gold contact ring around central acoustic via */}
            <mesh position={[0, 0.02, 0.060]}>
              <ringGeometry args={[0.26, 0.30, 36]} />
              <meshStandardMaterial color="#e2b858" metalness={0.96} roughness={0.15} />
            </mesh>
            {/* Instanced ceramic/gold SMD array */}
            <instancedMesh args={[undefined, undefined, smd.count]}>
              <instancedBufferAttribute attach="instanceMatrix" args={[smd.matrices, 16]} />
              <boxGeometry args={[1, 1, 1]} />
              <meshStandardMaterial color="#d9b258" metalness={0.92} roughness={0.20} />
            </instancedMesh>
          </group>

          {/* 6. LITHIUM POUCH CELL WITH PRINTED CONFIG LABEL & KAPTON TAB */}
          <group position={[0, 0, cellZ]} visible={showInternals}>
            <mesh>
              <extrudeGeometry
                args={[cellShape, { depth: 0.12, bevelEnabled: true, bevelThickness: 0.020, bevelSize: 0.020, bevelSegments: 4, curveSegments: 20 }]}
              />
              <meshStandardMaterial color="#cfd4dd" metalness={0.88} roughness={0.22} envMapIntensity={1.55} />
            </mesh>
            {/* Printed industrial battery label from CONFIG.productName & CONFIG.cellSpec */}
            <mesh position={[0, -0.02, 0.143]}>
              <planeGeometry args={[cellW * 0.88, cellH * 0.84]} />
              <meshStandardMaterial map={cellLabelTex} roughness={0.44} metalness={0.18} polygonOffset polygonOffsetFactor={-2} />
            </mesh>
            {/* Amber Kapton insulation tape strip at top terminal edge */}
            <mesh position={[0, cellH * 0.44, 0.135]}>
              <boxGeometry args={[cellW * 0.78, 0.11, 0.024]} />
              <meshPhysicalMaterial color="#c97d1a" roughness={0.22} metalness={0.12} clearcoat={0.85} clearcoatRoughness={0.12} />
            </mesh>
          </group>

          {/* 7. CNC MACHINED ANODIZED ALUMINUM MID-FRAME (hollowed structural chassis + woven loop) */}
          <group position={[0, 0, frameZ]} visible={showInternals}>
            <mesh>
              <extrudeGeometry
                args={[frameShape, { depth: 0.095, bevelEnabled: true, bevelThickness: 0.014, bevelSize: 0.014, bevelSegments: 4, curveSegments: 28 }]}
              />
              <meshStandardMaterial color="#c6cbd5" metalness={0.88} roughness={0.24} envMapIntensity={1.65} />
            </mesh>
          </group>

          {/* 8. REAR SHELL (slides backward along -Z, carrying the anchored woven loop) */}
          <group position={[0, 0, backZ]}>
            <mesh position={[0, 0, -frontDepth - 0.004]}>
              <extrudeGeometry
                args={[
                  shellShape,
                  { depth: frontDepth, bevelEnabled: true, bevelThickness: bevelT, bevelSize: bevelS, bevelSegments: 14, curveSegments: 32 },
                ]}
              />
              <meshPhysicalMaterial
                color={CONFIG.bodyColor}
                roughness={isDark ? 0.36 : 0.38}
                metalness={0.0}
                clearcoat={isDark ? 0.26 : 0.20}
                clearcoatRoughness={0.26}
                bumpMap={grainTex}
                bumpScale={0.0038}
                envMapIntensity={1.32}
              />
            </mesh>
            {/* Anchored brushed-steel lanyard eyelet + woven loop */}
            <mesh position={[loopAnchorX - 0.015, loopAnchorY, -0.04]} rotation={[0, 0, Math.PI / 2]}>
              <cylinderGeometry args={[0.068, 0.074, 0.11, 20]} />
              <meshStandardMaterial color="#cfd3da" roughness={0.24} metalness={0.90} envMapIntensity={1.5} />
            </mesh>
            <mesh position={[0, 0, -0.04]}>
              <tubeGeometry args={[loopCurve, 48, 0.040, 12, false]} />
              <meshStandardMaterial map={loopMap} roughness={0.88} metalness={0.02} envMapIntensity={0.75} />
            </mesh>
            <mesh position={[0, -dim.h * 0.5 + 0.018, -0.02]}>
              <boxGeometry args={[0.26, 0.042, 0.095]} />
              <meshStandardMaterial color="#181a1f" roughness={0.75} metalness={0.42} />
            </mesh>
          </group>

          {/* PRECISION MACHINED MICRO-SCREWS (front acoustic & rear chassis fasteners floating cleanly along Z) */}
          {showInternals &&
            screwCoords.map(([x, y], si) => (
              <group key={`sc-${si}`}>
                {/* Rear chassis Torx stainless screw */}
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
