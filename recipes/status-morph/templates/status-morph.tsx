import { Canvas } from "@react-three/fiber";
import {
  Color,
  DataTexture,
  FloatType,
  NearestFilter,
  RGBAFormat,
  ShaderMaterial,
  Vector2,
} from "three";

type GraphicProps = {
  time?: number;
  frame?: number;
  fps?: number;
  width?: number;
  height?: number;
  assets?: Record<string, { url: string; width: number; height: number; kind: string }>;
};

type BeatConfig = {
  /** Timeline start time in seconds (first beat starts at 0) */
  at: number;
  /** Icon name from the 28-icon built-in library, or "mark" for CONFIG.markPath */
  icon: string;
  /** Short 1-4 word status line displayed inside the dark glass pill (use "\n" for two lines) */
  text: string;
  /** Optional colors: single hex OR [topLeft, topRight, bottomLeft, bottomRight]. Omit to derive from CONFIG.accent */
  colors?: string | string[] | null;
  /** Mark a resting "Done!" beat (icon sits slightly larger & closer to its compact capsule) */
  rest?: boolean;
  /** Optional per-beat override for morph transition length in seconds */
  morphDuration?: number;
  /** Optional gentle arrival without the 180-degree half turn */
  gentle?: boolean;
};

export default function Graphic({ time = 0, width = 1080, height = 1080 }: GraphicProps) {
  // =========================================================================
  // CONFIG — edit ONLY this object to customize brand, icons, copy & timing
  // =========================================================================
  const CONFIG = {
    // Total clip duration in seconds
    duration: 25.4,
    // Pure black stage background
    background: "#000000",
    // Brand accent hex — fallback for any beat without explicit `colors` (and all beats when singleAccentMode = true)
    accent: "#2563EB",
    // Set true to force every icon & glow to derive purely from CONFIG.accent (useful for single-color brand reels)
    singleAccentMode: false,
    // Multi-stop glossy gradient for icon "mark" [topLeft, topRight, bottomLeft, bottomRight].
    // Set to null to derive automatically from CONFIG.accent.
    markColors: ["#FF5470", "#4DA3FF", "#FFD452", "#14E6A2"] as string[] | null,
    // Custom SVG path for icon "mark" (inside markViewBox, evenodd winding supported for holes)
    markPath:
      "M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z",
    // ViewBox of CONFIG.markPath: square number (e.g. 100) or full SVG string (e.g. "0 0 1024 512")
    markViewBox: 100 as number | string,
    // Optional scale multiplier specifically for "mark" (1.0 = default fit)
    markScale: 1.0,
    // Optional SDF thickness boost in world units for hairline custom marks (0.0 = none, try 0.015–0.03)
    markDilate: 0.0,
    // Pill label font (install Google Fonts via `plastic fonts install "Outfit" --styles 300,400,500`)
    fontFamily: "Outfit",
    fontWeight: 300,
    textColor: "#F5F8FC",
    // Dark glass pill base color
    pillBaseColor: "#14161B",
    // Enable intro tilted-slice swoop & outro shrink (set hasIntro: false to show beat 0 label on frame 0)
    hasIntro: true,
    introPillAt: 1.72,
    hasOutro: true,
    // Outro text fades out over [outroPillFadeAt .. outroPillFadeAt + 0.13]
    outroPillFadeAt: 24.75,
    // Pill width shrink & pill opacity fade start at outroShrinkAt (after text has faded out)
    outroShrinkAt: 24.87,
    // Optional seamless loop: time (s) when the last label wipes into beat 0's label and the icon
    // returns to beat 0's size so last and first frame match. null disables it (default).
    loopWipeAt: null as number | null,
    // Duration in seconds of the loop text wipe when loopWipeAt is set
    loopWipeDur: 0.42,
    // SDF liquid morph transition length in seconds (overridable per beat via beat.morphDuration)
    morphDuration: 0.64,
    // Optional scale multiplier for icon
    iconScale: 1.0,
    // SDF resolution (512 float gives ridge-free bevels, crisp holes & thin slanted edges)
    sdfSize: 512,
    // 13-beat default demo: Plastic cutting a video (25.4 s @ 30 fps)
    beats: [
      { at: 0.0, icon: "mark", text: "Let's cut", colors: null },
      { at: 2.6, icon: "camera", text: "Finding the best take", colors: ["#FF637D", "#FFA62B", "#49C6FF", "#5B8CFF"] },
      { at: 4.6, icon: "scissors", text: "Cutting the silence", colors: ["#5CE1FF", "#2F8BFF", "#7CC8FF", "#22B8FF"] },
      { at: 6.6, icon: "waveform", text: "Matching the music", colors: ["#FFE066", "#2CE67A", "#15E6B8", "#38BDF8"] },
      { at: 8.6, icon: "captions", text: "Adding captions", colors: ["#FF6B6B", "#FFD966", "#16E2A2", "#4B9BFF"] },
      { at: 10.6, icon: "mark", text: "Done!", colors: null, rest: true },
      { at: 11.6, icon: "palette", text: "Fixing the colour", colors: ["#B56BFF", "#FF66B2", "#FFB84D", "#4D9FFF"] },
      { at: 13.6, icon: "bolt", text: "Smoothing the cuts", colors: ["#FFF066", "#FFB32C", "#34E882", "#1AD1A0"] },
      { at: 15.6, icon: "microphone", text: "Cleaning the voice", colors: ["#4BF0B0", "#22D3EE", "#4B9BFF", "#8FA8FF"] },
      { at: 17.6, icon: "clock", text: "Tightening the pace", colors: ["#70D6FF", "#4DA3FF", "#60CFFF", "#3B82F6"] },
      { at: 19.6, icon: "play", text: "Checking the render", colors: ["#FF9A4D", "#FF5277", "#B56BFF", "#4D9FFF"] },
      { at: 21.6, icon: "check", text: "Ready to post", colors: ["#47F0A5", "#1CD996", "#38E4FF", "#4B9BFF"] },
      { at: 23.6, icon: "mark", text: "Done!", colors: null, rest: true },
    ] as BeatConfig[],
  };
  // =========================================================================

  // -------------------------------------------------------------------------
  // Pure math, easing & color helpers
  // -------------------------------------------------------------------------
  const clamp = (v: number, lo: number, hi: number) => (v < lo ? lo : v > hi ? hi : v);
  const lerp = (a: number, b: number, u: number) => a + (b - a) * u;
  const smoothstep = (e0: number, e1: number, x: number) => {
    const u = clamp((x - e0) / (e1 - e0 || 1e-6), 0, 1);
    return u * u * (3 - 2 * u);
  };
  const easeOutCubic = (u: number) => 1 - Math.pow(1 - clamp(u, 0, 1), 3);
  const easeInCubic = (u: number) => {
    const c = clamp(u, 0, 1);
    return c * c * c;
  };
  const easeInOutSine = (u: number) => 0.5 - 0.5 * Math.cos(clamp(u, 0, 1) * Math.PI);
  const easeInOutCubic = (u: number) => {
    const c = clamp(u, 0, 1);
    return c < 0.5 ? 4 * c * c * c : 1 - Math.pow(-2 * c + 2, 3) / 2;
  };
  const springOut = (u: number, freq = 10.5, damp = 0.58) => {
    const t = clamp(u, 0, 1);
    if (t <= 0) return 0;
    if (t >= 1) return 1;
    const wd = freq * Math.sqrt(Math.max(0.01, 1 - damp * damp));
    const decay = Math.exp(-damp * freq * t);
    const val = 1 - decay * (Math.cos(wd * t) + ((damp * freq) / wd) * Math.sin(wd * t));
    return lerp(val, 1, smoothstep(0.88, 1.0, t));
  };

  const hexToRgb = (hex: string): [number, number, number] => {
    const clean = hex.replace("#", "").trim();
    const full =
      clean.length === 3
        ? clean[0] + clean[0] + clean[1] + clean[1] + clean[2] + clean[2]
        : clean.slice(0, 6);
    const n = parseInt(full, 16);
    if (!Number.isFinite(n)) return [59, 130, 246];
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  const rgbToHex = (r: number, g: number, b: number) =>
    "#" +
    [r, g, b]
      .map((c) => clamp(Math.round(c), 0, 255).toString(16).padStart(2, "0"))
      .join("");
  const rgbToHsl = (r: number, g: number, b: number): [number, number, number] => {
    const rn = r / 255, gn = g / 255, bn = b / 255;
    const mx = Math.max(rn, gn, bn), mn = Math.min(rn, gn, bn);
    let h = 0, s = 0;
    const l = (mx + mn) / 2;
    if (mx !== mn) {
      const d = mx - mn;
      s = l > 0.5 ? d / (2 - mx - mn) : d / (mx + mn);
      if (mx === rn) h = (gn - bn) / d + (gn < bn ? 6 : 0);
      else if (mx === gn) h = (bn - rn) / d + 2;
      else h = (rn - gn) / d + 4;
      h /= 6;
    }
    return [h, s, l];
  };
  const hslToRgb = (h: number, s: number, l: number): [number, number, number] => {
    const hh = ((h % 1) + 1) % 1;
    if (s === 0) {
      const v = Math.round(l * 255);
      return [v, v, v];
    }
    const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
    const p = 2 * l - q;
    const hue2rgb = (t: number) => {
      const tt = ((t % 1) + 1) % 1;
      if (tt < 1 / 6) return p + (q - p) * 6 * tt;
      if (tt < 1 / 2) return q;
      if (tt < 2 / 3) return p + (q - p) * (2 / 3 - tt) * 6;
      return p;
    };
    return [
      Math.round(hue2rgb(hh + 1 / 3) * 255),
      Math.round(hue2rgb(hh) * 255),
      Math.round(hue2rgb(hh - 1 / 3) * 255),
    ];
  };
  const shiftHex = (hex: string, dh: number, ds: number, dl: number) => {
    const [r, g, b] = hexToRgb(hex);
    const [h, s, l] = rgbToHsl(r, g, b);
    const [nr, ng, nb] = hslToRgb(h + dh, clamp(s + ds, 0.35, 1), clamp(l + dl, 0.42, 0.84));
    return rgbToHex(nr, ng, nb);
  };
  const makeRampFromHex = (hex: string, idx = 0): [string, string, string, string] => {
    const shift = ((idx % 5) - 2) * 0.022;
    return [
      shiftHex(hex, shift - 0.04, 0.08, 0.16),
      shiftHex(hex, shift + 0.025, 0.06, 0.08),
      shiftHex(hex, shift - 0.015, 0.10, 0.02),
      shiftHex(hex, shift + 0.06, 0.06, 0.14),
    ];
  };
  const resolvePalette = (beat: BeatConfig, idx: number): [string, string, string, string] => {
    if (CONFIG.singleAccentMode) return makeRampFromHex(CONFIG.accent, idx);
    if (beat.icon === "mark" && CONFIG.markColors && CONFIG.markColors.length >= 4) {
      return [CONFIG.markColors[0], CONFIG.markColors[1], CONFIG.markColors[2], CONFIG.markColors[3]];
    }
    if (!beat.colors) return makeRampFromHex(CONFIG.accent, beat.icon === "mark" ? 2 : idx);
    if (typeof beat.colors === "string") return makeRampFromHex(beat.colors, idx);
    if (beat.colors.length === 1) return makeRampFromHex(beat.colors[0], idx);
    if (beat.colors.length === 2) return [beat.colors[0], beat.colors[1], beat.colors[0], beat.colors[1]];
    if (beat.colors.length === 3) return [beat.colors[0], beat.colors[1], beat.colors[2], beat.colors[1]];
    return [beat.colors[0], beat.colors[1], beat.colors[2], beat.colors[3]];
  };
  const lerpColorArr = (
    a: [string, string, string, string],
    b: [string, string, string, string],
    u: number,
  ): [string, string, string, string] => {
    const out: string[] = [];
    for (let i = 0; i < 4; i++) {
      const ca = hexToRgb(a[i]);
      const cb = hexToRgb(b[i]);
      out.push(rgbToHex(lerp(ca[0], cb[0], u), lerp(ca[1], cb[1], u), lerp(ca[2], cb[2], u)));
    }
    return out as [string, string, string, string];
  };
  const hexRgba = (hex: string, alpha: number) => {
    const [r, g, b] = hexToRgb(hex);
    return `rgba(${r},${g},${b},${clamp(alpha, 0, 1).toFixed(3)})`;
  };
  const avgRgb = (pal: [string, string, string, string]): string => {
    const cs = pal.map(hexToRgb);
    return rgbToHex(
      (cs[0][0] + cs[1][0] + cs[2][0] + cs[3][0]) / 4,
      (cs[0][1] + cs[1][1] + cs[2][1] + cs[3][1]) / 4,
      (cs[0][2] + cs[1][2] + cs[2][2] + cs[3][2]) / 4,
    );
  };

  // -------------------------------------------------------------------------
  // SVG Path parser -> closed polygon loops (evenodd rasterization)
  // -------------------------------------------------------------------------
  const parseSubpaths = (d: string): [number, number][][] => {
    const tokens = d.match(/[a-zA-Z]|[-+]?(?:\d*\.\d+|\d+\.?)(?:[eE][-+]?\d+)?/g) || [];
    const subpaths: [number, number][][] = [];
    let pts: [number, number][] = [];
    let i = 0;
    let cmd = "";
    let cx = 0, cy = 0, sx = 0, sy = 0;
    let lastCpX = 0, lastCpY = 0;
    let lastCmd = "";

    const num = () => parseFloat(tokens[i++]);
    const isNum = () => i < tokens.length && !/^[a-zA-Z]$/.test(tokens[i]);
    const pushPt = (x: number, y: number) => {
      if (pts.length === 0 || Math.hypot(x - pts[pts.length - 1][0], y - pts[pts.length - 1][1]) > 0.08) {
        pts.push([x, y]);
      }
    };
    const sampleCubic = (x0: number, y0: number, x1: number, y1: number, x2: number, y2: number, x3: number, y3: number) => {
      const steps = 14;
      for (let s = 1; s <= steps; s++) {
        const t = s / steps;
        const mt = 1 - t;
        pushPt(
          mt * mt * mt * x0 + 3 * mt * mt * t * x1 + 3 * mt * t * t * x2 + t * t * t * x3,
          mt * mt * mt * y0 + 3 * mt * mt * t * y1 + 3 * mt * t * t * y2 + t * t * t * y3,
        );
      }
    };
    const sampleQuad = (x0: number, y0: number, x1: number, y1: number, x2: number, y2: number) => {
      const steps = 10;
      for (let s = 1; s <= steps; s++) {
        const t = s / steps;
        const mt = 1 - t;
        pushPt(mt * mt * x0 + 2 * mt * t * x1 + t * t * x2, mt * mt * y0 + 2 * mt * t * y1 + t * t * y2);
      }
    };
    const closeCur = () => {
      if (pts.length >= 3) {
        if (Math.hypot(pts[0][0] - pts[pts.length - 1][0], pts[0][1] - pts[pts.length - 1][1]) < 0.15) {
          pts.pop();
        }
        if (pts.length >= 3) subpaths.push(pts);
      }
      pts = [];
    };

    while (i < tokens.length) {
      if (/^[a-zA-Z]$/.test(tokens[i])) {
        cmd = tokens[i++];
      }
      const rel = cmd === cmd.toLowerCase();
      const C = cmd.toUpperCase();
      if (C === "Z") {
        closeCur();
        cx = sx; cy = sy;
        lastCmd = "Z";
        continue;
      }
      if (C === "M") {
        closeCur();
        const x = (rel ? cx : 0) + num();
        const y = (rel ? cy : 0) + num();
        cx = sx = x; cy = sy = y;
        pushPt(cx, cy);
        lastCmd = "M";
        cmd = rel ? "l" : "L";
        while (isNum()) {
          cx = (rel ? cx : 0) + num();
          cy = (rel ? cy : 0) + num();
          pushPt(cx, cy);
          lastCmd = "L";
        }
      } else if (C === "L") {
        while (isNum()) {
          cx = (rel ? cx : 0) + num();
          cy = (rel ? cy : 0) + num();
          pushPt(cx, cy);
          lastCmd = "L";
        }
      } else if (C === "H") {
        while (isNum()) {
          cx = (rel ? cx : 0) + num();
          pushPt(cx, cy);
          lastCmd = "H";
        }
      } else if (C === "V") {
        while (isNum()) {
          cy = (rel ? cy : 0) + num();
          pushPt(cx, cy);
          lastCmd = "V";
        }
      } else if (C === "C") {
        while (isNum()) {
          const x1 = (rel ? cx : 0) + num();
          const y1 = (rel ? cy : 0) + num();
          const x2 = (rel ? cx : 0) + num();
          const y2 = (rel ? cy : 0) + num();
          const x = (rel ? cx : 0) + num();
          const y = (rel ? cy : 0) + num();
          sampleCubic(cx, cy, x1, y1, x2, y2, x, y);
          lastCpX = x2; lastCpY = y2;
          cx = x; cy = y;
          lastCmd = "C";
        }
      } else if (C === "S") {
        while (isNum()) {
          const x1 = lastCmd === "C" || lastCmd === "S" ? 2 * cx - lastCpX : cx;
          const y1 = lastCmd === "C" || lastCmd === "S" ? 2 * cy - lastCpY : cy;
          const x2 = (rel ? cx : 0) + num();
          const y2 = (rel ? cy : 0) + num();
          const x = (rel ? cx : 0) + num();
          const y = (rel ? cy : 0) + num();
          sampleCubic(cx, cy, x1, y1, x2, y2, x, y);
          lastCpX = x2; lastCpY = y2;
          cx = x; cy = y;
          lastCmd = "S";
        }
      } else if (C === "Q") {
        while (isNum()) {
          const x1 = (rel ? cx : 0) + num();
          const y1 = (rel ? cy : 0) + num();
          const x = (rel ? cx : 0) + num();
          const y = (rel ? cy : 0) + num();
          sampleQuad(cx, cy, x1, y1, x, y);
          lastCpX = x1; lastCpY = y1;
          cx = x; cy = y;
          lastCmd = "Q";
        }
      } else {
        i++;
      }
    }
    closeCur();
    return subpaths;
  };

  // Helper SVG path generators in 0..100 space (Y down)
  const rr = (x: number, y: number, w: number, h: number, r: number) => {
    const cr = Math.min(r, w / 2, h / 2);
    return `M${x + cr} ${y}H${x + w - cr}C${x + w - cr * 0.45} ${y} ${x + w} ${y + cr * 0.45} ${x + w} ${y + cr}V${y + h - cr}C${x + w} ${y + h - cr * 0.45} ${x + w - cr * 0.45} ${y + h} ${x + w - cr} ${y + h}H${x + cr}C${x + cr * 0.45} ${y + h} ${x} ${y + h - cr * 0.45} ${x} ${y + h - cr}V${y + cr}C${x} ${y + cr * 0.45} ${x + cr * 0.45} ${y} ${x + cr} ${y}Z`;
  };
  const circ = (cx: number, cy: number, r: number) => {
    const k = r * 0.5522847;
    return `M${cx} ${cy - r}C${cx + k} ${cy - r} ${cx + r} ${cy - k} ${cx + r} ${cy}C${cx + r} ${cy + k} ${cx + k} ${cy + r} ${cx} ${cy + r}C${cx - k} ${cy + r} ${cx - r} ${cy + k} ${cx - r} ${cy}C${cx - r} ${cy - k} ${cx - k} ${cy - r} ${cx} ${cy - r}Z`;
  };
  const capsule = (x1: number, y1: number, x2: number, y2: number, r: number) => {
    const dx = x2 - x1, dy = y2 - y1;
    const len = Math.hypot(dx, dy) || 1;
    const nx = (-dy / len) * r, ny = (dx / len) * r;
    const ux = (dx / len) * r, uy = (dy / len) * r;
    const k = 0.55228;
    return `M${x1 + nx} ${y1 + ny}L${x2 + nx} ${y2 + ny}C${x2 + nx + ux * k} ${y2 + ny + uy * k} ${x2 + ux + nx * k} ${y2 + uy + ny * k} ${x2 + ux} ${y2 + uy}C${x2 + ux - nx * k} ${y2 + uy - ny * k} ${x2 - nx + ux * k} ${y2 - ny + uy * k} ${x2 - nx} ${y2 - ny}L${x1 - nx} ${y1 - ny}C${x1 - nx - ux * k} ${y1 - ny - uy * k} ${x1 - ux - nx * k} ${y1 - uy - ny * k} ${x1 - ux} ${y1 - uy}C${x1 - ux + nx * k} ${y1 - uy + ny * k} ${x1 + nx - ux * k} ${y1 + ny - uy * k} ${x1 + nx} ${y1 + ny}Z`;
  };
  const waveRibbon = (x: number, yBot: number, h: number, amp: number, halfW: number) => {
    const steps = 16;
    const left: [number, number][] = [];
    const right: [number, number][] = [];
    for (let s = 0; s <= steps; s++) {
      const u = s / steps;
      const py = yBot - u * h;
      const px = x + Math.sin(u * Math.PI * 2.0) * amp;
      const taper = 0.48 + 0.52 * Math.sin(u * Math.PI);
      const hw = halfW * taper;
      left.push([px - hw, py]);
      right.push([px + hw, py]);
    }
    const pts = [...left, ...right.reverse()];
    return "M" + pts.map(([px, py]) => `${px.toFixed(1)} ${py.toFixed(1)}`).join("L") + "Z";
  };

  // -------------------------------------------------------------------------
  // Built-in library of 28 own-drawn crisp geometric icons + custom "mark"
  // Multi-part built-ins separate `solids` (boolean union) and `holes` (subtracted)
  // so overlapping subpaths never punch accidental evenodd holes.
  // Custom `mark` uses `evenodd` so user SVG logos with inner holes work natively.
  // -------------------------------------------------------------------------
  type IconDef = {
    solids: string[];
    holes: string[];
    viewBox: number | string;
    useEvenOdd?: boolean;
    isMark?: boolean;
  };
  const parseViewBox = (vb: number | string): { minX: number; minY: number; w: number; h: number } => {
    if (typeof vb === "number") {
      const s = Number.isFinite(vb) && vb > 0 ? vb : 100;
      return { minX: 0, minY: 0, w: s, h: s };
    }
    const nums = vb.trim().split(/[\s,]+/).map(Number).filter(Number.isFinite);
    if (nums.length >= 4 && nums[2] > 0 && nums[3] > 0) {
      return { minX: nums[0], minY: nums[1], w: nums[2], h: nums[3] };
    }
    if (nums.length === 1 && nums[0] > 0) {
      return { minX: 0, minY: 0, w: nums[0], h: nums[0] };
    }
    return { minX: 0, minY: 0, w: 100, h: 100 };
  };

  const getIconDef = (name: string): IconDef => {
    const key = name.toLowerCase().trim();
    const lib: Record<string, { solids: string[]; holes: string[]; useEvenOdd?: boolean }> = {
      scissors: {
        solids: [
          circ(27, 74, 15.5),
          circ(73, 74, 15.5),
          capsule(35, 58, 76, 14, 5.8),
          capsule(65, 58, 24, 14, 5.8),
        ],
        holes: [circ(27, 74, 7.6), circ(73, 74, 7.6)],
      },
      waveform: {
        solids: [
          rr(11, 38, 12, 24, 6),
          rr(28, 22, 12, 56, 6),
          rr(45, 11, 12, 78, 6),
          rr(62, 24, 12, 52, 6),
          rr(79, 36, 12, 28, 6),
        ],
        holes: [],
      },
      captions: {
        solids: [rr(10, 17, 80, 64, 16)],
        holes: [rr(22, 37, 56, 11, 5.5), rr(22, 55, 38, 11, 5.5)],
      },
      palette: {
        solids: [
          "M50 12C27.9 12 11 28.4 11 49.5C11 70.6 28.2 87 49.5 87C57.6 87 63.5 82.8 63.5 76.2C63.5 73.1 62 70.2 60.2 68.2C58.6 66.4 58.3 64 59.5 62C60.7 59.9 63 58.8 65.8 58.8H72.5C82.4 58.8 89 52.1 89 42.5C89 24.5 72.1 12 50 12Z",
        ],
        holes: [
          circ(30, 48, 7.6),
          circ(40, 29, 7.2),
          circ(62, 29, 7.2),
          circ(74, 44, 6.8),
        ],
      },
      clock: {
        solids: [circ(50, 53, 37), rr(41, 7, 18, 8, 4)],
        holes: [
          "M45.5 29C45.5 26.5 47.5 24.5 50 24.5C52.5 24.5 54.5 26.5 54.5 29V49.2L69.5 58.5C71.6 59.8 72.3 62.6 71 64.7C69.7 66.8 66.9 67.5 64.8 66.2L47.6 55.6C46.3 54.8 45.5 53.3 45.5 51.7V29Z",
        ],
      },
      play: {
        solids: [
          "M24 18C24 11.4 31.3 7.4 36.9 10.9L83.2 42.9C88.3 46.2 88.3 53.8 83.2 57.1L36.9 89.1C31.3 92.6 24 88.6 24 82V18Z",
        ],
        holes: [],
      },
      camera: {
        solids: [
          rr(11, 28, 78, 56, 15),
          "M32 29L38 16C39.6 13 42.4 12 46 12H54C57.6 12 60.4 13 62 16L68 29H32Z",
        ],
        holes: [circ(50, 56, 17.5), circ(74, 41, 5.2)],
      },
      chat: {
        solids: [
          "M50 14C26.8 14 10 29.2 10 47.8C10 58.6 15.8 68.1 24.8 74.2L18 89C17.2 90.8 19 92.6 20.8 91.6L37.8 82C41.7 82.8 45.8 83.2 50 83.2C73.2 83.2 90 68 90 49.4C90 30.8 73.2 14 50 14Z",
        ],
        holes: [circ(33, 48.5, 6.2), circ(50, 48.5, 6.2), circ(67, 48.5, 6.2)],
      },
      microphone: {
        solids: [
          rr(33, 10, 34, 48, 17),
          "M21 44C21 40.7 23.7 38 27 38C30.3 38 33 40.7 33 44C33 53.9 40.4 61.8 50 61.8C59.6 61.8 67 53.9 67 44C67 40.7 69.7 38 73 38C76.3 38 79 40.7 79 44C79 60 66.5 72.8 50 72.8C33.5 72.8 21 60 21 44Z",
          rr(44, 68, 12, 18, 5),
          rr(30, 81, 40, 10, 5),
        ],
        holes: [],
      },
      receipt: {
        solids: [
          "M22 10H78C82.4 10 86 13.6 86 18V87L74 79L62 87L50 79L38 87L26 79L14 87V18C14 13.6 17.6 10 22 10Z",
        ],
        holes: [rr(27, 25, 46, 9.5, 4.75), rr(27, 42, 36, 9.5, 4.75), rr(27, 59, 26, 9.5, 4.75)],
      },
      plate: {
        solids: [
          circ(39, 50, 31),
          "M74 14C75.7 14 77 15.3 77 17V31H80V17C80 15.3 81.3 14 83 14C84.7 14 86 15.3 86 17V31H89V17C89 15.3 90.3 14 92 14C93.7 14 95 15.3 95 17V35C95 40.6 91.2 45.2 86.5 46.5V84C86.5 86.5 84.5 88.5 82 88.5C79.5 88.5 77.5 86.5 77.5 84V46.5C72.8 45.2 71 40.6 71 35V17C71 15.3 72.3 14 74 14Z",
        ],
        holes: [circ(39, 50, 17.5)],
      },
      coffee: {
        solids: [
          "M15 41H66V64C66 77.8 54.8 89 40.5 89C26.2 89 15 77.8 15 64V41Z",
          "M66 47H72.5C81.6 47 89 54.4 89 63.5C89 72.6 81.6 80 72.5 80H66V71.5H72.5C76.9 71.5 80.5 67.9 80.5 63.5C80.5 59.1 76.9 55.5 72.5 55.5H66V47Z",
          waveRibbon(30, 34, 24, 3.6, 2.3),
          waveRibbon(49, 34, 24, 3.6, 2.3),
        ],
        holes: [],
      },
      taxi: {
        solids: [
          rr(38, 11, 24, 11, 4),
          "M23 43L30 24C31.8 19.6 35.8 17 40.5 17H59.5C64.2 17 68.2 19.6 70 24L77 43C84.5 45 89 51.5 89 60V72C89 76.4 85.4 80 81 80H19C14.6 80 11 76.4 11 72V60C11 51.5 15.5 45 23 43Z",
          rr(17, 77, 18, 13, 5.5),
          rr(65, 77, 18, 13, 5.5),
        ],
        holes: [rr(28, 27, 44, 17, 6), circ(27, 61, 6), circ(73, 61, 6)],
      },
      plane: {
        solids: [
          "M85 15C81 11 74 12.5 68 18.5L56 30.5L22 20L13 29L41 45.5L28 58.5L18 56L11 63L26 74L37 89L44 82L41.5 72L54.5 59L71 87L80 78L69.5 44L81.5 32C87.5 26 89 19 85 15Z",
        ],
        holes: [],
      },
      house: {
        solids: [
          "M50 11C47.5 11 45.2 12 43.4 13.7L11.5 43.5C8.5 46.3 10.4 51.5 14.6 51.5H20V82C20 86.4 23.6 90 28 90H72C76.4 90 80 86.4 80 82V51.5H85.4C89.6 51.5 91.5 46.3 88.5 43.5L56.6 13.7C54.8 12 52.5 11 50 11Z",
        ],
        holes: [
          "M41 81V65C41 59.5 45 55.5 50 55.5C55 55.5 59 59.5 59 65V81C59 82.6 57.6 84 56 84H44C42.4 84 41 82.6 41 81Z",
        ],
      },
      bed: {
        solids: [
          rr(10, 22, 13, 62, 5.5),
          rr(10, 48, 80, 24, 9),
          rr(78, 40, 12, 44, 5.5),
          rr(25, 34, 24, 16, 7),
        ],
        holes: [],
      },
      ticket: {
        solids: [
          "M15 24H85C88.9 24 92 27.1 92 31V41.5C86.2 41.5 81.5 46.2 81.5 52C81.5 57.8 86.2 62.5 92 62.5V71C92 74.9 88.9 78 85 78H15C11.1 78 8 74.9 8 71V62.5C13.8 62.5 18.5 57.8 18.5 52C18.5 46.2 13.8 41.5 8 41.5V31C8 27.1 11.1 24 15 24Z",
        ],
        holes: [
          rr(33.5, 29.5, 4.8, 7.2, 2.4),
          rr(33.5, 41.5, 4.8, 7.2, 2.4),
          rr(33.5, 53.5, 4.8, 7.2, 2.4),
          rr(33.5, 65.5, 4.8, 7.2, 2.4),
        ],
      },
      cart: {
        solids: [
          "M10 19C10 16 12.4 13.5 15.5 13.5H23.5C26.1 13.5 28.4 15.3 29 17.9L31.4 28H85C88.8 28 91.5 31.6 90.4 35.3L83.2 59.5C82.3 62.5 79.5 64.5 76.4 64.5H34.5C31.3 64.5 28.5 62.3 27.7 59.2L19.4 24.5H15.5C12.4 24.5 10 22 10 19Z",
          rr(31, 67, 50, 7.5, 3.75),
          circ(39, 82, 8.8),
          circ(74, 82, 8.8),
        ],
        holes: [rr(34, 36, 46, 10, 4.5), rr(36, 51, 41, 6.5, 3.25)],
      },
      coin: {
        solids: [circ(50, 50, 40), circ(50, 50, 26), circ(50, 50, 17)],
        holes: [],
        useEvenOdd: true,
      },
      people: {
        solids: [
          circ(37, 32, 14),
          "M12 80C12 63 23 53 37 53C51 53 62 63 62 80C62 84.4 58.4 88 54 88H20C15.6 88 12 84.4 12 80Z",
          circ(68, 36, 11.5),
          "M52 84C53 67.5 60 58 70.5 58C81 58 89 66.5 89 80C89 84.4 85.4 88 81 88H56C53.2 88 51.8 86 52 84Z",
        ],
        holes: [],
      },
      handshake: {
        solids: [
          rr(6, 36, 13, 28, 5),
          rr(81, 36, 13, 28, 5),
          "M21 38L36 32C40 30.4 44.5 30.6 48.2 32.5L52 34.4L61.5 31C65.2 29.6 69.3 30.4 72.5 32.9L79 38V61L66.5 72.2C62.8 75.5 57.2 75.5 53.5 72.2L49.5 68.6L45 72.2C41.2 75.3 35.8 75.3 32 72.2L21 61V38Z",
        ],
        holes: [
          capsule(43, 56, 56, 68, 2.8),
          capsule(52, 51, 64, 62, 2.8),
          capsule(60, 46, 70, 56, 2.6),
          capsule(38, 42, 48, 37, 2.8),
        ],
      },
      check: {
        solids: [
          "M15 51C10.5 46.5 10.5 39.2 15 34.7C19.5 30.2 26.8 30.2 31.3 34.7L43 46.4L70.7 18.7C75.2 14.2 82.5 14.2 87 18.7C91.5 23.2 91.5 30.5 87 35L51.2 70.8C46.7 75.3 39.3 75.3 34.8 70.8L15 51Z",
        ],
        holes: [],
      },
      calendar: {
        solids: [rr(12, 20, 76, 70, 16), rr(28, 9, 12, 16, 5.5), rr(60, 9, 12, 16, 5.5)],
        holes: [
          rr(23, 33, 54, 10, 5),
          rr(25, 50, 19, 13.5, 4.5),
          rr(56, 50, 19, 13.5, 4.5),
          rr(25, 69, 19, 12, 4.5),
          rr(56, 69, 19, 12, 4.5),
        ],
      },
      bolt: {
        solids: [
          "M57 9L18 54C16.2 56.1 17.7 59.5 20.5 59.5H45.5L39.5 89.2C38.8 92.8 43.3 94.6 45.7 91.8L82.5 46.5C84.2 44.4 82.7 41 80 41H55L62.5 11.4C63.3 8 59.2 6.4 57 9Z",
        ],
        holes: [],
      },
      wine: {
        solids: [
          "M29 12H71C73.2 12 75 13.8 74.9 16L74 33C73.2 46.5 63.6 57.2 50 58C36.4 57.2 26.8 46.5 26 33L25.1 16C25 13.8 26.8 12 29 12Z",
          rr(45, 54, 10, 29, 4),
          rr(29, 80, 42, 10, 5),
        ],
        holes: [rr(35, 31, 30, 5.5, 2.75)],
      },
      scales: {
        solids: [
          rr(45.5, 16, 9, 66, 4.5),
          rr(28, 79, 44, 11, 5.5),
          circ(50, 15, 7),
          rr(16, 23, 68, 8.5, 4.25),
          rr(21, 31, 5, 22, 2.5),
          "M10 53H37C37 61 31 67 23.5 67C16 67 10 61 10 53Z",
          rr(74, 31, 5, 22, 2.5),
          "M63 53H90C90 61 84 67 76.5 67C69 67 63 61 63 53Z",
        ],
        holes: [],
      },
      gift: {
        solids: [
          "M48 31C48 19 36 11 27 16C20 20 23 31 35 31H48Z",
          "M52 31C52 19 64 11 73 16C80 20 77 31 65 31H52Z",
          rr(12, 30, 76, 17, 7),
          rr(17, 50, 66, 39, 9),
        ],
        holes: [rr(45, 56, 10, 26, 4)],
      },
      pizza: {
        solids: [
          "M15 27C28 11 72 11 85 27C88.5 31.3 87.5 37.8 83 41.2L54.8 87.2C52.6 90.8 47.4 90.8 45.2 87.2L17 41.2C12.5 37.8 11.5 31.3 15 27Z",
        ],
        holes: [circ(41, 38, 6.2), circ(60, 42, 6.0), circ(49, 60, 5.6)],
      },
    };

    if (key === "mark") {
      return {
        solids: [CONFIG.markPath],
        holes: [],
        viewBox: CONFIG.markViewBox || 100,
        useEvenOdd: true,
        isMark: true,
      };
    }
    const aliases: Record<string, string> = {
      "plate-and-fork": "plate",
      "plate_fork": "plate",
      "plate and fork": "plate",
      "dining": "plate",
      "mic": "microphone",
      "subtitles": "captions",
      "color": "palette",
      "colour": "palette",
      "sparkle": "mark",
      "lightning": "bolt",
      "checkmark": "check",
      "shopping": "cart",
      "flight": "plane",
      "car": "taxi",
      "cab": "taxi",
      "wine glass": "wine",
      "wine-glass": "wine",
      "wine_glass": "wine",
      "balance": "scales",
      "justice": "scales",
      "present": "gift",
      "pizza slice": "pizza",
      "pizza-slice": "pizza",
      "pizza_slice": "pizza",
    };
    const resolved = lib[key] ? key : aliases[key] || "mark";
    if (resolved === "mark") {
      return {
        solids: [CONFIG.markPath],
        holes: [],
        viewBox: CONFIG.markViewBox || 100,
        useEvenOdd: true,
        isMark: true,
      };
    }
    const entry = lib[resolved];
    return { solids: entry.solids, holes: entry.holes, viewBox: 100, useEvenOdd: entry.useEvenOdd };
  };

  // -------------------------------------------------------------------------
  // Exact 2D Signed Distance Field generator (union/hole or evenodd scanline + nearest outline piece)
  // Encoded as full 32-bit FloatType RGBA DataTexture with NearestFilter + manual 4-tap bilinear
  // interpolation in GLSL `sampleSdf` — zero 8-bit quantization ridges and 100% WebGL-portable!
  // -------------------------------------------------------------------------
  const buildIconSdfTexture = (name: string, size: number): DataTexture => {
    const def = getIconDef(name);
    const vb = parseViewBox(def.viewBox);
    const yFlipTop = vb.minY + vb.h;
    const solidLoops: [number, number][][] = [];
    const holeLoops: [number, number][][] = [];
    let minX = 1e9, maxX = -1e9, minY = 1e9, maxY = -1e9;
    const trackBounds = (flipped: [number, number][]) => {
      for (let k = 0; k < flipped.length; k++) {
        const px = flipped[k][0], py = flipped[k][1];
        if (px < minX) minX = px;
        if (px > maxX) maxX = px;
        if (py < minY) minY = py;
        if (py > maxY) maxY = py;
      }
    };
    for (const d of def.solids) {
      for (const sp of parseSubpaths(d)) {
        const flipped: [number, number][] = sp.map(([x, y]) => [x, yFlipTop - y]);
        solidLoops.push(flipped);
        trackBounds(flipped);
      }
    }
    for (const d of def.holes) {
      for (const sp of parseSubpaths(d)) {
        const flipped: [number, number][] = sp.map(([x, y]) => [x, yFlipTop - y]);
        holeLoops.push(flipped);
        trackBounds(flipped);
      }
    }

    // Center & fit icon cleanly inside [-0.74 .. +0.74] of [-1 .. +1] SDF domain
    // Leaves generous padding (~0.26) around every icon so rays never clip the SDF border!
    const cx = (minX + maxX) * 0.5;
    const cy = (minY + maxY) * 0.5;
    const span = Math.max(maxX - minX, maxY - minY, 1);
    const worldScale = (0.74 * 2.0) / span; // icon covers [-0.74..0.74] inside [-1..1] UV box

    const normPt = ([x, y]: [number, number]): [number, number] => [
      (((x - cx) * worldScale) * 0.5 + 0.5) * size,
      (((y - cy) * worldScale) * 0.5 + 0.5) * size,
    ];
    const normSolidLoops: [number, number][][] = solidLoops.map((sp) => sp.map(normPt));
    const normHoleLoops: [number, number][][] = holeLoops.map((sp) => sp.map(normPt));

    // 1. Scanline rasterization:
    //    - user `mark` / concentric `coin` use single-pass evenodd
    //    - multi-part built-in icons union each solid loop, then subtract each hole loop
    const inside = new Uint8Array(size * size);
    const crossings: number[] = [];
    const fillLoopsEvenOdd = (loops: [number, number][][], val: number) => {
      if (loops.length === 0) return;
      for (let y = 0; y < size; y++) {
        const py = y + 0.5;
        crossings.length = 0;
        for (let li = 0; li < loops.length; li++) {
          const sp = loops[li];
          const m = sp.length;
          for (let j = 0, k = m - 1; j < m; k = j++) {
            const y0 = sp[k][1];
            const y1 = sp[j][1];
            if ((y0 <= py && y1 > py) || (y1 <= py && y0 > py)) {
              const x0 = sp[k][0];
              const x1 = sp[j][0];
              crossings.push(x0 + ((py - y0) / (y1 - y0)) * (x1 - x0));
            }
          }
        }
        if (crossings.length < 2) continue;
        crossings.sort((a, b) => a - b);
        const rowOff = y * size;
        for (let c = 0; c + 1 < crossings.length; c += 2) {
          const xStart = Math.max(0, Math.ceil(crossings[c] - 0.5));
          const xEnd = Math.min(size - 1, Math.floor(crossings[c + 1] - 0.5));
          for (let x = xStart; x <= xEnd; x++) {
            inside[rowOff + x] = val;
          }
        }
      }
    };

    if (def.useEvenOdd) {
      fillLoopsEvenOdd(normSolidLoops, 1);
    } else {
      for (let li = 0; li < normSolidLoops.length; li++) {
        fillLoopsEvenOdd([normSolidLoops[li]], 1);
      }
      for (let li = 0; li < normHoleLoops.length; li++) {
        fillLoopsEvenOdd([normHoleLoops[li]], 0);
      }
    }

    // 2. Real distance to the outline. Each pixel holds the index of its nearest outline piece and offers it to
    //    its neighbours in two sweeps. (Distances between pixel centres move in whole steps, and the bevel
    //    light shows every step as a ridge.)
    const segs: number[] = []; // ax, ay, bx, by
    const at = (x: number, y: number) =>
      inside[clamp(Math.floor(y), 0, size - 1) * size + clamp(Math.floor(x), 0, size - 1)];
    for (const sp of def.useEvenOdd ? normSolidLoops : normSolidLoops.concat(normHoleLoops)) {
      for (let j = 0, k = sp.length - 1; j < sp.length; k = j++) {
        const dx = sp[j][0] - sp[k][0];
        const dy = sp[j][1] - sp[k][1];
        const len = Math.hypot(dx, dy);
        const n = Math.max(1, Math.ceil(len));
        for (let q = 0; q < n && len > 0; q++) {
          const ax = sp[k][0] + (dx * q) / n;
          const ay = sp[k][1] + (dy * q) / n;
          const bx = ax + dx / n;
          const by = ay + dy / n;
          // Pieces inside a union of parts are not outline: both sides are filled
          const mx = (ax + bx) / 2;
          const my = (ay + by) / 2;
          const nx = -dy / len;
          const ny = dx / len;
          if (def.useEvenOdd || at(mx + nx, my + ny) !== at(mx - nx, my - ny)) segs.push(ax, ay, bx, by);
        }
      }
    }
    const near = new Int32Array(size * size);
    const dist = new Float32Array(size * size);
    near.fill(-1);
    dist.fill(1e6);
    const offer = (x: number, y: number, s: number) => {
      if (s < 0 || x < 0 || y < 0 || x >= size || y >= size) return;
      const px = x + 0.5 - segs[s];
      const py = y + 0.5 - segs[s + 1];
      const vx = segs[s + 2] - segs[s];
      const vy = segs[s + 3] - segs[s + 1];
      const u = clamp((px * vx + py * vy) / (vx * vx + vy * vy), 0, 1);
      const d = Math.hypot(px - u * vx, py - u * vy);
      const o = y * size + x;
      if (d < dist[o]) {
        dist[o] = d;
        near[o] = s;
      }
    };
    for (let s = 0; s < segs.length; s += 4) {
      const x = Math.floor((segs[s] + segs[s + 2]) / 2);
      const y = Math.floor((segs[s + 1] + segs[s + 3]) / 2);
      for (let k = 0; k < 9; k++) offer(x + (k % 3) - 1, y + Math.floor(k / 3) - 1, s);
    }
    for (const dir of [1, -1]) {
      for (let r = 0; r < size; r++) {
        const y = dir === 1 ? r : size - 1 - r;
        const back = y - dir;
        if (back >= 0 && back < size) {
          for (let x = 0; x < size; x++) {
            for (let k = -1; k <= 1; k++) if (x + k >= 0 && x + k < size) offer(x, y, near[back * size + x + k]);
          }
        }
        for (let x = 1; x < size; x++) offer(x, y, near[y * size + x - 1]);
        for (let x = size - 2; x >= 0; x--) offer(x, y, near[y * size + x + 1]);
      }
    }

    // Convert pixels to world units inside [-1..1] box (span 2.0 / size)
    const pxToWorld = 2.0 / size;
    const dilate = def.isMark ? (CONFIG.markDilate || 0) : 0;
    const rgba = new Float32Array(size * size * 4);
    for (let i = 0; i < size * size; i++) {
      // Signed distance: positive outside, negative inside
      const sd = (inside[i] === 1 ? -dist[i] : dist[i]) * pxToWorld - dilate;
      const o4 = i * 4;
      rgba[o4] = sd;
      rgba[o4 + 1] = sd;
      rgba[o4 + 2] = sd;
      rgba[o4 + 3] = 1.0;
    }

    const tex = new DataTexture(rgba, size, size, RGBAFormat, FloatType);
    tex.minFilter = NearestFilter;
    tex.magFilter = NearestFilter;
    tex.unpackAlignment = 1;
    tex.needsUpdate = true;
    return tex;
  };

  // -------------------------------------------------------------------------
  // Deterministic Outfit text width estimator
  // -------------------------------------------------------------------------
  const estimateTextWidth = (text: string, fontSize: number): number => {
    const widths: Record<string, number> = {
      " ": 0.25, "!": 0.24, "'": 0.20, ",": 0.22, ".": 0.22, "-": 0.34,
      ":": 0.24, "?": 0.46, "/": 0.36, "&": 0.62,
      i: 0.21, l: 0.21, j: 0.22, t: 0.31, f: 0.29, r: 0.33,
      I: 0.23, J: 0.41, L: 0.48, F: 0.50, E: 0.53, T: 0.51,
      m: 0.80, w: 0.72, M: 0.80, W: 0.86, O: 0.73, Q: 0.74, G: 0.69, C: 0.65, D: 0.66,
      a: 0.55, b: 0.56, c: 0.48, d: 0.56, e: 0.53, g: 0.56, h: 0.54, k: 0.49,
      n: 0.54, o: 0.56, p: 0.56, q: 0.56, s: 0.45, u: 0.54, v: 0.48, x: 0.48, y: 0.48, z: 0.45,
      A: 0.62, B: 0.58, H: 0.65, K: 0.57, N: 0.67, P: 0.55, R: 0.58, S: 0.54,
      U: 0.64, V: 0.60, X: 0.59, Y: 0.56, Z: 0.55,
      "0": 0.56, "1": 0.36, "2": 0.52, "3": 0.52, "4": 0.56, "5": 0.52,
      "6": 0.54, "7": 0.48, "8": 0.54, "9": 0.54,
    };
    const lines = text.split("\n");
    let maxW = 0;
    for (let li = 0; li < lines.length; li++) {
      const line = lines[li];
      let total = 0;
      for (let i = 0; i < line.length; i++) {
        total += widths[line[i]] ?? 0.54;
      }
      if (total > maxW) maxW = total;
    }
    const wtScale = 1 + Math.max(0, (CONFIG.fontWeight || 300) - 300) * 0.00032;
    return maxW * fontSize * wtScale;
  };

  // -------------------------------------------------------------------------
  // Resolve timeline state at current `time`
  // -------------------------------------------------------------------------
  const beats: BeatConfig[] = CONFIG.beats.length ? CONFIG.beats : [{ at: 0, icon: "mark", text: "" }];
  const nBeats = beats.length;
  const loopWipeAt = CONFIG.loopWipeAt;
  const hasLoopWipe = loopWipeAt !== null && loopWipeAt !== undefined;
  const loopWipeDur = Math.max(0.05, CONFIG.loopWipeDur ?? 0.42);
  const inLoopWipe = hasLoopWipe && time >= (loopWipeAt as number);
  const loopWipeRaw = inLoopWipe ? clamp((time - (loopWipeAt as number)) / loopWipeDur, 0, 1) : 0;

  let prevIdx = 0;
  let currIdx = 0;
  let morphRaw = 1.0;
  let inMorph = false;
  let activeMorphD = CONFIG.morphDuration;

  for (let i = 1; i < nBeats; i++) {
    const t0 = beats[i].at;
    if (time >= t0) {
      prevIdx = i - 1;
      currIdx = i;
      const bm = beats[i].morphDuration ?? CONFIG.morphDuration;
      activeMorphD = bm;
      const u = (time - t0) / bm;
      if (u < 1.0) {
        morphRaw = clamp(u, 0, 1);
        inMorph = true;
      } else {
        morphRaw = 1.0;
        inMorph = false;
      }
    }
  }
  const morphD = activeMorphD;

  // Smooth morph progress: 0.0 during hold before change, smooth 0->1 across morph, 1.0 after change.
  // IDENTICAL render path at w=0, w=0.5, w=1 — mathematically ZERO jump!
  const morphW = inMorph ? easeInOutSine(morphRaw) : 1.0;
  const effPrevIdx = inLoopWipe ? nBeats - 1 : prevIdx;
  const effCurrIdx = inLoopWipe ? 0 : currIdx;

  const prevPal = resolvePalette(beats[effPrevIdx], effPrevIdx);
  const currPal = resolvePalette(beats[effCurrIdx], effCurrIdx);
  const palBlend = inLoopWipe
    ? smoothstep(0.0, 0.90, loopWipeRaw)
    : inMorph
      ? smoothstep(0.12, 0.88, morphW)
      : 1.0;
  const activePal = lerpColorArr(prevPal, currPal, palBlend);

  // Rotation & subtle kinetic stretch across morph (gentle: true skips the 180° half turn & mirror)
  let rotX = 0;
  let rotY = 0;
  let rotZ = 0;
  let scalePop = 1.0;
  let stretchX = 1.0;
  let stretchY = 1.0;
  let sheenSweep = 0;
  const morphEnv = inMorph ? Math.sin(morphRaw * Math.PI) : 0.0;
  const isGentleMorph = inMorph && !!beats[currIdx].gentle;
  const uMirrorB = isGentleMorph ? 0.0 : 1.0;

  if (inMorph) {
    if (isGentleMorph) {
      rotY = morphEnv * 0.14;
      rotX = morphEnv * 0.06;
      rotZ = morphEnv * 0.05;
      scalePop = lerp(1.0, 0.95, morphEnv * morphEnv);
      stretchX = 1.0 + morphEnv * 0.05;
      stretchY = 1.0 - morphEnv * 0.03;
      sheenSweep = Math.sin(morphRaw * Math.PI * 2.0) * 0.85;
    } else {
      const spinDir = currIdx % 2 === 0 ? 1.0 : -1.0;
      rotY = spinDir * easeInOutSine(morphRaw) * Math.PI;
      // Slight tilted overshoot along Z & X during the blend (~200° effective arc!)
      rotX = morphEnv * 0.34;
      rotZ = morphEnv * 0.38 * spinDir;
      // Kinetic stretch along movement direction + keep volume plump!
      scalePop = lerp(1.0, 0.90, morphEnv * morphEnv);
      stretchX = 1.0 + morphEnv * 0.14;
      stretchY = 1.0 - morphEnv * 0.07;
      // Continuous sheen sweep: exact 0.0 at morphRaw=0 and morphRaw=1 (zero jump!)
      sheenSweep = Math.sin(morphRaw * Math.PI * 2.0) * 1.25;
    }
  } else {
    const settledAt = beats[currIdx].at + (currIdx > 0 ? morphD : 0);
    const holdLocalT = Math.max(0, time - settledAt);
    const nextAt = currIdx + 1 < nBeats ? beats[currIdx + 1].at : CONFIG.duration + 10;
    const endCutoff = hasLoopWipe && currIdx === nBeats - 1
      ? Math.max(0, (loopWipeAt as number) - time)
      : nextAt - time;
    // Smoothly ramp breathing & sheen in from 0 after landing and back to 0 before next morph / loop wipe!
    const holdEnv = smoothstep(0.0, 0.32, holdLocalT) * smoothstep(0.0, 0.28, endCutoff);
    rotY = Math.sin(holdLocalT * 1.55) * 0.095 * holdEnv;
    rotX = Math.cos(holdLocalT * 1.15 - 0.4) * 0.045 * holdEnv;
    rotZ = Math.sin(holdLocalT * 0.90) * 0.020 * holdEnv;
    scalePop = 1.0 + Math.sin(holdLocalT * 1.85) * 0.015 * holdEnv;
    sheenSweep = Math.sin(holdLocalT * 1.65) * 1.10 * holdEnv;
  }

  // Opening: starts right on the warm glow + mark (seamless loop from ending!), glides through narrow tilted slice (always visible!) into full icon + pill
  let introPillReveal = 1.0;
  let extraGlowBoost = 1.0;
  let extraGlowWide = 1.0;
  if (CONFIG.hasIntro && time < CONFIG.introPillAt + 0.55) {
    if (time < 0.25) {
      // Frame 0 already shows the full warm glow & mark — zero black jump, loops seamlessly from last frame!
      const u = easeInOutSine(time / 0.25);
      scalePop = lerp(1.0, 1.04, u);
      rotY = lerp(0.0, 0.06, u);
      rotX = lerp(0.0, 0.03, u);
      rotZ = lerp(0.0, -0.02, u);
      extraGlowBoost = lerp(1.05, 1.18, u);
      extraGlowWide = lerp(1.10, 1.14, u);
    } else if (time < 0.88) {
      // Narrow tilted edge-on slice inside soft glow (gentle enough for thin/wide custom marks!)
      const u = (time - 0.25) / 0.63;
      const sliceEnv = Math.sin(u * Math.PI);
      rotY = lerp(0.06, 0.0, u) + sliceEnv * 0.94;
      rotZ = lerp(-0.02, 0.0, u) - sliceEnv * 0.30;
      rotX = lerp(0.03, 0.0, u) + sliceEnv * 0.14;
      scalePop = lerp(1.04, 0.86, sliceEnv * 0.85);
      extraGlowBoost = lerp(1.18, 1.28, sliceEnv);
      extraGlowWide = lerp(1.14, 1.18, sliceEnv);
    } else if (time < CONFIG.introPillAt) {
      // Smooth continuous bloom straight into full icon (NO gap, NO tiny vanish!)
      const u = easeInOutSine((time - 0.88) / Math.max(0.05, CONFIG.introPillAt - 0.88));
      scalePop = lerp(1.04, 1.0, u);
      rotY = Math.sin(u * Math.PI) * -0.10;
      rotX = Math.sin(u * Math.PI) * 0.04;
      rotZ = 0.0;
      extraGlowBoost = lerp(1.18, 1.0, u);
      extraGlowWide = lerp(1.14, 1.0, u);
    } else {
      const u = easeOutCubic(clamp((time - CONFIG.introPillAt) / 0.50, 0, 1));
      scalePop = 1.0;
      rotY = 0.0;
      rotX = 0.0;
      rotZ = 0.0;
      extraGlowBoost = 1.0;
      extraGlowWide = 1.0;
      sheenSweep = Math.sin(u * Math.PI) * 0.85;
    }
    introPillReveal = smoothstep(CONFIG.introPillAt, CONFIG.introPillAt + 0.34, time);
  }

  // Outro: clean seamless LOOP back into frame 0!
  // Text fades completely FIRST (outroPillFadeAt .. +0.13), THEN pill shrinks & fades (outroShrinkAt .. +0.28).
  const shrinkAt = CONFIG.outroShrinkAt ?? (CONFIG.outroPillFadeAt + 0.12);
  let outroTextAlpha = 1.0;
  let outroPillAlpha = 1.0;
  let outroGlowFade = 1.0;
  if (CONFIG.hasOutro && time >= CONFIG.outroPillFadeAt) {
    outroTextAlpha = 1.0 - smoothstep(CONFIG.outroPillFadeAt, CONFIG.outroPillFadeAt + 0.13, time);
    outroPillAlpha = 1.0 - smoothstep(shrinkAt, shrinkAt + 0.28, time);
    const ou = easeInOutSine(clamp((time - CONFIG.outroPillFadeAt) / Math.max(0.15, CONFIG.duration - CONFIG.outroPillFadeAt), 0, 1));
    // Smoothly converge pose, scale, sheen & wide glow to exact frame-0 values so the reel loops seamlessly!
    scalePop = lerp(scalePop, 1.0, ou);
    rotY = lerp(rotY, 0.0, ou);
    rotX = lerp(rotX, 0.0, ou);
    rotZ = lerp(rotZ, 0.0, ou);
    sheenSweep = lerp(sheenSweep, 0.0, ou);
    extraGlowBoost = lerp(extraGlowBoost, 1.05, ou);
    extraGlowWide = lerp(extraGlowWide, 1.10, ou);
    outroGlowFade = 1.0;
  }

  // Rest beat ("Done!") & optional markScale (when loopWipeAt runs, return smoothly to beat 0's size)
  const prevRest = beats[prevIdx].rest ? 1 : 0;
  const currRest = beats[currIdx].rest ? 1 : 0;
  const baseRestMix = inMorph ? lerp(prevRest, currRest, smoothstep(0.28, 0.72, morphRaw)) : currRest;
  const firstRest = beats[0].rest ? 1 : 0;
  const restMix = inLoopWipe
    ? lerp(baseRestMix, firstRest, smoothstep(0.0, loopWipeDur, time - (loopWipeAt as number)))
    : baseRestMix;
  const restScaleBoost = 1.0 + 0.04 * restMix;
  const prevMarkSc = beats[effPrevIdx].icon.toLowerCase().trim() === "mark" ? (CONFIG.markScale ?? 1.0) : 1.0;
  const currMarkSc = beats[effCurrIdx].icon.toLowerCase().trim() === "mark" ? (CONFIG.markScale ?? 1.0) : 1.0;
  const markScaleBoost = inLoopWipe
    ? lerp(prevMarkSc, currMarkSc, smoothstep(0.0, loopWipeDur, time - (loopWipeAt as number)))
    : inMorph
      ? lerp(prevMarkSc, currMarkSc, morphW)
      : currMarkSc;

  // -------------------------------------------------------------------------
  // Responsive layout metrics (1:1, 9:16 phone safe zone 8–86% W / 12–78% H, 16:9)
  // -------------------------------------------------------------------------
  const unit = Math.min(width, height);
  const isPortrait = height > width * 1.15;
  const isWide = width > height * 1.25;

  const iconTargetPx = (isPortrait ? width * 0.52 : unit * 0.34) * CONFIG.iconScale * restScaleBoost * markScaleBoost;
  const iconCenterYFrac = isPortrait ? 0.365 : isWide ? 0.405 : 0.402;
  const pillBaseTopFrac = isPortrait ? 0.512 : isWide ? 0.542 : 0.538;
  const oneLineH = Math.round(isPortrait ? width * 0.160 : unit * (isWide ? 0.19 : 0.20));
  const twoLineH = Math.round(isPortrait ? width * 0.240 : unit * (isWide ? 0.27 : 0.28));
  const pillRadius = Math.round(oneLineH * 0.5);
  const baseFontSize = isPortrait ? width * 0.078 : unit * (isWide ? 0.065 : 0.067);
  const sidePad = isPortrait ? width * 0.055 : unit * 0.082;
  // 9:16 safe zone: centered 0.72 W spans 14%–86% (strictly inside 8%–86% TikTok/Reels safe zone)
  const maxPillW = width * (isPortrait ? 0.72 : isWide ? 0.62 : 0.86);

  const fitPill = (txt: string) => {
    const isTwoLine = txt.includes("\n");
    const h = isTwoLine ? twoLineH : oneLineH;
    const rawW = estimateTextWidth(txt, baseFontSize) + sidePad * 2;
    const minW = Math.max(oneLineH * 1.98, unit * 0.36);
    if (rawW <= maxPillW) {
      return { w: Math.max(minW, rawW), h, fs: baseFontSize };
    }
    const avail = Math.max(120, maxPillW - sidePad * 2);
    const scale = avail / Math.max(1, estimateTextWidth(txt, baseFontSize));
    return { w: maxPillW, h, fs: Math.max(width * 0.05, baseFontSize * scale) };
  };

  const prevPill = fitPill(beats[effPrevIdx].text);
  const currPill = fitPill(beats[effCurrIdx].text);

  let pillW = currPill.w;
  let pillHeight = currPill.h;
  if (inLoopWipe) {
    const wu = springOut(clamp(loopWipeRaw / 0.92, 0, 1), 10.2, 0.68);
    pillW = lerp(prevPill.w, currPill.w, wu);
    pillHeight = lerp(prevPill.h, currPill.h, wu);
  } else if (inMorph) {
    const wu = clamp((morphRaw - 0.10) / 0.84, 0, 1);
    const sp = springOut(wu, 9.8, 0.62);
    pillW = lerp(prevPill.w, currPill.w, sp);
    pillHeight = lerp(prevPill.h, currPill.h, sp);
  }
  if (CONFIG.hasIntro && time < CONFIG.introPillAt + 0.5) {
    const iu = clamp((time - CONFIG.introPillAt) / 0.45, 0, 1);
    pillW = lerp(oneLineH * 0.92, currPill.w, springOut(iu, 10.5, 0.62));
  }
  if (CONFIG.hasOutro && time >= shrinkAt) {
    const ou = smoothstep(shrinkAt, shrinkAt + 0.28, time);
    pillW = lerp(pillW, oneLineH * 0.95, ou);
  }

  const bobPx = hasLoopWipe
    ? Math.sin((time / Math.max(0.1, CONFIG.duration)) * Math.PI * 2.0 * Math.max(1, Math.round(CONFIG.duration / 4.65))) * unit * 0.005
    : Math.sin(time * 1.35) * unit * 0.005;
  const pillTop = height * pillBaseTopFrac + bobPx * 0.35 + restMix * unit * 0.006;
  const iconCenterY = height * iconCenterYFrac + bobPx;

  // Feathered L->R text wipe choreography inside the pill
  const wipeActive = inMorph || inLoopWipe;
  const wipeU = inLoopWipe ? loopWipeRaw : morphRaw;
  let oldTextOpacity = 0;
  let oldTextMask = "linear-gradient(90deg, #000 100%, transparent 100%)";
  let oldTextX = 0;
  let oldTextBlur = 0;

  let newTextOpacity = 1;
  let newTextMask = "linear-gradient(90deg, #000 100%, transparent 100%)";
  let newTextX = 0;
  let newTextBlur = 0;

  if (wipeActive) {
    const outU = clamp((wipeU - 0.03) / 0.35, 0, 1);
    const outCut = lerp(-20, 122, easeInCubic(outU));
    oldTextOpacity = 1 - smoothstep(0.08, 0.38, wipeU);
    oldTextMask = `linear-gradient(90deg, transparent ${outCut - 26}%, #000 ${outCut + 4}%)`;
    oldTextX = -unit * 0.016 * easeInCubic(outU);
    oldTextBlur = outU * 3.6;

    const inU = clamp((wipeU - 0.32) / 0.52, 0, 1);
    const inCut = lerp(-18, 124, easeOutCubic(inU));
    newTextOpacity = smoothstep(0.30, 0.54, wipeU);
    newTextMask = `linear-gradient(90deg, #000 ${inCut - 24}%, transparent ${inCut + 6}%)`;
    newTextX = unit * 0.018 * (1 - easeOutCubic(inU));
    newTextBlur = (1 - easeOutCubic(inU)) * 3.2;
  } else if (CONFIG.hasIntro && time < CONFIG.introPillAt + 0.55) {
    const inU = clamp((time - CONFIG.introPillAt - 0.04) / 0.44, 0, 1);
    const inCut = lerp(-18, 124, easeOutCubic(inU));
    newTextOpacity = smoothstep(CONFIG.introPillAt, CONFIG.introPillAt + 0.24, time);
    newTextMask = `linear-gradient(90deg, #000 ${inCut - 24}%, transparent ${inCut + 6}%)`;
    newTextX = unit * 0.012 * (1 - easeOutCubic(inU));
    newTextBlur = (1 - easeOutCubic(inU)) * 2.4;
  }

  // -------------------------------------------------------------------------
  // Build SDF DataTextures (only 1 texture during hold, 2 during active morph!)
  // -------------------------------------------------------------------------
  const sdfSize = CONFIG.sdfSize;
  const texA = buildIconSdfTexture(beats[inMorph ? prevIdx : currIdx].icon, sdfSize);
  const texB = inMorph ? buildIconSdfTexture(beats[currIdx].icon, sdfSize) : texA;
  const uMorphVal = inMorph ? morphW : 0.0;

  // Compute screen-space center & scale of the SDF quad in NDC-like units
  // Inside our fullscreen quad, uv in [0,1]x[0,1] maps to pixel coords relative to iconCenterY.
  const iconWorldHalf = (iconTargetPx * 0.5) / 0.74; // SDF icon occupies ±0.74 inside ±1.0 box

  const vertQuad = `
    varying vec2 vUv;
    void main() {
      vUv = uv;
      gl_Position = vec4(position.xy, 0.0, 1.0);
    }
  `;

  const fragRayMarch = `
    precision highp float;
    uniform sampler2D uSdfA;
    uniform sampler2D uSdfB;
    uniform float uSdfSize;
    uniform float uMorph;
    uniform float uMirrorB;
    uniform float uDropAmt;
    uniform vec2 uRes;
    uniform vec2 uCenter;
    uniform float uIconPx;
    uniform vec3 uRot;
    uniform vec3 uScale;
    uniform float uSeedA;
    uniform float uSeedB;
    uniform float uSheenX;
    uniform vec3 uPalATL;
    uniform vec3 uPalATR;
    uniform vec3 uPalABL;
    uniform vec3 uPalABR;
    uniform vec3 uPalBTL;
    uniform vec3 uPalBTR;
    uniform vec3 uPalBBL;
    uniform vec3 uPalBBR;
    varying vec2 vUv;

    // Exact manual 4-tap bilinear interpolation over 32-bit float SDF DataTexture
    // (100% immune to OES_texture_float_linear availability & zero 8-bit quantization ridges!)
    float fetchTexel(sampler2D tex, vec2 ij) {
      vec2 uv = (clamp(ij, vec2(0.0), vec2(uSdfSize - 1.0)) + 0.5) / uSdfSize;
      return texture2D(tex, uv).r;
    }

    float sampleSdf(sampler2D tex, vec2 p) {
      vec2 uv = p * 0.5 + 0.5;
      if (uv.x < 0.015 || uv.x > 0.985 || uv.y < 0.015 || uv.y > 0.985) {
        return length(max(abs(p) - vec2(0.97), 0.0)) + 0.22;
      }
      vec2 fcoord = uv * uSdfSize - 0.5;
      vec2 i0 = floor(fcoord);
      vec2 f = fcoord - i0;
      float d00 = fetchTexel(tex, i0);
      float d10 = fetchTexel(tex, i0 + vec2(1.0, 0.0));
      float d01 = fetchTexel(tex, i0 + vec2(0.0, 1.0));
      float d11 = fetchTexel(tex, i0 + vec2(1.0, 1.0));
      return mix(mix(d00, d10, f.x), mix(d01, d11, f.x), f.y);
    }

    float smin(float a, float b, float k) {
      float h = max(k - abs(a - b), 0.0) / max(k, 0.0001);
      return min(a, b) - h * h * k * 0.25;
    }

    mat3 rotXMat(float a) {
      float c = cos(a), s = sin(a);
      return mat3(1.0, 0.0, 0.0,  0.0, c, -s,  0.0, s, c);
    }
    mat3 rotYMat(float a) {
      float c = cos(a), s = sin(a);
      return mat3(c, 0.0, s,  0.0, 1.0, 0.0,  -s, 0.0, c);
    }
    mat3 rotZMat(float a) {
      float c = cos(a), s = sin(a);
      return mat3(c, -s, 0.0,  s, c, 0.0,  0.0, 0.0, 1.0);
    }

    mat3 transpose3(mat3 m) {
      return mat3(
        m[0][0], m[1][0], m[2][0],
        m[0][1], m[1][1], m[2][1],
        m[0][2], m[1][2], m[2][2]
      );
    }

    vec3 samplePal(vec2 p, vec3 tl, vec3 tr, vec3 bl, vec3 br) {
      vec2 uv = clamp((p / 0.74) * 0.5 + 0.5, 0.0, 1.0);
      vec3 top = mix(tl, tr, smoothstep(0.05, 0.95, uv.x));
      vec3 bot = mix(bl, br, smoothstep(0.05, 0.95, uv.x));
      return mix(bot, top, smoothstep(0.05, 0.95, uv.y));
    }

    // Returns (3D signed distance, local blend factor wLocal)
    vec2 mapField(vec3 pObj) {
      vec2 pA = pObj.xy;
      // Mirror B horizontally during full 180 deg Y rotation so B lands right-side-up (skip when gentle: true)
      vec2 pB = vec2((uMorph > 0.0001 && uMirrorB > 0.5) ? -pObj.x : pObj.x, pObj.y);

      float dA = sampleSdf(uSdfA, pA);
      float dB = uMorph > 0.0001 ? sampleSdf(uSdfB, pB) : dA;

      // Uneven noisy timing offset per point so limbs melt at different times (exact 0 at morph endpoints!)
      float env = sin(uMorph * 3.14159265);
      float n1 = sin(pObj.x * 2.8 + pObj.y * 2.3 + uSeedA) * 0.5 + 0.5;
      float n2 = cos(pObj.x * 4.6 - pObj.y * 3.9 + uSeedB) * 0.5 + 0.5;
      float lag = (n1 * 0.65 + n2 * 0.35 - 0.5) * 0.36 * env;
      float wLocal = clamp(uMorph + lag, 0.0, 1.0);
      wLocal = wLocal * wLocal * (3.0 - 2.0 * wLocal);

      float dBlend = mix(dA, dB, wLocal);

      // Smooth union with a small lopsided moving drop in the middle third (prevents breaking apart, zero ball at holds!)
      float midMask = smoothstep(0.0, 0.36, uDropAmt);
      vec2 dropC = vec2(sin(uMorph * 6.283 + uSeedA) * 0.13, cos(uMorph * 4.8 + uSeedB) * 0.10) * uDropAmt;
      vec2 q = pObj.xy - dropC;
      float ang = atan(q.y, q.x);
      float asym = 0.075 * sin(ang * 2.0 + uSeedA + uMorph * 5.2) + 0.042 * cos(ang * 3.0 - uSeedB + uMorph * 3.8);
      float dDrop = length(q * vec2(0.88, 1.12)) - (0.35 + asym) * uDropAmt;
      float dDropGated = dDrop + (1.0 - smoothstep(0.04, 0.38, uDropAmt)) * 1.4;
      float d2 = midMask > 0.001 ? mix(dBlend, smin(dBlend, dDropGated, 0.32), midMask) : dBlend;

      // Gentle area-preserving plumpness during morph
      d2 -= 0.036 * uDropAmt;

      // Pillowed 3D rounded extrusion from distance field (-d2):
      float halfThick = 0.16 + 0.10 * uDropAmt;
      float rBevel = 0.105;
      // Extra dome inflation on interior faces so holds read as juicy wet pillows (zero slope kink at cap!)
      float tDome = clamp(-d2 / 0.30, 0.0, 1.0);
      float dome = 0.072 * (1.0 - pow(1.0 - tDome, 1.6));
      vec2 w2 = vec2(d2 + rBevel, abs(pObj.z) - (halfThick + dome - rBevel));
      float d3 = min(max(w2.x, w2.y), 0.0) + length(max(w2, 0.0)) - rBevel;
      return vec2(d3, wLocal);
    }

    vec3 calcNormal(vec3 p) {
      float eStep = 2.0 * (2.0 / uSdfSize);
      vec2 e = vec2(eStep, -eStep);
      return normalize(
        e.xyy * mapField(p + e.xyy).x +
        e.yyx * mapField(p + e.yyx).x +
        e.yxy * mapField(p + e.yxy).x +
        e.xxx * mapField(p + e.xxx).x
      );
    }

    void main() {
      // Pixel coordinates relative to icon center (Y up), normalized so 1.0 = half SDF box
      vec2 fragPx = vec2(vUv.x * uRes.x, (1.0 - vUv.y) * uRes.y);
      vec2 rel = vec2(fragPx.x - uCenter.x, uCenter.y - fragPx.y) / uIconPx;

      // Tight early-out bounding circle so empty black pixels exit immediately (<0.01 ms!)
      if (length(rel) > 1.38) {
        gl_FragColor = vec4(0.0);
        return;
      }

      // Inverse rotation matrix transforms rays into icon object space
      mat3 invRot = transpose3(rotZMat(uRot.z) * rotYMat(uRot.y) * rotXMat(uRot.x));
      // True pinhole perspective camera: ray passes through (rel.x, rel.y, 0) at exact target pixel scale!
      vec3 roW = vec3(0.0, 0.0, 4.2);
      vec3 rdW = normalize(vec3(rel, -4.2));

      // Scale object inversely for pop & kinetic stretch; dynamically scale ray t range so scaled icons NEVER clip past tMax!
      vec3 invSc = 1.0 / max(uScale, vec3(0.05));
      float maxInv = max(invSc.x, max(invSc.y, invSc.z));
      vec3 ro = (invRot * roW) * invSc;
      vec3 rd = normalize((invRot * rdW) * invSc);

      float camDist = length(ro);
      float boundR = 1.9;
      float t = max(0.0, camDist - boundR);
      float tMax = camDist + boundR;
      float hit = 0.0;
      float wHit = 0.0;
      vec3 p = ro;
      for (int i = 0; i < 48; i++) {
        p = ro + rd * t;
        vec2 m = mapField(p);
        if (m.x < 0.0014) {
          hit = 1.0;
          wHit = m.y;
          break;
        }
        t += max(m.x * 0.72, 0.0038 * maxInv);
        if (t > tMax) break;
      }

      if (hit < 0.5) {
        gl_FragColor = vec4(0.0);
        return;
      }

      // World-space view-aligned normal for exact approved wet blown-glass light model!
      vec3 nObj = calcNormal(p);
      mat3 fwdRot = rotZMat(uRot.z) * rotYMat(uRot.y) * rotXMat(uRot.x);
      vec3 N = normalize(fwdRot * nObj);
      vec3 V = normalize(-rdW);
      float ndv = clamp(dot(N, V), 0.0, 1.0);

      // Colors travel seamlessly with the points (exact match at uMorph=0 and uMorph=1!)
      vec2 pColA = p.xy;
      vec2 pColB = vec2((uMorph > 0.0001 && uMirrorB > 0.5) ? -p.x : p.x, p.y);
      vec3 cA = samplePal(pColA, uPalATL, uPalATR, uPalABL, uPalABR);
      vec3 cB = samplePal(pColB, uPalBTL, uPalBTR, uPalBBL, uPalBBR);
      vec3 baseCol = mix(cA, cB, smoothstep(0.0, 1.0, wHit));

      // Approved bright wet blown-glass lighting (lifted sky blues, sweeping white sheen, crisp Fresnel rim)
      vec3 lifted = mix(baseCol, pow(max(baseCol, vec3(0.001)), vec3(0.84)), 0.42);
      vec3 Lkey = normalize(vec3(-0.38, 0.72, 0.88));
      vec3 Lfill = normalize(vec3(0.58, -0.25, 0.78));
      vec3 Lrim = normalize(vec3(-0.15, 0.92, -0.20));

      float diffKey = max(dot(N, Lkey), 0.0);
      float diffFill = max(dot(N, Lfill), 0.0);
      float diffUp = max(dot(N, normalize(vec3(0.0, 1.0, 0.25))), 0.0);

      vec3 col = lifted * (0.76 + 0.34 * diffKey + 0.18 * diffFill + 0.14 * diffUp);

      // Broad glossy wet white sheen sliding smoothly across the curved pillow
      vec3 Lsweep = normalize(vec3(uSheenX * 0.78, 0.48 + 0.22 * cos(uSheenX), 0.82));
      float broadSheen = pow(max(dot(N, normalize(Lsweep + V)), 0.0), 12.5);
      col += mix(vec3(1.0), lifted * 1.12 + vec3(0.18), 0.34) * broadSheen * 0.28;

      // Diagonal sweeping glass ribbon glare
      vec2 gradUv = clamp((p.xy / 0.74) * 0.5 + 0.5, 0.0, 1.0);
      float diagPos = (gradUv.x - 0.5) * 1.35 + (gradUv.y - 0.5) * 0.65;
      float ribbon = exp(-pow((diagPos - uSheenX * 0.62) * 4.2, 2.0));
      col += mix(vec3(1.0), lifted + vec3(0.20), 0.28) * ribbon * (0.09 + 0.11 * ndv);

      // Crisp blown-glass specular streaks along rounded bevel shoulders
      float crisp1 = pow(max(dot(N, normalize(normalize(vec3(-0.56, 0.78, 0.52)) + V)), 0.0), 86.0);
      float crisp2 = pow(max(dot(N, normalize(normalize(vec3(0.68, -0.62, 0.50)) + V)), 0.0), 72.0);
      col += vec3(1.0, 0.995, 0.99) * crisp1 * 1.05;
      col += vec3(0.95, 0.985, 1.0) * crisp2 * 0.58;

      // Thin crisp bright Fresnel rim hugging outer contour
      float fresnel = pow(1.0 - ndv, 2.7);
      float rimBias = 0.56 + 0.44 * clamp(N.y * 0.65 - N.x * 0.25 + 0.28, 0.0, 1.0);
      col += mix(lifted * 1.15, vec3(1.0), 0.62) * fresnel * rimBias * 0.86;
      float edgeGlint = smoothstep(0.64, 0.92, 1.0 - ndv) * pow(max(dot(N, Lrim), 0.0) + 0.48, 2.0);
      col += vec3(1.0) * edgeGlint * 0.34;

      // Smooth bright rolloff
      col = col / (vec3(1.0) + max(vec3(0.0), col - vec3(0.88)) * 0.72);
      gl_FragColor = vec4(clamp(col, 0.0, 1.0), 1.0);
    }
  `;

  // Smooth drop mask active strictly in the middle third of the morph (0 at w=0 and w=1!)
  const dropAmt = inMorph ? Math.pow(Math.sin(morphRaw * Math.PI), 1.45) : 0.0;

  const mat = new ShaderMaterial({
    vertexShader: vertQuad,
    fragmentShader: fragRayMarch,
    transparent: true,
    uniforms: {
      uSdfA: { value: texA },
      uSdfB: { value: texB },
      uSdfSize: { value: sdfSize },
      uMorph: { value: uMorphVal },
      uMirrorB: { value: uMirrorB },
      uDropAmt: { value: dropAmt },
      uRes: { value: new Vector2(width, height) },
      uCenter: { value: new Vector2(width * 0.5, iconCenterY) },
      uIconPx: { value: iconWorldHalf * 1.0 },
      uRot: { value: [rotX, rotY, rotZ] },
      uScale: { value: [scalePop * stretchX, scalePop * stretchY, scalePop] },
      uSeedA: { value: prevIdx * 1.7 + 0.5 },
      uSeedB: { value: currIdx * 2.3 + 1.1 },
      uSheenX: { value: sheenSweep },
      uPalATL: { value: new Color((inMorph ? prevPal : currPal)[0]) },
      uPalATR: { value: new Color((inMorph ? prevPal : currPal)[1]) },
      uPalABL: { value: new Color((inMorph ? prevPal : currPal)[2]) },
      uPalABR: { value: new Color((inMorph ? prevPal : currPal)[3]) },
      uPalBTL: { value: new Color(currPal[0]) },
      uPalBTR: { value: new Color(currPal[1]) },
      uPalBBL: { value: new Color(currPal[2]) },
      uPalBBR: { value: new Color(currPal[3]) },
    },
  });

  // Ambient glow & pill rim colors derived straight from active palette
  const glowTL = activePal[0];
  const glowTR = activePal[1];
  const glowBL = activePal[2];
  const glowBR = activePal[3];
  const glowAvg = avgRgb(activePal);
  const pillAlpha = clamp(introPillReveal * outroPillAlpha, 0, 1);
  const glowPhase = hasLoopWipe
    ? Math.sin((time / Math.max(0.1, CONFIG.duration)) * Math.PI * 2.0 * Math.max(1, Math.round(CONFIG.duration / 3.14)))
    : Math.sin(time * 2.0);
  const glowStrength = clamp((0.95 + 0.08 * glowPhase) * extraGlowBoost * outroGlowFade, 0, 1.5);

  const pillLeft = (width - pillW) * 0.5;
  const glowWideEff = Math.min(extraGlowWide, 1.18);
  const glowBoxW = (isPortrait ? width * 1.18 : unit * 0.98) * glowWideEff;
  const glowBoxH = (isPortrait ? height * 0.58 : unit * 0.96) * glowWideEff;

  return (
    <div
      style={{
        position: "relative",
        width,
        height,
        backgroundColor: CONFIG.background,
        overflow: "hidden",
        fontFamily: `"${CONFIG.fontFamily}", "Plus Jakarta Sans", "Inter", sans-serif`,
      }}
    >
      {/* Layer 0: Soft velvety colored aura behind icon (reaches transparent well before box edge) */}
      <div
        style={{
          position: "absolute",
          left: width * 0.5 - glowBoxW * 0.5,
          top: iconCenterY - glowBoxH * 0.44,
          width: glowBoxW,
          height: glowBoxH,
          pointerEvents: "none",
          background: [
            `radial-gradient(circle at 42% 40%, ${hexRgba(glowTL, 0.42 * glowStrength)} 0%, transparent 34%)`,
            `radial-gradient(circle at 58% 42%, ${hexRgba(glowTR, 0.38 * glowStrength)} 0%, transparent 34%)`,
            `radial-gradient(circle at 42% 60%, ${hexRgba(glowBL, 0.36 * glowStrength)} 0%, transparent 35%)`,
            `radial-gradient(circle at 58% 62%, ${hexRgba(glowBR, 0.40 * glowStrength)} 0%, transparent 36%)`,
            `radial-gradient(circle at 50% 52%, ${hexRgba(glowAvg, 0.20 * glowStrength)} 0%, transparent 42%)`,
          ].join(","),
          filter: `blur(${Math.round(unit * (isPortrait ? 0.042 : 0.030))}px)`,
        }}
      />

      {/* Layer 1: Dark frosted-glass status pill sitting slightly behind the bottom of the 3D icon */}
      {pillAlpha > 0.005 && (
        <div
          style={{
            position: "absolute",
            left: pillLeft,
            top: pillTop,
            width: pillW,
            height: pillHeight,
            borderRadius: pillRadius,
            opacity: pillAlpha,
            overflow: "hidden",
            boxSizing: "border-box",
            background: [
              `radial-gradient(ellipse 68% 76% at 50% -4%, ${hexRgba(glowBL, 0.28)} 0%, ${hexRgba(glowBR, 0.18)} 38%, transparent 74%)`,
              `radial-gradient(ellipse 46% 52% at 32% 0%, ${hexRgba(glowTL, 0.14)} 0%, transparent 68%)`,
              `linear-gradient(180deg, ${hexRgba("#262932", 0.92)} 0%, ${hexRgba(CONFIG.pillBaseColor, 0.96)} 50%, ${hexRgba("#0E1015", 0.98)} 100%)`,
            ].join(","),
            boxShadow: `0 ${Math.round(unit * 0.018)}px ${Math.round(unit * 0.055)}px rgba(0,0,0,0.68)`,
          }}
        >
          {/* Thin neutral glass rim */}
          <div
            style={{
              position: "absolute",
              inset: 0,
              borderRadius: pillRadius,
              padding: Math.max(1.5, unit * 0.0021),
              boxSizing: "border-box",
              background: "linear-gradient(180deg, rgba(255,255,255,0.26) 0%, rgba(255,255,255,0.09) 42%, rgba(255,255,255,0.04) 100%)",
              WebkitMask: "linear-gradient(#fff 0 0) content-box, linear-gradient(#fff 0 0)",
              WebkitMaskComposite: "xor",
              maskComposite: "exclude",
              pointerEvents: "none",
            }}
          />
          {/* Colored top-edge luminous rim from active icon */}
          <div
            style={{
              position: "absolute",
              inset: 0,
              borderRadius: pillRadius,
              padding: Math.max(2.0, unit * 0.0025),
              boxSizing: "border-box",
              background: `radial-gradient(ellipse 58% 44% at 44% 0%, ${hexRgba(glowBL, 0.92)} 0%, transparent 72%), radial-gradient(ellipse 54% 44% at 62% 0%, ${hexRgba(glowBR, 0.88)} 0%, transparent 72%)`,
              WebkitMask: "linear-gradient(#fff 0 0) content-box, linear-gradient(#fff 0 0)",
              WebkitMaskComposite: "xor",
              maskComposite: "exclude",
              pointerEvents: "none",
            }}
          />

          {/* Soft inner sheen at top center of pill */}
          <div
            style={{
              position: "absolute",
              left: "16%",
              top: 0,
              width: "68%",
              height: "40%",
              borderRadius: "50%",
              background: `radial-gradient(ellipse at 50% 0%, ${hexRgba(glowAvg, 0.22)} 0%, transparent 72%)`,
              pointerEvents: "none",
            }}
          />

          {/* Outgoing status label */}
          {wipeActive && oldTextOpacity > 0.01 && (
            <div
              style={{
                position: "absolute",
                inset: 0,
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
                whiteSpace: "pre-line",
                textAlign: "center",
                color: CONFIG.textColor,
                fontSize: prevPill.fs,
                fontWeight: CONFIG.fontWeight,
                letterSpacing: "-0.015em",
                lineHeight: beats[effPrevIdx].text.includes("\n") ? 1.12 : 1,
                opacity: oldTextOpacity * outroTextAlpha,
                transform: `translateX(${oldTextX}px)`,
                filter: oldTextBlur > 0.2 ? `blur(${oldTextBlur.toFixed(2)}px)` : undefined,
                WebkitMaskImage: oldTextMask,
                maskImage: oldTextMask,
              }}
            >
              {beats[effPrevIdx].text}
            </div>
          )}

          {/* Current / incoming status label */}
          <div
            style={{
              position: "absolute",
              inset: 0,
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              whiteSpace: "pre-line",
              textAlign: "center",
              color: CONFIG.textColor,
              fontSize: currPill.fs,
              fontWeight: CONFIG.fontWeight,
              letterSpacing: "-0.015em",
              lineHeight: beats[effCurrIdx].text.includes("\n") ? 1.12 : 1,
              opacity: newTextOpacity * outroTextAlpha,
              transform: `translateX(${newTextX}px)`,
              filter: newTextBlur > 0.2 ? `blur(${newTextBlur.toFixed(2)}px)` : undefined,
              WebkitMaskImage: newTextMask,
              maskImage: newTextMask,
            }}
          >
            {beats[effCurrIdx].text}
          </div>
        </div>
      )}

      {/* Layer 2: Single ray-marched SDF wet pillowed 3D object (zero jumps, zero triangles, zero inner ball!) */}
      <div
        style={{
          position: "absolute",
          inset: 0,
          pointerEvents: "none",
        }}
      >
        <Canvas
          orthographic
          camera={{ position: [0, 0, 1], zoom: 1 }}
          gl={{ alpha: true, antialias: true }}
        >
          <mesh material={mat}>
            <planeGeometry args={[2, 2]} />
          </mesh>
        </Canvas>
      </div>
    </div>
  );
}
