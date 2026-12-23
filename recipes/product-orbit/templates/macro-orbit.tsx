// Product Orbit — Scene 1: Macro Silhouette, Concave Accent Button, Hero Profile & Weightless Spin
// Target: 1920x1080 (adapts to 1080x1920), 50 fps, 4.08 s (204 frames)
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
    productName: "PEBBLE ONE",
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
    // Slot for a user GLB model path; Plastic's sandboxed code runtime does not yet expose Three.js GLTFLoader.
    // Until native GLB loading lands in Plastic, switch `body`, `loop`, `surface`, `face`, and `dims`.
    glbModel: "",
    bodyColor: "#F5F2EA", // Warm architectural Bone
    loopColor: "#D6CFC0", // Woven stone cord base
    accentOverride: "", // leave empty to inherit CONFIG.accent
    dims: {
      tall: { w: 1.72, h: 2.30, d: 0.54, radii: [0.58, 0.34, 0.58, 0.38] as [number, number, number, number] },
      square: { w: 2.02, h: 2.02, d: 0.54, radii: [0.62, 0.36, 0.62, 0.40] as [number, number, number, number] },
      round: { w: 2.12, h: 2.12, d: 0.54, radii: [1.05, 1.05, 1.05, 1.05] as [number, number, number, number] },
    },
    cuts: [0.0, 1.12, 1.88, 2.96, 4.08],
  };

  const accent = CONFIG.accentOverride || CONFIG.accent;
  const isPortrait = height > width;
  const portraitDist = isPortrait ? 1.48 : 1.0;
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

  // High-contrast sculpted cyclorama studio HDR softbox environment map (128x64)
  // Bright overhead softbox + razor rim strip + deep dark negative-fill studio flags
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
    val += 7.4 * smoothRect(az, el, -1.55, 0.18, 0.36, 1.38, 0.22); // Key overhead softbox
    val += 12.8 * smoothRect(az, el, -2.58, -2.06, -0.28, 1.18, 0.11); // Thin bright rim strip
    val += 5.2 * smoothRect(az, el, 1.88, 2.34, 0.12, 1.08, 0.12); // Secondary grazing rim
    const negRight = smoothRect(az, el, 0.62, 2.02, -0.96, 0.62, 0.22); // Deep negative-fill flag
    const negBottom = smoothRect(az, el, -1.45, 1.75, -1.48, -0.14, 0.24); // Lower shadow flag
    val = val * (1 - 0.95 * negRight) * (1 - 0.80 * negBottom);
    const tint = c === 0 ? 1.0 : c === 1 ? 0.998 : 0.992;
    return Math.max(0.015, val * tint);
  });

  // Deterministic fine bead-blasted polymer micro-grain bump texture (256x256 tileable)
  const makeGrainTexture = () => {
    const s = 256;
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
        const v =
          raw[y0 + x] * 0.44 +
          (raw[y0 + xm] + raw[y0 + xp] + raw[ym + x] + raw[yp + x]) * 0.11 +
          (raw[ym + xm] + raw[ym + xp] + raw[yp + xm] + raw[yp + xp]) * 0.03;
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
    const w = 512;
    const h = 128;
    const [br, bg, bb] = hexRgb(bodyHex);
    const dark = new Color(bodyHex).getHSL({ h: 0, s: 0, l: 0 }).l < 0.38;
    const data = new Uint8Array(w * h * 4);
    const numSlots = 11;
    for (let y = 0; y < h; y++) {
      const ny = (y + 0.5) / h; // 0..1
      const py = (ny - 0.5) * 2; // -1..1
      for (let x = 0; x < w; x++) {
        const nx = (x + 0.5) / w;
        const px = (nx - 0.5) * 2; // -1..1
        // Pill SDF (aspect 4:1)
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
        // Subtle machined groove shading (crisp satin channel on both light and dark bodies)
        const rimShade = dark ? 1.55 + 0.24 * py : 0.78 + 0.12 * py;
        let r = Math.min(255, Math.round(br * rimShade));
        let g = Math.min(255, Math.round(bg * rimShade));
        let b = Math.min(255, Math.round(bb * rimShade));

        // 11 precision recessed dark acoustic slots inside the pill channel
        const slotArea = (nx - 0.10) / 0.80;
        if (slotArea >= 0 && slotArea <= 1) {
          const cell = slotArea * numSlots;
          const frac = (cell - Math.floor(cell) - 0.5) * 2; // -1..1
          const slotHalfW = 0.26;
          const slotHalfH = 0.52;
          const dx = Math.max(0, Math.abs(frac) - slotHalfW);
          const dy = Math.max(0, Math.abs(py) - slotHalfH);
          const dSlot = Math.hypot(dx, dy) - 0.12;
          const slotMask = clamp01((0.05 - dSlot) / 0.10);
          if (slotMask > 0) {
            const sr = dark ? 6 : 16;
            const sg = dark ? 7 : 18;
            const sb = dark ? 9 : 21;
            r = Math.round(r * (1 - slotMask) + sr * slotMask);
            g = Math.round(g * (1 - slotMask) + sg * slotMask);
            b = Math.round(b * (1 - slotMask) + sb * slotMask);
          }
        }
        data[i] = Math.max(0, Math.min(255, r));
        data[i + 1] = Math.max(0, Math.min(255, g));
        data[i + 2] = Math.max(0, Math.min(255, b));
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

  // Flush small round dial texture: "audio" (OLED REC + EQ), "sun" (sunrise horizon), or "ring" (camera lens/aperture)
  const makeRoundScreenTexture = (accentHex: string, t: number, dialStyle: "audio" | "sun" | "ring") => {
    const s = 256;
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
        const edgeA = clamp01((1.0 - rad) / 0.03);
        let r = dialStyle === "sun" ? 16 : 13;
        let g = dialStyle === "sun" ? 18 : 15;
        let b = dialStyle === "sun" ? 22 : 19;
        if (dialStyle === "sun") {
          if (rad > 0.89) {
            const ring = clamp01((rad - 0.89) / 0.03);
            const sheen = 72 + 34 * (0.5 + 0.5 * (ny * 0.7 - nx * 0.7));
            r = Math.round(r * (1 - ring) + sheen * ring);
            g = Math.round(g * (1 - ring) + (sheen + 2) * ring);
            b = Math.round(b * (1 - ring) + (sheen + 6) * ring);
          } else {
            const ringDist = Math.abs(rad - 0.74);
            if (ringDist < 0.030) {
              const ang = Math.atan2(nx, ny);
              const sweep = ((ang + Math.PI * 2) % (Math.PI * 2)) / (Math.PI * 2);
              const active = sweep < 0.68;
              const m = clamp01((0.030 - ringDist) / 0.016) * (active ? 0.78 : 0.16);
              const wr = Math.round(ar * (1 - sweep) + 242 * sweep);
              const wg = Math.round(ag * (1 - sweep) + 193 * sweep);
              const wb = Math.round(ab * (1 - sweep) + 78 * sweep);
              r = Math.round(r * (1 - m) + (active ? wr : 140) * m);
              g = Math.round(g * (1 - m) + (active ? wg : 146) * m);
              b = Math.round(b * (1 - m) + (active ? wb : 158) * m);
            }
            const sunY = -0.06 + 0.05 * pulse;
            const dSun = Math.hypot(nx, ny - sunY);
            if (ny >= -0.12 && dSun < 0.44) {
              const glow = Math.pow(clamp01((0.44 - dSun) / 0.44), 1.6);
              const core = clamp01((0.23 - dSun) / 0.05);
              const gr = Math.round(ar * 0.45 + 242 * 0.55);
              const gg = Math.round(ag * 0.35 + 198 * 0.65);
              const gb = Math.round(ab * 0.25 + 108 * 0.75);
              r = Math.min(255, Math.round(r + gr * glow * 0.85 + 255 * core * 0.55));
              g = Math.min(255, Math.round(g + gg * glow * 0.82 + 236 * core * 0.50));
              b = Math.min(255, Math.round(b + gb * glow * 0.75 + 175 * core * 0.42));
            }
            if (Math.abs(ny + 0.14) < 0.024 && Math.abs(nx) < 0.54) {
              const m = clamp01((0.024 - Math.abs(ny + 0.14)) / 0.012);
              r = Math.round(r * (1 - m) + 240 * m);
              g = Math.round(g * (1 - m) + 232 * m);
              b = Math.round(b * (1 - m) + 216 * m);
            }
          }
        } else if (dialStyle === "ring") {
          // Multi-ring precision optical camera lens / aperture ring
          if (rad > 0.86) {
            const groove = 0.5 + 0.5 * Math.sin(rad * 140);
            const sheen = 52 + 34 * (0.5 + 0.5 * (ny * 0.7 - nx * 0.7)) + 10 * groove;
            r = Math.round(sheen);
            g = Math.round(sheen + 2);
            b = Math.round(sheen + 6);
            // Crisp accent index pip at 12 o'clock on outer bezel
            const dPip = Math.hypot(nx, ny - 0.93);
            if (dPip < 0.052) {
              const pm = clamp01((0.048 - dPip) / 0.018);
              r = Math.round(r * (1 - pm) + ar * pm);
              g = Math.round(g * (1 - pm) + ag * pm);
              b = Math.round(b * (1 - pm) + ab * pm);
            }
          } else if (rad > 0.68) {
            // Stepped dark anodized inner lens ring with machined chamfer highlight
            const step = 24 + 14 * Math.pow(0.5 + 0.5 * Math.sin((rad - 0.68) * 65), 2);
            r = Math.round(step);
            g = Math.round(step + 2);
            b = Math.round(step + 5);
            const edgeHi = clamp01((0.020 - Math.abs(rad - 0.70)) / 0.012);
            r = Math.min(255, Math.round(r + 88 * edgeHi));
            g = Math.min(255, Math.round(g + 92 * edgeHi));
            b = Math.min(255, Math.round(b + 102 * edgeHi));
          } else {
            // Deep optical glass cavity with multi-coated emerald/cobalt AR glint & 6-blade iris
            const ang = Math.atan2(ny, nx);
            const hexDist = rad * Math.cos(((ang + Math.PI * 2 + 0.25) % (Math.PI / 3)) - Math.PI / 6);
            const inAperture = hexDist < 0.26;
            r = inAperture ? 6 : 14;
            g = inAperture ? 9 : 20;
            b = inAperture ? 14 : 28;
            // Subtle iris blade edge highlight
            const irisRim = clamp01((0.018 - Math.abs(hexDist - 0.26)) / 0.010);
            r = Math.round(r + 58 * irisRim);
            g = Math.round(g + 64 * irisRim);
            b = Math.round(b + 74 * irisRim);
            // Curved cyan/teal anti-reflective optical coating crescent (upper-left)
            const dGlint = Math.hypot(nx + 0.24, ny - 0.26);
            if (dGlint < 0.30 && rad < 0.64) {
              const gm = Math.pow(clamp01((0.30 - dGlint) / 0.30), 2.1) * 0.75;
              r = Math.min(255, Math.round(r + 75 * gm));
              g = Math.min(255, Math.round(g + 165 * gm));
              b = Math.min(255, Math.round(b + 215 * gm));
            }
            // Secondary small warm reflection dot (lower-right)
            const dGlint2 = Math.hypot(nx - 0.22, ny + 0.22);
            if (dGlint2 < 0.14) {
              const g2 = Math.pow(clamp01((0.14 - dGlint2) / 0.14), 2.0) * 0.65;
              r = Math.min(255, Math.round(r + 220 * g2));
              g = Math.min(255, Math.round(g + 195 * g2));
              b = Math.min(255, Math.round(b + 245 * g2));
            }
          }
        } else if (rad > 0.89) {
          const ring = clamp01((rad - 0.89) / 0.03);
          const sheen = 58 + 34 * (0.5 + 0.5 * (ny * 0.7 - nx * 0.7));
          r = Math.round(r * (1 - ring) + sheen * ring);
          g = Math.round(g * (1 - ring) + (sheen + 2) * ring);
          b = Math.round(b * (1 - ring) + (sheen + 6) * ring);
        } else {
          // Subtle inner dial ring
          const ringDist = Math.abs(rad - 0.75);
          if (ringDist < 0.028) {
            const ang = Math.atan2(nx, ny); // 0 at top, clockwise
            const arcSweep = ((ang + Math.PI * 2) % (Math.PI * 2)) / (Math.PI * 2);
            const active = arcSweep < 0.62;
            const m = clamp01((0.028 - ringDist) / 0.016) * (active ? 0.55 : 0.16);
            r = Math.round(r * (1 - m) + (active ? ar : 140) * m);
            g = Math.round(g * (1 - m) + (active ? ag : 148) * m);
            b = Math.round(b * (1 - m) + (active ? ab : 160) * m);
          }
          // Glowing REC accent dot at upper center (y = +0.44)
          const dRec = Math.hypot(nx, ny - 0.42);
          if (dRec < 0.11) {
            const m = clamp01((0.095 - dRec) / 0.025);
            r = Math.round(r * (1 - m) + ar * m);
            g = Math.round(g * (1 - m) + ag * m);
            b = Math.round(b * (1 - m) + ab * m);
          }
          // 5 crisp minimal white equalizer bars across center
          for (let bi = 0; bi < 5; bi++) {
            const bx = (bi - 2) * 0.175;
            const bh = barHeights[bi];
            const dx = Math.abs(nx - bx);
            const dy = Math.abs(ny + 0.10);
            if (dx < 0.044 && dy < bh + 0.02) {
              const mx = clamp01((0.038 - dx) / 0.012);
              const my = clamp01((bh - dy) / 0.016);
              const m = mx * my;
              r = Math.round(r * (1 - m) + 240 * m);
              g = Math.round(g * (1 - m) + 243 * m);
              b = Math.round(b * (1 - m) + 248 * m);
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

  // Subtle precision inset hairline contour when all face features (slot, dial, button) are off
  const makeCleanContourTexture = (bodyHex: string, bodyType: "tall" | "square" | "round") => {
    const s = 256;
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
        const lineA = clamp01((0.022 - Math.abs(d)) / 0.014);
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
    tex.minFilter = LinearMipmapLinearFilter;
    tex.magFilter = LinearFilter;
    tex.generateMipmaps = true;
    tex.needsUpdate = true;
    return tex;
  };

  // Woven braided fabric cord texture (color + bump) for side loop
  const makeWovenLoopTextures = (baseHex: string, accentHex: string) => {
    const s = 128;
    const [br, bg, bb] = hexRgb(baseHex);
    const [ar, ag, ab] = hexRgb(accentHex);
    const colData = new Uint8Array(s * s * 4);
    const bumpData = new Uint8Array(s * s * 4);
    for (let y = 0; y < s; y++) {
      for (let x = 0; x < s; x++) {
        const u = (x / s) * 18;
        const v = (y / s) * 10;
        const diag1 = Math.sin((u + v) * Math.PI);
        const diag2 = Math.sin((u - v) * Math.PI);
        const strand = Math.max(diag1, diag2);
        const weave = 0.5 + 0.5 * strand;
        const fleck = Math.sin((u * 0.5 + v * 0.5) * Math.PI) > 0.72 && diag1 > 0.35 ? 0.48 : 0;
        const shade = 0.74 + 0.32 * weave;
        const r = Math.min(255, Math.round((br * (1 - fleck) + ar * fleck) * shade));
        const g = Math.min(255, Math.round((bg * (1 - fleck) + ag * fleck) * shade));
        const b = Math.min(255, Math.round((bb * (1 - fleck) + ab * fleck) * shade));
        const i = (y * s + x) * 4;
        colData[i] = r;
        colData[i + 1] = g;
        colData[i + 2] = b;
        colData[i + 3] = 255;
        const bv = Math.round(clamp01(weave) * 255);
        bumpData[i] = bv;
        bumpData[i + 1] = bv;
        bumpData[i + 2] = bv;
        bumpData[i + 3] = 255;
      }
    }
    const mapTex = new DataTexture(colData, s, s, RGBAFormat);
    mapTex.colorSpace = SRGBColorSpace;
    mapTex.wrapS = RepeatWrapping;
    mapTex.wrapT = RepeatWrapping;
    mapTex.repeat.set(5, 2);
    mapTex.minFilter = LinearMipmapLinearFilter;
    mapTex.magFilter = LinearFilter;
    mapTex.generateMipmaps = true;
    mapTex.needsUpdate = true;

    const bumpTex = new DataTexture(bumpData, s, s, RGBAFormat);
    bumpTex.wrapS = RepeatWrapping;
    bumpTex.wrapT = RepeatWrapping;
    bumpTex.repeat.set(5, 2);
    bumpTex.minFilter = LinearMipmapLinearFilter;
    bumpTex.magFilter = LinearFilter;
    bumpTex.generateMipmaps = true;
    bumpTex.needsUpdate = true;
    return { mapTex, bumpTex };
  };

  // Soft radial studio contact shadow decal
  const shSize = 64;
  const shadowData = Uint8Array.from({ length: shSize * shSize * 4 }, (_, idx) => {
    const c = idx % 4;
    const p = idx >> 2;
    const x = (((p % shSize) + 0.5) / shSize) * 2 - 1;
    const y = ((Math.floor(p / shSize) + 0.5) / shSize) * 2 - 1;
    const r = Math.min(1, Math.hypot(x, y));
    if (c === 3) return Math.round(138 * Math.pow(1 - r * r, 2.3));
    return c === 0 ? 96 : c === 1 ? 98 : 106;
  });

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

  // Low-profile sculpted concave record button Lathe profile (seated deep inside body, zero float)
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
  const frontFaceZ = halfD; // Exact plateau Z: 0.004 + (halfD - bevelT - 0.004) + bevelT = halfD
  const insetRadii = dim.radii.map((r) => Math.max(0.06, r - bevelS)) as [number, number, number, number];
  const shellShape = makePebbleShape(dim.w - bevelS * 2, dim.h - bevelS * 2, insetRadii);
  const seamShape = makePebbleShape(dim.w - 0.024, dim.h - 0.024, dim.radii.map((r) => Math.max(0.05, r - 0.012)) as [number, number, number, number]);

  // Unified face architecture strictly inside the flat front plateau across tall, square, and round
  const spkY = bt === "tall" ? 0.76 : bt === "square" ? 0.64 : 0.62;
  const spkW = bt === "tall" ? 0.72 : bt === "square" ? 0.78 : 0.68;
  const scrY = bt === "tall" ? 0.32 : bt === "square" ? 0.25 : 0.24;
  const scrRad = bt === "tall" ? 0.195 : bt === "square" ? 0.19 : 0.175;
  const btnPos: [number, number] = bt === "tall" ? [0, -0.42] : bt === "square" ? [0, -0.35] : [0, -0.34];
  const btnRad = bt === "tall" ? 0.39 : bt === "square" ? 0.37 : 0.36;
  const btnProfile = makeButtonProfile(btnRad);

  // Side woven loop anchor (strictly embedded into the upper-right wall so zero gap from any angle)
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
  const speakerTex = CONFIG.face.slot !== "none" ? makeSpeakerBandTexture(CONFIG.bodyColor, CONFIG.face.slot) : undefined;
  const screenTex = CONFIG.face.dial !== "none" ? makeRoundScreenTexture(accent, time, CONFIG.face.dial) : undefined;
  const cleanContourTex = isCleanFront ? makeCleanContourTexture(CONFIG.bodyColor, bt) : undefined;
  const { mapTex: loopMap, bumpTex: loopBump } = makeWovenLoopTextures(CONFIG.loopColor, accent);
  const isDark = new Color(CONFIG.bodyColor).getHSL({ h: 0, s: 0, l: 0 }).l < 0.38;
  const shellCurveSegs = bt === "round" ? 72 : 48;
  const seamCurveSegs = bt === "round" ? 72 : 32;
  const shot2Target: [number, number] = CONFIG.face.button
    ? btnPos
    : CONFIG.face.dial !== "none"
    ? [0, scrY]
    : [0, btnPos[1] * 0.82];

  // Shot timing and smooth camera / object choreography across the 4 opening macro beats
  const [c0, c1, c2, c3, c4] = CONFIG.cuts;
  let camPos: [number, number, number] = [0, 0, 5.2];
  let camLook: [number, number, number] = [0, 0, 0];
  let fov = 30;
  let objPos: [number, number, number] = [0, 0, 0];
  let objRot: [number, number, number] = [0, 0, 0];
  let showShadow = false;
  let shadowOpacity = 0;
  let dofStrength = 0;

  if (time < c1) {
    // Shot 01 (0.00 - 1.12 s): Extreme macro gliding across curved bone bevel with thin rim light & fine grain
    const u = clamp01((time - c0) / (c1 - c0));
    const glide = 0.25 * u + 0.75 * easeOutCubic(u);
    camPos = [(-1.55 + 0.44 * glide) * portraitDist, (1.18 - 0.22 * glide) * portraitDist, (2.36 - 0.14 * glide) * portraitDist];
    camLook = [-0.26 + 0.14 * glide, 0.54 - 0.14 * glide, 0.04];
    objRot = [0.28 - 0.08 * glide, 0.52 - 0.20 * glide, 0.34 - 0.10 * glide];
    fov = 26;
    dofStrength = 0.48;
  } else if (time < c2) {
    // Shot 02 (1.12 - 1.88 s): Centered macro of front accent button (or dial / minimal jewel when button is off)
    const u = clamp01((time - c1) / (c2 - c1));
    const e = easeOutQuint(u);
    const micro = u * 0.22;
    camPos = [
      (shot2Target[0] + 0.08 - 0.08 * e) * portraitDist,
      (shot2Target[1] - 0.78 + 0.14 * e) * portraitDist,
      (2.48 - 0.14 * e - 0.06 * micro) * portraitDist,
    ];
    camLook = [shot2Target[0], shot2Target[1] + 0.02, frontFaceZ + 0.03];
    objRot = [-0.28 + 0.12 * e - 0.05 * u, -0.18 + 0.22 * e + 0.12 * u, 0.05 - 0.05 * e];
    fov = 27;
    dofStrength = 0.52;
  } else if (time < c3) {
    // Shot 03 (1.88 - 2.96 s): Macro hero 3/4 portrait showing configured front face & optional loop
    const u = clamp01((time - c2) / (c3 - c2));
    const e = easeOutQuint(u);
    const outKick = easeInCubic(clamp01((u - 0.84) / 0.16));
    const shot3Dist = isPortrait ? (CONFIG.loop ? 2.42 : 1.95) : 1.0;
    camPos = [(1.28 - 0.34 * e) * shot3Dist, (0.14 - 0.16 * e) * shot3Dist, (4.05 - 0.24 * e + 0.45 * outKick) * shot3Dist];
    camLook = [isPortrait && CONFIG.loop ? 0.18 : 0.06, 0.04, 0.04];
    objRot = [0.06 - 0.12 * e, -0.54 + 0.38 * e + 0.26 * u + 0.55 * outKick, 0.12 - 0.08 * e];
    fov = 29;
    dofStrength = 0.34;
  } else {
    // Shot 04 (2.96 - 4.08 s): Pull back to full weightless hero spin landing squarely on the 4.00 s beat
    const u = clamp01((time - c3) / (c4 - c3));
    const e = easeOutQuint(u);
    const outWhip = easeInCubic(clamp01((u - 0.88) / 0.12));
    const shot4Dist = isPortrait ? (CONFIG.loop ? 1.82 : 1.62) : 1.0;
    camPos = [(0.52 - 0.32 * e) * shot4Dist, (-0.16 + 0.12 * e) * shot4Dist, (5.85 + 0.35 * e - 0.35 * outWhip) * shot4Dist];
    camLook = [isPortrait && CONFIG.loop ? 0.18 : 0.06, 0, 0];
    objPos = [0, 0.14 * (1 - e) + Math.sin(u * Math.PI) * 0.04, 0];
    objRot = [
      -0.38 * (1 - e) - 0.08 + 0.14 * outWhip,
      -Math.PI * 1.12 * (1 - e) - 0.20 + 0.42 * outWhip,
      0.34 * (1 - e) + 0.06 - 0.16 * outWhip,
    ];
    fov = 31;
    showShadow = true;
    shadowOpacity = 0.48 * e;
    dofStrength = 0.14 * (1 - e);
  }

  const rimIntensity = time < c3 ? 4.4 : 3.6;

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
        <directionalLight position={[-4.8, 2.6, -3.4]} intensity={rimIntensity} color="#ffffff" />
        <directionalLight position={[3.8, 3.4, -3.8]} intensity={2.0} color="#ffffff" />

        <group position={objPos} rotation={objRot}>
          {/* Front shell (bead-blasted polymer grain or smooth satin aluminium) */}
          <mesh position={[0, 0, 0.004]}>
            <extrudeGeometry
              args={[
                shellShape,
                {
                  depth: frontDepth,
                  bevelEnabled: true,
                  bevelThickness: bevelT,
                  bevelSize: bevelS,
                  bevelSegments: 24,
                  curveSegments: shellCurveSegs,
                },
              ]}
            />
            <meshPhysicalMaterial
              color={CONFIG.bodyColor}
              roughness={isMetal ? 0.27 : isDark ? 0.36 : 0.36}
              metalness={isMetal ? (isDark ? 0.68 : 0.54) : 0.0}
              clearcoat={isMetal ? 0.14 : isDark ? 0.26 : 0.20}
              clearcoatRoughness={isMetal ? 0.34 : 0.26}
              bumpMap={grainTex}
              bumpScale={isMetal ? 0 : 0.0068}
              envMapIntensity={isMetal ? (isDark ? 1.65 : 1.52) : 1.36}
            />
          </mesh>

          {/* Rear shell */}
          <mesh position={[0, 0, -frontDepth - 0.004]}>
            <extrudeGeometry
              args={[
                shellShape,
                {
                  depth: frontDepth,
                  bevelEnabled: true,
                  bevelThickness: bevelT,
                  bevelSize: bevelS,
                  bevelSegments: 24,
                  curveSegments: shellCurveSegs,
                },
              ]}
            />
            <meshPhysicalMaterial
              color={CONFIG.bodyColor}
              roughness={isMetal ? 0.27 : isDark ? 0.36 : 0.36}
              metalness={isMetal ? (isDark ? 0.68 : 0.54) : 0.0}
              clearcoat={isMetal ? 0.14 : isDark ? 0.26 : 0.20}
              clearcoatRoughness={isMetal ? 0.34 : 0.26}
              bumpMap={grainTex}
              bumpScale={isMetal ? 0 : 0.0068}
              envMapIntensity={isMetal ? (isDark ? 1.65 : 1.52) : 1.36}
            />
          </mesh>

          {/* Crisp recessed equator parting seam */}
          <mesh position={[0, 0, -0.008]}>
            <extrudeGeometry args={[seamShape, { depth: 0.016, bevelEnabled: false, curveSegments: seamCurveSegs }]} />
            <meshStandardMaterial
              color={isMetal ? (isDark ? "#12151a" : "#8c919a") : isDark ? "#0d0f12" : "#b4b0a7"}
              roughness={isMetal ? 0.32 : 0.72}
              metalness={isMetal ? 0.72 : 0}
            />
          </mesh>

          {/* Flush top slot feature ("grille" | "bar") */}
          {speakerTex && (
            <mesh position={[0, spkY, frontFaceZ + 0.0014]}>
              <planeGeometry args={[spkW, 0.095]} />
              <meshStandardMaterial
                map={speakerTex}
                transparent
                alphaTest={0.02}
                roughness={0.44}
                metalness={0.08}
                polygonOffset
                polygonOffsetFactor={-2}
                polygonOffsetUnits={-2}
              />
            </mesh>
          )}

          {/* Flush small round dial ("audio" | "sun" | "ring") */}
          {screenTex && (
            <>
              <mesh position={[0, scrY, frontFaceZ - 0.009]} rotation={[Math.PI / 2, 0, 0]}>
                <cylinderGeometry args={[scrRad + 0.011, scrRad + 0.013, 0.022, 48]} />
                <meshStandardMaterial
                  color={CONFIG.face.dial === "ring" ? "#22252c" : isDark ? "#1a1d22" : "#9c9890"}
                  roughness={CONFIG.face.dial === "ring" ? 0.24 : 0.34}
                  metalness={CONFIG.face.dial === "ring" ? 0.85 : 0.55}
                />
              </mesh>
              <mesh position={[0, scrY, frontFaceZ + 0.0024]}>
                <circleGeometry args={[scrRad, 48]} />
                <meshPhysicalMaterial
                  map={screenTex}
                  roughness={CONFIG.face.dial === "ring" ? 0.04 : 0.07}
                  metalness={0.06}
                  clearcoat={1.0}
                  clearcoatRoughness={0.04}
                  envMapIntensity={CONFIG.face.dial === "ring" ? 1.85 : 1.45}
                  polygonOffset
                  polygonOffsetFactor={-2}
                  polygonOffsetUnits={-2}
                />
              </mesh>
            </>
          )}

          {/* Large concave accent button in middle of lower half */}
          {CONFIG.face.button && (
            <>
              <mesh position={[btnPos[0], btnPos[1], frontFaceZ - 0.014]} rotation={[Math.PI / 2, 0, 0]}>
                <cylinderGeometry args={[btnRad + 0.018, btnRad + 0.020, 0.030, 56]} />
                <meshStandardMaterial color={isDark ? "#0d0f12" : "#8c8880"} roughness={0.68} metalness={0.14} />
              </mesh>
              <mesh position={[btnPos[0], btnPos[1], frontFaceZ]} rotation={[Math.PI / 2, 0, 0]}>
                <latheGeometry args={[btnProfile, 64]} />
                <meshPhysicalMaterial
                  color={accent}
                  roughness={0.21}
                  metalness={0.28}
                  clearcoat={0.78}
                  clearcoatRoughness={0.10}
                  envMapIntensity={1.55}
                />
              </mesh>
            </>
          )}

          {/* Minimalist designed front when slot, dial, and button are all off */}
          {cleanContourTex && (
            <>
              <mesh position={[0, 0, frontFaceZ + 0.0014]}>
                <planeGeometry args={[dim.w - bevelS * 2.2, dim.h - bevelS * 2.2]} />
                <meshStandardMaterial
                  map={cleanContourTex}
                  transparent
                  alphaTest={0.02}
                  roughness={isMetal ? 0.30 : 0.45}
                  metalness={isMetal ? 0.45 : 0.05}
                  polygonOffset
                  polygonOffsetFactor={-2}
                />
              </mesh>
              <mesh position={[0, btnPos[1] * 0.82, frontFaceZ - 0.006]} rotation={[Math.PI / 2, 0, 0]}>
                <cylinderGeometry args={[0.056, 0.060, 0.018, 32]} />
                <meshStandardMaterial color={isDark ? "#14171c" : "#8a8e96"} roughness={0.38} metalness={0.65} />
              </mesh>
              <mesh position={[0, btnPos[1] * 0.82, frontFaceZ + 0.004]} rotation={[Math.PI / 2, 0, 0]}>
                <cylinderGeometry args={[0.042, 0.042, 0.014, 32]} />
                <meshPhysicalMaterial color={accent} roughness={0.18} metalness={0.25} clearcoat={0.9} clearcoatRoughness={0.08} />
              </mesh>
            </>
          )}

          {/* Optional woven side lanyard loop with embedded brushed-steel anchor lug */}
          {CONFIG.loop && (
            <>
              <mesh position={[loopAnchorX - 0.010, loopAnchorY, 0]} rotation={[0, 0, Math.PI / 2]}>
                <cylinderGeometry args={[0.076, 0.082, 0.12, 24]} />
                <meshStandardMaterial color="#cfd3da" roughness={0.24} metalness={0.90} envMapIntensity={1.5} />
              </mesh>
              <mesh>
                <tubeGeometry args={[loopCurve, 64, 0.040, 14, false]} />
                <meshStandardMaterial
                  map={loopMap}
                  bumpMap={loopBump}
                  bumpScale={0.016}
                  roughness={0.88}
                  metalness={0.02}
                  envMapIntensity={0.75}
                />
              </mesh>
            </>
          )}

          {/* Flush tactile aluminum hold switch on left flat wall */}
          <mesh position={[-dim.w * 0.5 + 0.008, 0.04, 0]}>
            <boxGeometry args={[0.048, 0.26, 0.095]} />
            <meshStandardMaterial color="#d2d5dc" roughness={0.26} metalness={0.88} envMapIntensity={1.4} />
          </mesh>

          {/* Recessed charging port on bottom edge */}
          <mesh position={[0, -dim.h * 0.5 + 0.018, 0]}>
            <boxGeometry args={[0.26, 0.042, 0.095]} />
            <meshStandardMaterial color="#181a1f" roughness={0.75} metalness={0.42} />
          </mesh>
        </group>

        {/* Soft studio contact shadow during pull-back reveal */}
        <mesh position={[0, -1.62, 0]} rotation={[-Math.PI / 2, 0, 0]} visible={showShadow}>
          <planeGeometry args={[3.2, 2.2]} />
          <meshBasicMaterial transparent depthWrite={false} opacity={shadowOpacity}>
            <dataTexture attach="map" args={[shadowData, shSize, shSize, RGBAFormat]} magFilter={LinearFilter} needsUpdate />
          </meshBasicMaterial>
        </mesh>
      </Canvas>

      {/* Subtle deterministic macro studio depth-of-field edge haze on extreme close-ups */}
      <div
        style={{
          position: "absolute",
          inset: 0,
          pointerEvents: "none",
          opacity: dofStrength,
          background: "radial-gradient(ellipse 56% 52% at 50% 50%, rgba(246,246,246,0) 54%, rgba(246,246,246,0.50) 100%)",
        }}
      />
    </div>
  );
}
