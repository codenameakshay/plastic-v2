// size: 1080x1080 (1:1), 1080x1920 (9:16), or 1920x1080 (16:9)
// Lock screen launch — continuous reel supporting two modes:
//   "launch": lone frosted notification pill -> second pushes it up -> generic phone slams in with
//             accelerating wallpapers, 16+ clock styles & neutral widgets while the pill stays locked
//             and swaps copy once mid-run -> final pill expands into the calm end card (<= 2.2 s).
//   "stack":  multi-sender group-chat film where each message uses pure-function-of-time spring stacking,
//             can change wallpaper / clock / clockTime / widget on the beat, supports optional bold right
//             amount, round avatar photo or initial, optional hero locked pill, fast-cut run, and fades/
//             shrinks older pills beyond 4 on screen.
// On 9:16 (or startWithPhone: true), the phone starts on screen and the first pill lands within 0.4 s.
// Edit CONFIG only.

export default function Graphic({ time = 0, frame, fps = 30, width = 1080, height = 1080, assets }) {
  // =========================================================================
  // CONFIG — edit ONLY this object to customize brand, copy, photos & timing
  // =========================================================================
  const CONFIG = {
    mode: "launch", // "launch" | "stack"
    frame: "auto", // "auto" ("full" for 9:16 stack, else "phone") | "phone" | "full"
    startWithPhone: false, // auto-enabled on 9:16 portrait or set true for 1:1 / 16:9
    brandName: "PLASTIC",
    notifTitle: "Plastic",
    tagline: "Your edit, already done.",
    cta: "", // leave empty unless supplying a real domain
    bgColor: "#0e0629", // deep dark canvas color (checkerboard shades derive from this)
    bgPattern: "grid", // "grid" | "plain"
    bgGlow: true, // set false for a completely flat plain ground
    accent: "#6D4AFF", // brand accent hex (icon gradient + glows derive from this)
    ink: "#FFFFFF",
    markPath:
      "M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z",
    markViewBox: "0 0 100 100", // full viewBox string (supports wide/tall marks) or legacy square number
    uiFont: "Plus Jakarta Sans",
    wordmarkFont: "Unbounded",
    clockTime: "02:12",
    dateText: "Wed, Dec 25",
    // Default ~12.0 s pacing (2.00 s ending). For long 16.9 s cut set dropAt: 92/30, endCardAt: 301/30, taglineAt: 345/30, markAt: 405/30, duration: 507/30.
    // When switching mode: "stack", always match endCardAt, taglineAt, markAt, and duration to your last message.
    pill1At: 0.0,
    pill2At: 30 / 30, // 1.000 s
    dropAt: 62 / 30, // 2.067 s — phone screen slams in
    endCardAt: 300 / 30, // 10.000 s — pill opens into calm end card (2.00 s ending)
    taglineAt: 312 / 30, // 10.400 s
    markAt: 324 / 30, // 10.800 s
    duration: 360 / 30, // 12.000 s
    showEndMark: true,
    cameraPushAmount: 0.34, // slow push-in 1.00 -> 1.34 across montage
    openingPills: [
      { text: "your edit is ready", time: "12m ago" },
      { text: "you slept. it cut.", time: "2:12 AM" },
    ],
    runCopy: [
      { text: "your edit is ready", time: "now" },
      { text: "still faster than coffee", time: "2m ago" },
    ],
    copySwapIndex: 11,
    // Lock-screen montage looks (cutFrame counts 1/30 s at any project frame rate; each uses a unique photo asset key)
    looks: [
      { cutFrame: 62, asset: "p01", clock: "poster", clockColor: "#f7e3a2", accentColor: "#e6c367", tone: "dark", widget: "rings", widgetLabel: "RENDER", widgetVal: "98%" },
      { cutFrame: 86, asset: "p02", clock: "rounded", clockTopPct: "6%", clockColor: "#fff8ec", accentColor: "#c8523b", tone: "dark", widget: "none", widgetLabel: "", widgetVal: "" },
      { cutFrame: 102, asset: "p03", clock: "outline", clockColor: "#ff9ed2", accentColor: "#6be5ff", tone: "dark", widget: "stats", widgetLabel: "CLIPS", widgetVal: "24" },
      { cutFrame: 115, asset: "p04", clock: "thin", clockColor: "#f8dfc9", accentColor: "#f0a97a", tone: "dark", widget: "weather", widgetLabel: "74°", widgetVal: "Dusk" },
      { cutFrame: 126, asset: "p05", clock: "stackedSerif", clockTopPct: "13%", clockColor: "#ffd27f", accentColor: "#f5a542", tone: "dark", widget: "none", widgetLabel: "", widgetVal: "" },
      { cutFrame: 136, asset: "p06", clock: "fatWide", clockTopPct: "13.5%", clockColor: "#7ef6ff", accentColor: "#28d4e8", tone: "dark", widget: "rings", widgetLabel: "SYNC", widgetVal: "100%" },
      { cutFrame: 145, asset: "p07", clock: "pixel", clockTopPct: "14%", clockColor: "#ff5c72", accentColor: "#48c9ff", tone: "dark", widget: "stats", widgetLabel: "FPS", widgetVal: "60" },
      { cutFrame: 153, asset: "p08", fgAsset: "p08_fg", clock: "behind", clockTopPct: "23.5%", clockColor: "#1d3147", accentColor: "#d97a54", tone: "light", widget: "none", widgetLabel: "", widgetVal: "" },
      { cutFrame: 161, asset: "p09", clock: "script", clockTopPct: "14%", clockColor: "#fff4b0", accentColor: "#d9ea54", tone: "dark", widget: "none", widgetLabel: "", widgetVal: "" },
      { cutFrame: 168, asset: "p10", clock: "stackedBold", clockTopPct: "14%", clockColor: "#ffbc6b", accentColor: "#c58cff", tone: "dark", widget: "none", widgetLabel: "", widgetVal: "" },
      { cutFrame: 175, asset: "p11", fgAsset: "p11_fg", clock: "behind", clockTopPct: "15%", clockColor: "#f5ead2", accentColor: "#e6c785", tone: "dark", widget: "none", widgetLabel: "", widgetVal: "" },
      { cutFrame: 182, asset: "p12", clock: "italicSerif", clockTopPct: "14%", clockColor: "#ffffff", accentColor: "#7ab85d", tone: "dark", widget: "weather", widgetLabel: "71°", widgetVal: "Mist" },
      { cutFrame: 189, asset: "p13", clock: "stencil", clockTopPct: "14.5%", clockColor: "#1f3246", accentColor: "#e09453", tone: "light", widget: "calendar", widgetLabel: "09:30", widgetVal: "Final Cut" },
      { cutFrame: 196, asset: "p14", clock: "scifi", clockTopPct: "14.5%", clockColor: "#63e8ff", accentColor: "#1fb8e8", tone: "dark", widget: "rings", widgetLabel: "AUDIO", widgetVal: "-14" },
      { cutFrame: 203, asset: "p15", clock: "roman", clockTopPct: "14%", clockColor: "#ffe0a8", accentColor: "#f29d38", tone: "dark", widget: "weather", widgetLabel: "54°", widgetVal: "Crisp" },
      { cutFrame: 210, asset: "p16", clock: "rounded", clockTopPct: "14%", clockColor: "#ffe870", accentColor: "#f5b82e", tone: "dark", widget: "weather", widgetLabel: "81°", widgetVal: "Golden" },
      { cutFrame: 217, asset: "p17", clock: "mono", clockTopPct: "14.5%", clockColor: "#f0b8ff", accentColor: "#a975ff", tone: "dark", widget: "stats", widgetLabel: "FRAME", widgetVal: "0217" },
      { cutFrame: 224, asset: "p18", clock: "brush", clockTopPct: "14%", clockColor: "#3a251c", accentColor: "#d97a48", tone: "light", widget: "weather", widgetLabel: "63°", widgetVal: "Dawn" },
      { cutFrame: 232, asset: "p19", clock: "wide", clockTopPct: "14.5%", clockColor: "#e4efff", accentColor: "#75b3ff", tone: "dark", widget: "rings", widgetLabel: "SPEED", widgetVal: "4x" },
      { cutFrame: 241, asset: "p20", clock: "dualWeight", clockTopPct: "14.5%", clockColor: "#421d2d", accentColor: "#e382a3", tone: "light", widget: "weather", widgetLabel: "62°", widgetVal: "Bloom" },
      { cutFrame: 251, asset: "p21", clock: "outlineStacked", clockTopPct: "14.5%", clockColor: "#252930", accentColor: "#5c6778", tone: "light", widget: "none", widgetLabel: "", widgetVal: "" },
      { cutFrame: 262, asset: "p22", clock: "editorialRight", clockTopPct: "15%", clockColor: "#f7c7a1", accentColor: "#e08e5c", tone: "dark", widget: "none", widgetLabel: "", widgetVal: "" },
      { cutFrame: 274, asset: "p23", clock: "fatHold", clockTopPct: "18%", clockColor: "#ff69a8", accentColor: "#63d2ff", tone: "dark", widget: "calendar", widgetLabel: "02:12", widgetVal: "Ship Ready" },
    ],
    // Stack mode film messages — each message can bring its own wallpaper, clock, clockTime & widget.
    stackMessages: [
      {
        at: 0.22,
        sender: "Maya",
        text: "Left my yellow umbrella at the cafe",
        time: "20:14",
        accent: "#E4572E",
        avatar: "",
        asset: "p23",
        clock: "fatHold",
        clockTime: "20:14",
        dateText: "Mon, Rain",
        clockColor: "#ff72ad",
        accentColor: "#63d2ff",
        tone: "dark",
      },
      {
        at: 1.75,
        sender: "Theo",
        text: "Wait, the one with the curved handle?",
        time: "20:15",
        accent: "#2563EB",
        avatar: "",
        asset: "p01",
        clock: "poster",
        clockTime: "20:15",
        dateText: "Mon, Rain",
        clockColor: "#f7e3a2",
        accentColor: "#e6c367",
        tone: "dark",
      },
      {
        at: 3.3,
        sender: "Priya",
        text: "Saw Omar grab it by the door",
        time: "20:18",
        accent: "#0D9488",
        avatar: "",
        asset: "p21",
        clock: "outlineStacked",
        clockTime: "20:18",
        dateText: "Mon, Rain",
        clockColor: "#252930",
        accentColor: "#5c6778",
        tone: "light",
      },
      {
        at: 4.85,
        sender: "Omar",
        text: "Holding it hostage until pizza night.",
        time: "20:42",
        amount: "$18",
        hero: true,
        accent: "#D97706",
        avatar: "",
        asset: "p07",
        clock: "pixel",
        clockTime: "20:42",
        dateText: "Mon, Rain",
        clockColor: "#ff5c72",
        accentColor: "#48c9ff",
        tone: "dark",
      },
    ],
    // Optional fast-cut wallpaper run triggered after a chosen message index in stack mode:
    // { from, frames, endAt?: number, endBeforeMsg?: number }
    run: null as null | { from: number; frames: number; endAt?: number; endBeforeMsg?: number },
    runLooks: [] as Array<Record<string, any>>,
    stackBgAsset: "p01",
    stackClockColor: "#f7e3a2",
  };

  // --- Deterministic math & color helpers ---
  const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v));
  // cutFrame is in 1/30 s whatever the project frame rate, so cuts keep their time at 24, 25 or 60 fps
  const f = Math.floor(time * 30 + 0.001);
  const easeOutExpo = (u: number) => (u >= 1 ? 1 : 1 - Math.pow(2, -9 * clamp(u, 0, 1)));
  const easeInOutCubic = (u: number) => {
    const x = clamp(u, 0, 1);
    return x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
  };
  const springPop = (dt: number, freq = 18, damp = 0.66) => {
    if (dt <= 0) return 0;
    if (dt > 0.72) return 1;
    const wd = freq * Math.sqrt(1 - damp * damp);
    return 1 - Math.exp(-damp * freq * dt) * (Math.cos(wd * dt) + ((damp * freq) / wd) * Math.sin(wd * dt));
  };

  const hexToRgb = (hex: string) => {
    const h = String(hex || "#6D4AFF").replace("#", "");
    const full = h.length === 3 ? h.split("").map((c) => c + c).join("") : h.slice(0, 6);
    const n = parseInt(full, 16) || 0;
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  const mixHex = (a: string, b: string, w: number) => {
    const [r1, g1, b1] = hexToRgb(a);
    const [r2, g2, b2] = hexToRgb(b);
    const t = clamp(w, 0, 1);
    const ch = (x: number, y: number) => Math.round(x * t + y * (1 - t)).toString(16).padStart(2, "0");
    return `#${ch(r1, r2)}${ch(g1, g2)}${ch(b1, b2)}`;
  };
  const rgba = (hex: string, alpha: number) => {
    const [r, g, b] = hexToRgb(hex);
    return `rgba(${r},${g},${b},${alpha})`;
  };

  const unit = Math.min(width, height);
  const isPortrait = height > width * 1.15;
  const isLandscape = width > height * 1.15;
  const phoneFirst = Boolean(CONFIG.startWithPhone || isPortrait);
  const frameMode = CONFIG.frame === "auto" ? (CONFIG.mode === "stack" && isPortrait ? "full" : "phone") : CONFIG.frame;
  const viewBoxStr = typeof CONFIG.markViewBox === "string" ? CONFIG.markViewBox : `0 0 ${CONFIG.markViewBox} ${CONFIG.markViewBox}`;

  // Drifting woven checkerboard backdrop derived strictly from CONFIG.bgColor + CONFIG.accent
  const tileBase = mixHex(CONFIG.bgColor, CONFIG.accent, 0.85);
  const tileHi = mixHex(tileBase, "#FFFFFF", 0.95);
  const tileSize = Math.max(28, Math.round(unit * 0.044));
  const driftY = (time * unit * 0.024) % (tileSize * 2);
  const glowPulse = 0.24 + 0.05 * Math.sin(time * 2.8);
  const customIconUrl = assets && assets.icon && assets.icon.url ? assets.icon.url : null;

  const renderAppIcon = (sizePx: number, bgAccent = CONFIG.accent, iconUrl: string | null = customIconUrl, letter = "", round = false) => {
    const rad = round ? Math.round(sizePx * 0.5) : Math.round(sizePx * 0.24);
    const hi = mixHex(bgAccent, "#FFFFFF", 0.22);
    const lo = mixHex(bgAccent, "#000000", 0.32);
    return (
      <div
        style={{
          width: sizePx,
          height: sizePx,
          minWidth: sizePx,
          borderRadius: rad,
          background: iconUrl ? "#16161c" : `linear-gradient(145deg, ${hi} 0%, ${bgAccent} 58%, ${lo} 100%)`,
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          boxShadow: `0 6px 18px ${rgba(bgAccent, 0.36)}, inset 0 1px 0 ${rgba("#FFFFFF", 0.34)}`,
          overflow: "hidden",
          flexShrink: 0,
        }}
      >
        {iconUrl ? (
          <img src={iconUrl} style={{ width: "100%", height: "100%", objectFit: "cover" }} />
        ) : letter ? (
          <span
            style={{
              fontFamily: `${CONFIG.uiFont}, Inter, sans-serif`,
              fontWeight: 800,
              fontSize: Math.round(sizePx * 0.46),
              color: "#FFFFFF",
              lineHeight: 1,
            }}
          >
            {letter.slice(0, 1).toUpperCase()}
          </span>
        ) : (
          <svg
            width={Math.round(sizePx * 0.64)}
            height={Math.round(sizePx * 0.64)}
            viewBox={viewBoxStr}
            preserveAspectRatio="xMidYMid meet"
            style={{ display: "block" }}
          >
            <path d={CONFIG.markPath} fill="#FFFFFF" style={{ fillRule: "evenodd" }} />
          </svg>
        )}
      </div>
    );
  };

  const renderBackdrop = (opacity = 1) => (
    <div style={{ position: "absolute", inset: 0, overflow: "hidden", backgroundColor: CONFIG.bgColor, opacity }}>
      {CONFIG.bgPattern !== "plain" && (
        <div
          style={{
            position: "absolute",
            left: -tileSize * 2,
            top: -tileSize * 4 + driftY,
            width: width + tileSize * 4,
            height: height + tileSize * 8,
            backgroundImage: `linear-gradient(45deg, ${tileHi} 25%, transparent 25%), linear-gradient(-45deg, ${tileHi} 25%, transparent 25%), linear-gradient(45deg, transparent 75%, ${tileHi} 75%), linear-gradient(-45deg, transparent 75%, ${tileHi} 75%)`,
            backgroundSize: `${tileSize * 2}px ${tileSize * 2}px`,
            backgroundPosition: `0 0, 0 ${tileSize}px, ${tileSize}px -${tileSize}px, -${tilePxFix(tileSize)}px 0`,
            opacity: 0.72,
          }}
        />
      )}
      {CONFIG.bgGlow !== false && (
        <div
          style={{
            position: "absolute",
            inset: 0,
            background: `radial-gradient(circle at 50% 48%, ${rgba(CONFIG.accent, glowPulse)} 0%, ${rgba(CONFIG.bgColor, 0.22)} 48%, ${rgba("#000000", 0.74)} 100%)`,
          }}
        />
      )}
    </div>
  );
  function tilePxFix(v: number) { return v; }

  // Neutral minimal lock-screen widgets
  const renderWidget = (look: Record<string, any>, phoneW: number) => {
    if (!look.widget || look.widget === "none") return null;
    const isLight = look.tone === "light";
    const chipBg = isLight ? rgba("#FFFFFF", 0.36) : rgba("#0D1017", 0.44);
    const chipBorder = isLight ? rgba("#000000", 0.14) : rgba("#FFFFFF", 0.22);
    const fg = isLight ? "#141820" : "#FFFFFF";
    const fgSub = isLight ? rgba("#141820", 0.74) : rgba("#FFFFFF", 0.76);
    const s = phoneW / 600;
    const glassStyle = {
      backdropFilter: "blur(14px) saturate(1.3)",
      WebkitBackdropFilter: "blur(14px) saturate(1.3)",
      background: chipBg,
      border: `1px solid ${chipBorder}`,
      boxShadow: `inset 0 1px 0 ${rgba("#FFFFFF", isLight ? 0.48 : 0.18)}`,
      display: "flex",
      alignItems: "center",
      color: fg,
      fontFamily: `${CONFIG.uiFont}, Inter, sans-serif`,
    };
    if (look.widget === "rings") {
      const r = 16 * s;
      const circ = 2 * Math.PI * r;
      return (
        <div style={{ ...glassStyle, borderRadius: 999, padding: `${Math.round(8 * s)}px ${Math.round(16 * s)}px`, gap: Math.round(10 * s) }}>
          <svg width={Math.round(42 * s)} height={Math.round(42 * s)} viewBox="0 0 44 44" style={{ display: "block" }}>
            <circle cx="22" cy="22" r="16" fill="none" stroke={rgba(fg, 0.22)} style={{ strokeWidth: 4 }} />
            <circle cx="22" cy="22" r="16" fill="none" stroke={look.accentColor || CONFIG.accent} strokeDasharray={`${circ * 0.76} ${circ}`} transform="rotate(-90 22 22)" style={{ strokeWidth: 4, strokeLinecap: "round" }} />
          </svg>
          <div style={{ display: "flex", flexDirection: "column", lineHeight: 1.05 }}>
            <span style={{ fontSize: Math.round(12 * s), fontWeight: 700, letterSpacing: "0.06em", color: fgSub }}>{look.widgetLabel}</span>
            <span style={{ fontSize: Math.round(19 * s), fontWeight: 700 }}>{look.widgetVal}</span>
          </div>
        </div>
      );
    }
    if (look.widget === "weather") {
      return (
        <div style={{ ...glassStyle, borderRadius: 999, padding: `${Math.round(9 * s)}px ${Math.round(20 * s)}px`, gap: Math.round(10 * s) }}>
          <div style={{ width: Math.round(14 * s), height: Math.round(14 * s), borderRadius: "50%", background: look.accentColor || CONFIG.accent, boxShadow: `0 0 12px ${look.accentColor || CONFIG.accent}` }} />
          <span style={{ fontSize: Math.round(21 * s), fontWeight: 700 }}>{look.widgetLabel}</span>
          <span style={{ fontSize: Math.round(16 * s), fontWeight: 500, color: fgSub }}>{look.widgetVal}</span>
        </div>
      );
    }
    if (look.widget === "calendar") {
      return (
        <div style={{ ...glassStyle, borderRadius: Math.round(16 * s), padding: `${Math.round(10 * s)}px ${Math.round(18 * s)}px`, gap: Math.round(12 * s) }}>
          <div style={{ width: Math.max(3, Math.round(4 * s)), height: Math.round(34 * s), borderRadius: 4, background: look.accentColor || CONFIG.accent }} />
          <div style={{ display: "flex", flexDirection: "column", lineHeight: 1.15 }}>
            <span style={{ fontSize: Math.round(13 * s), fontWeight: 700, color: look.accentColor || CONFIG.accent, letterSpacing: "0.04em" }}>{look.widgetLabel}</span>
            <span style={{ fontSize: Math.round(17 * s), fontWeight: 600 }}>{look.widgetVal}</span>
          </div>
        </div>
      );
    }
    if (look.widget === "audio") {
      const bars = [0.42, 0.85, 0.62, 1.0, 0.55, 0.88, 0.45, 0.72, 0.38];
      return (
        <div style={{ ...glassStyle, borderRadius: Math.round(18 * s), padding: `${Math.round(10 * s)}px ${Math.round(18 * s)}px`, gap: Math.round(14 * s) }}>
          <div style={{ display: "flex", alignItems: "center", gap: Math.max(2, Math.round(3.5 * s)), height: Math.round(28 * s) }}>
            {bars.map((h, i) => (
              <div key={i} style={{ width: Math.max(3, Math.round(4 * s)), height: Math.round(26 * s * clamp(h * (0.75 + 0.25 * Math.sin(time * 18 + i * 1.1)), 0.25, 1)), borderRadius: 4, background: i % 2 === 0 ? (look.accentColor || CONFIG.accent) : fg }} />
            ))}
          </div>
          <div style={{ display: "flex", flexDirection: "column", lineHeight: 1.1 }}>
            <span style={{ fontSize: Math.round(13 * s), fontWeight: 700, color: look.accentColor || CONFIG.accent }}>{look.widgetLabel}</span>
            <span style={{ fontSize: Math.round(15 * s), fontWeight: 600, color: fgSub }}>{look.widgetVal}</span>
          </div>
        </div>
      );
    }
    return (
      <div style={{ ...glassStyle, borderRadius: Math.round(16 * s), padding: `${Math.round(9 * s)}px ${Math.round(18 * s)}px`, gap: Math.round(12 * s) }}>
        <span style={{ fontSize: Math.round(13 * s), fontWeight: 700, letterSpacing: "0.08em", color: fgSub }}>{look.widgetLabel}</span>
        <span style={{ fontSize: Math.round(21 * s), fontWeight: 800, color: look.accentColor || CONFIG.accent, fontFamily: "JetBrains Mono, monospace" }}>{look.widgetVal}</span>
      </div>
    );
  };

  // 16+ truly distinct clock lettering styles
  const renderClock = (look: Record<string, any>, phoneW: number) => {
    const timeStr = String(look.clockTime || CONFIG.clockTime || "02:12");
    const [hh, mm = ""] = timeStr.split(":");
    const dateStr = String(look.dateText || CONFIG.dateText || "");
    const col = look.clockColor || "#FFFFFF";
    const acc = look.accentColor || CONFIG.accent;
    const isLight = look.tone === "light";
    const softShadow = isLight
      ? `0 2px 14px ${rgba("#FFFFFF", 0.38)}`
      : `0 6px 28px ${rgba("#000000", 0.45)}, 0 0 24px ${rgba(acc, 0.22)}`;
    const dateCol = isLight ? rgba("#141820", 0.80) : rgba("#FFFFFF", 0.86);
    const s = phoneW / 600;
    const dateEl = (extra: Record<string, any> = {}) => (
      <div style={{ fontFamily: `${CONFIG.uiFont}, Inter, sans-serif`, fontWeight: 600, fontSize: Math.round(22 * s), letterSpacing: "0.02em", color: dateCol, textShadow: isLight ? "none" : "0 2px 10px rgba(0,0,0,0.45)", ...extra }}>
        {dateStr}
      </div>
    );

    switch (look.clock) {
      case "poster":
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: Math.round(4 * s) }}>
            {dateEl({ letterSpacing: "0.14em", textTransform: "uppercase", fontSize: Math.round(17 * s) })}
            <div style={{ fontFamily: "Bebas Neue, Oswald, sans-serif", fontSize: Math.round(176 * s), lineHeight: 0.86, letterSpacing: "0.04em", color: col, textShadow: softShadow }}>{hh}:{mm}</div>
          </div>
        );
      case "behind":
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: 0 }}>
            {dateEl({ fontSize: Math.round(19 * s), marginBottom: Math.round(4 * s) })}
            <div style={{ fontFamily: "Anton, Bebas Neue, sans-serif", fontSize: Math.round(196 * s), lineHeight: 0.82, letterSpacing: "-0.02em", color: col, textShadow: softShadow }}>{hh}:{mm}</div>
          </div>
        );
      case "outline":
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: Math.round(6 * s) }}>
            {dateEl({ color: rgba(acc, 0.92), letterSpacing: "0.10em", textTransform: "uppercase", fontSize: Math.round(16 * s) })}
            <div style={{ fontFamily: "Space Grotesk, Inter, sans-serif", fontWeight: 700, fontSize: Math.round(142 * s), lineHeight: 0.88, color: "transparent", WebkitTextStroke: `${Math.max(3, Math.round(4 * s))}px ${col}`, filter: `drop-shadow(0 0 18px ${rgba(col, 0.52)})` }}>{hh}:{mm}</div>
          </div>
        );
      case "thin":
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: Math.round(10 * s) }}>
            {dateEl({ fontWeight: 400, letterSpacing: "0.22em", textTransform: "uppercase", fontSize: Math.round(15 * s) })}
            <div style={{ fontFamily: "Inter, sans-serif", fontWeight: 100, fontSize: Math.round(156 * s), lineHeight: 0.86, letterSpacing: "0.06em", color: col, textShadow: softShadow }}>{hh}:{mm}</div>
          </div>
        );
      case "stackedSerif":
        if (CONFIG.mode === "stack") {
          return (
            <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: Math.round(6 * s) }}>
              {dateEl({ fontSize: Math.round(18 * s), color: col })}
              <div style={{ fontFamily: "Fraunces, Georgia, serif", fontWeight: 700, fontSize: Math.round(118 * s), lineHeight: 0.88, color: col, textShadow: softShadow }}>{hh}:{mm}</div>
            </div>
          );
        }
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-start", alignSelf: "flex-start", paddingLeft: Math.round(44 * s) }}>
            {dateEl({ fontSize: Math.round(18 * s), marginBottom: Math.round(6 * s), color: col })}
            <div style={{ fontFamily: "Fraunces, Georgia, serif", fontWeight: 700, fontSize: Math.round(154 * s), lineHeight: 0.80, color: col, textShadow: softShadow }}><div>{hh}</div><div>{mm}</div></div>
          </div>
        );
      case "fatWide":
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: Math.round(8 * s) }}>
            {dateEl({ fontWeight: 700, fontSize: Math.round(18 * s) })}
            <div style={{ fontFamily: "Unbounded, Archivo Black, sans-serif", fontWeight: 900, fontSize: Math.round((isPortrait || CONFIG.mode === "stack" ? 84 : 108) * s), lineHeight: 0.90, letterSpacing: "-0.06em", color: col, textShadow: softShadow }}>{hh}:{mm}</div>
          </div>
        );
      case "pixel":
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: Math.round(8 * s) }}>
            {dateEl({ fontFamily: "Silkscreen, monospace", fontSize: Math.round(15 * s), color: acc })}
            <div style={{ fontFamily: "Silkscreen, monospace", fontWeight: 700, fontSize: Math.round(102 * s), lineHeight: 0.92, letterSpacing: "-0.04em", color: col, textShadow: `0 0 22px ${rgba(col, 0.58)}, 4px 4px 0 ${rgba(acc, 0.55)}` }}>{hh}:{mm}</div>
          </div>
        );
      case "script":
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: Math.round(2 * s), transform: "rotate(-4deg)" }}>
            {dateEl({ fontFamily: "Caveat, sans-serif", fontSize: Math.round(34 * s), color: col })}
            <div style={{ fontFamily: "Caveat, Pacifico, sans-serif", fontWeight: 700, fontSize: Math.round(188 * s), lineHeight: 0.78, color: col, textShadow: softShadow }}>{hh}:{mm}</div>
          </div>
        );
      case "stackedBold":
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", lineHeight: 0.78 }}>
            <div style={{ fontFamily: "Archivo Black, sans-serif", fontSize: Math.round(142 * s), letterSpacing: "-0.04em", color: col, textShadow: `0 0 30px ${rgba(col, 0.45)}` }}><div>{hh}</div><div style={{ color: acc }}>{mm}</div></div>
          </div>
        );
      case "italicSerif":
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: Math.round(8 * s) }}>
            {dateEl({ fontStyle: "italic", fontFamily: "Playfair Display, serif", fontSize: Math.round(24 * s) })}
            <div style={{ fontFamily: "Playfair Display, Georgia, serif", fontWeight: 700, fontStyle: "italic", fontSize: Math.round(154 * s), lineHeight: 0.88, color: col, textShadow: softShadow }}>{hh}:{mm}</div>
          </div>
        );
      case "stencil":
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: Math.round(6 * s) }}>
            {dateEl({ letterSpacing: "0.14em", textTransform: "uppercase", fontSize: Math.round(16 * s) })}
            <div style={{ fontFamily: "Bungee, Archivo Black, sans-serif", fontSize: Math.round(108 * s), lineHeight: 0.90, color: col }}>{hh}:{mm}</div>
          </div>
        );
      case "scifi":
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: Math.round(8 * s) }}>
            {dateEl({ fontFamily: "Orbitron, sans-serif", fontSize: Math.round(15 * s), letterSpacing: "0.18em", color: acc })}
            <div style={{ fontFamily: "Orbitron, sans-serif", fontWeight: 900, fontSize: Math.round(106 * s), lineHeight: 0.90, letterSpacing: "0.02em", color: col, textShadow: `0 0 28px ${rgba(col, 0.72)}` }}>{hh}:{mm}</div>
          </div>
        );
      case "roman":
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: Math.round(10 * s) }}>
            {dateEl({ fontFamily: "Cinzel, serif", fontSize: Math.round(17 * s), letterSpacing: "0.24em", textTransform: "uppercase" })}
            <div style={{ fontFamily: "Cinzel, Georgia, serif", fontWeight: 700, fontSize: Math.round(132 * s), lineHeight: 0.88, letterSpacing: "0.06em", color: col, textShadow: softShadow }}>{hh}:{mm}</div>
          </div>
        );
      case "rounded":
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: Math.round(4 * s) }}>
            {dateEl({ fontFamily: "Fredoka, sans-serif", fontSize: Math.round(22 * s) })}
            <div style={{ fontFamily: "Fredoka, sans-serif", fontWeight: 700, fontSize: Math.round(158 * s), lineHeight: 0.88, letterSpacing: "-0.02em", color: col, textShadow: softShadow }}>{hh}:{mm}</div>
          </div>
        );
      case "mono":
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: Math.round(10 * s) }}>
            {dateEl({ fontFamily: "JetBrains Mono, monospace", fontSize: Math.round(16 * s), letterSpacing: "0.14em" })}
            <div style={{ fontFamily: "JetBrains Mono, monospace", fontWeight: 700, fontSize: Math.round(118 * s), lineHeight: 0.90, letterSpacing: "-0.04em", color: col, textShadow: softShadow }}>{hh}:{mm}</div>
          </div>
        );
      case "brush":
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: Math.round(2 * s) }}>
            {dateEl({ fontSize: Math.round(19 * s) })}
            <div style={{ fontFamily: "Pacifico, Caveat, sans-serif", fontSize: Math.round(132 * s), lineHeight: 1.0, color: col, textShadow: softShadow }}>{hh}:{mm}</div>
          </div>
        );
      case "wide":
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: Math.round(8 * s) }}>
            {dateEl({ letterSpacing: "0.16em", textTransform: "uppercase", fontSize: Math.round(16 * s) })}
            <div style={{ fontFamily: "Syne, Unbounded, sans-serif", fontWeight: 800, fontSize: Math.round((isPortrait || CONFIG.mode === "stack" ? 96 : 130) * s), lineHeight: 0.86, letterSpacing: "-0.04em", color: col, textShadow: softShadow }}>{hh}:{mm}</div>
          </div>
        );
      case "dualWeight":
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: Math.round(6 * s) }}>
            {dateEl({ fontSize: Math.round(19 * s) })}
            <div style={{ fontFamily: "Inter, sans-serif", fontSize: Math.round(148 * s), lineHeight: 0.86, letterSpacing: "-0.04em", color: col }}>
              <span style={{ fontWeight: 200 }}>{hh}</span><span style={{ fontWeight: 300, color: acc }}>:</span><span style={{ fontWeight: 900 }}>{mm}</span>
            </div>
          </div>
        );
      case "outlineStacked":
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", lineHeight: 0.78 }}>
            <div style={{ fontFamily: "Archivo Black, sans-serif", fontSize: Math.round(142 * s), letterSpacing: "-0.03em", color: "transparent", WebkitTextStroke: `${Math.max(3, Math.round(4 * s))}px ${col}` }}><div>{hh}</div><div>{mm}</div></div>
          </div>
        );
      case "editorialRight":
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-end", alignSelf: "flex-end", paddingRight: Math.round(42 * s), gap: Math.round(8 * s) }}>
            {dateEl({ fontFamily: "Fraunces, serif", fontSize: Math.round(20 * s), color: col })}
            <div style={{ fontFamily: "Fraunces, Georgia, serif", fontWeight: 600, fontSize: Math.round(138 * s), lineHeight: 0.86, color: col, textShadow: softShadow }}>{hh}:{mm}</div>
          </div>
        );
      default:
        return (
          <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: Math.round(6 * s) }}>
            {dateEl({ fontWeight: 700, letterSpacing: "0.08em", textTransform: "uppercase", fontSize: Math.round(17 * s), color: acc })}
            <div style={{ fontFamily: "Unbounded, Archivo Black, sans-serif", fontWeight: 900, fontSize: Math.round(114 * s), lineHeight: 0.88, letterSpacing: "-0.05em", color: col, textShadow: `0 0 34px ${rgba(col, 0.56)}, 4px 0 0 ${rgba(acc, 0.35)}` }}>{hh}:{mm}</div>
          </div>
        );
    }
  };

  // Frosted-glass notification pill (supports avatar photo/initial, app icon, 2 lines, bold right amount, optional photo thumbnail)
  const renderNotification = ({
    title, text, timeLabel, amount = "", variant = "light", w, h, radius,
    tintHex = CONFIG.accent, iconBg = CONFIG.accent, avatarUrl = null, roundAvatar = false,
    photoUrl = null, letter = "", textSwapOpacity = 1, textSwapY = 0, isHero = false,
  }: Record<string, any>) => {
    const isLight = variant === "light";
    const s = h / 138;
    const iconSz = Math.round(h * 0.58);
    const padX = Math.round(h * 0.21);
    const bgStyle = isLight
      ? `linear-gradient(180deg, ${rgba(mixHex(CONFIG.bgColor, "#FFFFFF", 0.22), 0.90)} 0%, ${rgba(mixHex(CONFIG.bgColor, "#FFFFFF", 0.28), 0.86)} 100%)`
      : `linear-gradient(180deg, ${rgba(mixHex("#16151C", tintHex, isHero ? 0.78 : 0.90), isHero ? 0.76 : 0.64)} 0%, ${rgba(mixHex("#0F0E14", tintHex, isHero ? 0.82 : 0.92), isHero ? 0.80 : 0.70)} 100%)`;
    const borderCol = isHero ? rgba(tintHex, 0.78) : isLight ? rgba("#FFFFFF", 0.55) : rgba("#FFFFFF", 0.24);
    const titleCol = isLight ? "#15141C" : "#FFFFFF";
    const bodyCol = isLight ? rgba("#15141C", 0.84) : rgba("#FFFFFF", 0.92);
    const timeCol = isLight ? rgba("#15141C", 0.52) : rgba("#FFFFFF", 0.62);
    const titleFontSz = Math.round(clamp(26 * s, 19, 34));
    const bodyFontSz = Math.round(clamp((amount ? 22 : 25) * s, 17, 32));
    const timeFontSz = Math.round(clamp(19 * s, 14, 24));
    const amtFontSz = Math.round(clamp(25 * s, 19, 33));

    return (
      <div
        style={{
          width: w,
          minHeight: h,
          borderRadius: radius,
          background: bgStyle,
          backdropFilter: isLight ? "blur(18px) saturate(1.25)" : "blur(28px) saturate(1.6)",
          WebkitBackdropFilter: isLight ? "blur(18px) saturate(1.25)" : "blur(28px) saturate(1.6)",
          border: `${isHero ? 2 : 1.5}px solid ${borderCol}`,
          boxShadow: isHero
            ? `0 22px 54px ${rgba("#000000", 0.55)}, 0 0 28px ${rgba(tintHex, 0.32)}, inset 0 1.5px 0 ${rgba("#FFFFFF", 0.38)}`
            : isLight
            ? `0 22px 54px ${rgba("#000000", 0.42)}, inset 0 1.5px 0 ${rgba("#FFFFFF", 0.65)}`
            : `0 20px 48px ${rgba("#000000", 0.46)}, inset 0 1.5px 0 ${rgba("#FFFFFF", 0.28)}, inset 0 -1px 0 ${rgba("#000000", 0.22)}`,
          display: "flex",
          alignItems: "center",
          gap: Math.round(h * 0.16),
          padding: `${Math.round(h * 0.13)}px ${padX}px`,
          boxSizing: "border-box",
        }}
      >
        {renderAppIcon(iconSz, iconBg, avatarUrl !== null ? avatarUrl : customIconUrl, letter, roundAvatar)}
        <div
          style={{
            flex: 1,
            minWidth: 0,
            display: "flex",
            flexDirection: "column",
            justifyContent: "center",
            gap: Math.round(3 * s),
            opacity: textSwapOpacity,
            transform: `translateY(${textSwapY}px)`,
          }}
        >
          <div style={{ display: "flex", alignItems: "baseline", justifyContent: "space-between", gap: 8 }}>
            <span style={{ fontFamily: `${CONFIG.uiFont}, Inter, sans-serif`, fontWeight: 700, fontSize: titleFontSz, color: titleCol, lineHeight: 1.15, whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
              {title}
            </span>
            <span style={{ fontFamily: `${CONFIG.uiFont}, Inter, sans-serif`, fontWeight: 500, fontSize: timeFontSz, color: timeCol, whiteSpace: "nowrap", flexShrink: 0 }}>
              {timeLabel}
            </span>
          </div>
          <div style={{ fontFamily: `${CONFIG.uiFont}, Inter, sans-serif`, fontWeight: 500, fontSize: bodyFontSz, color: bodyCol, lineHeight: 1.18, textWrap: "balance", display: "-webkit-box", WebkitLineClamp: 2, WebkitBoxOrient: "vertical", overflow: "hidden" }}>
            {text}
          </div>
        </div>
        {amount ? (
          <div style={{ fontFamily: `${CONFIG.uiFont}, Inter, sans-serif`, fontWeight: 800, fontSize: amtFontSz, color: "#FFFFFF", background: rgba(tintHex, 0.28), border: `1px solid ${rgba(tintHex, 0.55)}`, borderRadius: Math.round(12 * s), padding: `${Math.round(5 * s)}px ${Math.round(12 * s)}px`, whiteSpace: "nowrap", flexShrink: 0 }}>
            {amount}
          </div>
        ) : null}
        {photoUrl ? (
          <img src={photoUrl} style={{ width: iconSz, height: iconSz, borderRadius: Math.round(iconSz * 0.18), objectFit: "cover", flexShrink: 0 }} />
        ) : null}
      </div>
    );
  };

  // Shared Pill-to-End-Card morph (exact screen coords of the pill, cross-dissolved cleanly into backdrop)
  const renderPillMorphEndCard = (tEnd: number, startPillW: number, startPillH: number, startPillTopPx: number, startRadius: number, startTint = "#14131a") => {
    const morphU = easeInOutCubic(clamp(tEnd / 0.34, 0, 1));
    const fillU = easeInOutCubic(clamp(tEnd / 0.22, 0, 1));
    const curW = startPillW + (width - startPillW) * morphU;
    const curH = startPillH + (height - startPillH) * morphU;
    const curCy = startPillTopPx + (height / 2 - startPillTopPx) * morphU;
    const curRad = startRadius * (1 - morphU);

    const maxWordW = width * 0.78;
    const baseWordSize = Math.round(unit * 0.098);
    const estCharW = 0.76;
    const rawW = Math.max(1, CONFIG.brandName.length) * baseWordSize * estCharW;
    const wordSize = rawW > maxWordW ? Math.max(36, Math.round(baseWordSize * (maxWordW / rawW))) : baseWordSize;
    const tagSize = Math.round(clamp(unit * 0.036, 26, 46));
    const markBox = Math.round(unit * 0.132);
    const wordIn = easeOutExpo((tEnd - 0.12) / 0.28);
    const tagIn = easeOutExpo((time - CONFIG.taglineAt) / 0.34);
    const markPop = springPop(time - CONFIG.markAt, 19, 0.60);

    return (
      <div
        style={{
          position: "absolute",
          left: "50%",
          top: curCy,
          width: curW,
          height: curH,
          transform: "translate(-50%, -50%)",
          borderRadius: curRad,
          overflow: "hidden",
          backgroundColor: rgba(mixHex("#14131a", startTint, 0.85), 0.76),
          boxShadow: morphU < 0.99 ? `0 30px 90px ${rgba("#000000", 0.65)}, 0 0 0 ${Math.max(0, 1.5 * (1 - morphU))}px ${rgba("#FFFFFF", 0.28)}` : "none",
          zIndex: 50,
        }}
      >
        {renderBackdrop(fillU)}
        <div style={{ position: "absolute", inset: 0, display: "flex", flexDirection: "column", alignItems: "center", justifyContent: "center", padding: Math.round(unit * 0.08), boxSizing: "border-box", gap: Math.round(unit * 0.030) }}>
          <div style={{ fontFamily: `${CONFIG.wordmarkFont}, Archivo Black, sans-serif`, fontWeight: 900, fontSize: wordSize, lineHeight: 0.98, letterSpacing: "-0.03em", color: CONFIG.ink, textAlign: "center", opacity: wordIn, transform: `scale(${(0.86 + 0.14 * wordIn).toFixed(4)})`, textShadow: `0 8px 36px ${rgba(CONFIG.accent, 0.44)}` }}>
            {CONFIG.brandName}
          </div>
          <div style={{ fontFamily: `${CONFIG.uiFont}, Inter, sans-serif`, fontWeight: 500, fontSize: tagSize, lineHeight: 1.24, letterSpacing: "0.01em", color: rgba(CONFIG.ink, 0.88), textAlign: "center", maxWidth: width * 0.82, opacity: tagIn, transform: `translateY(${((1 - tagIn) * unit * 0.020).toFixed(1)}px)` }}>
            {CONFIG.tagline}
          </div>
          {CONFIG.showEndMark && (
            <div style={{ marginTop: Math.round(unit * 0.045), display: "flex", flexDirection: "column", alignItems: "center", gap: Math.round(unit * 0.020), opacity: clamp(markPop * 1.4, 0, 1), transform: `scale(${(0.65 + 0.35 * markPop).toFixed(4)})` }}>
              {renderAppIcon(markBox, CONFIG.accent, customIconUrl)}
              {CONFIG.cta ? (
                <div style={{ fontFamily: `${CONFIG.uiFont}, Inter, sans-serif`, fontWeight: 700, fontSize: Math.round(clamp(unit * 0.022, 18, 28)), letterSpacing: "0.08em", color: rgba(CONFIG.ink, 0.78), textTransform: "uppercase" }}>
                  {CONFIG.cta}
                </div>
              ) : null}
            </div>
          )}
        </div>
      </div>
    );
  };

  // =========================================================================
  // STACK MODE — filmic multi-sender notification stack with world swaps,
  // pure-function spring rows, >4 fade/shrink, hero pill & fast-cut run
  // =========================================================================
  if (CONFIG.mode === "stack") {
    const msgs = CONFIG.stackMessages;
    const isFull = frameMode === "full";
    const stackW = isFull ? width : isPortrait ? Math.round(width * 0.80) : isLandscape ? Math.round(width * 0.42) : Math.round(width * 0.72);
    const stackH = isFull ? height : isPortrait ? Math.round(height * 0.82) : Math.round(height * 1.06);
    const pillW = Math.round(stackW * (isFull && isPortrait ? 0.78 : 0.90));
    const pillH = Math.round(stackW * (isFull && isPortrait ? 0.165 : 0.195));
    const rowStep = pillH + Math.round(pillH * 0.13);
    // Keep hero pill bottom inside 78% height on 9:16 so social UI chrome never covers it
    const stackBottomPct = isFull && isPortrait ? 0.22 : isPortrait ? 0.16 : 0.10;
    const maxPush = isPortrait ? 0.024 : 0.14;
    const originY = isPortrait ? 0.46 : 0.44;
    const camU = easeInOutCubic(clamp(time / Math.max(0.01, CONFIG.endCardAt), 0, 1));
    const camScale = 1.0 + maxPush * camU;
    const endScale = 1.0 + maxPush;
    const endFade = time >= CONFIG.endCardAt ? clamp(1 - (time - CONFIG.endCardAt) / 0.28, 0, 1) : 1;

    // Pick active world from the latest arrived message (including silent: true time-jump entries!)
    let activeWorld: Record<string, any> = {
      asset: CONFIG.stackBgAsset,
      clock: "poster",
      clockTime: CONFIG.clockTime,
      dateText: CONFIG.dateText,
      clockColor: CONFIG.stackClockColor,
      accentColor: CONFIG.accent,
      tone: "dark",
      widget: "none",
      cutAt: 0,
    };
    for (let i = 0; i < msgs.length; i++) {
      const m: Record<string, any> = msgs[i];
      if (time >= m.at && (m.asset || m.clockTime || m.clock || m.silent)) {
        activeWorld = {
          asset: m.asset || activeWorld.asset,
          fgAsset: m.fgAsset !== undefined ? m.fgAsset : (m.asset ? null : activeWorld.fgAsset),
          clock: m.clock || activeWorld.clock,
          clockTopPct: m.clockTopPct !== undefined ? m.clockTopPct : (m.clock ? null : activeWorld.clockTopPct),
          clockTime: m.clockTime || activeWorld.clockTime,
          dateText: m.dateText || activeWorld.dateText,
          clockColor: m.clockColor || activeWorld.clockColor,
          accentColor: m.accentColor || m.accent || activeWorld.accentColor,
          tone: m.tone || activeWorld.tone,
          widget: m.widget !== undefined ? m.widget : "none",
          widgetLabel: m.widgetLabel || "",
          widgetVal: m.widgetVal || "",
          cutAt: m.at,
        };
      }
    }
    // Optional fast-cut montage run with explicit endAt / endBeforeMsg so later calm wallpapers stay intact!
    if (CONFIG.run && CONFIG.runLooks && CONFIG.runLooks.length > 0) {
      const triggerMsg = msgs[CONFIG.run.from];
      const runStart = triggerMsg ? triggerMsg.at + 0.35 : 9999;
      const runEndAt = CONFIG.run.endAt !== undefined
        ? CONFIG.run.endAt
        : CONFIG.run.endBeforeMsg !== undefined && msgs[CONFIG.run.endBeforeMsg]
        ? msgs[CONFIG.run.endBeforeMsg].at
        : CONFIG.endCardAt;
      if (time >= runStart && time < runEndAt) {
        const stepDur = Math.max(2, CONFIG.run.frames) / fps;
        const rIdx = Math.min(CONFIG.runLooks.length - 1, Math.floor((time - runStart) / stepDur));
        const rLook = CONFIG.runLooks[rIdx];
        activeWorld = { ...activeWorld, ...rLook, cutAt: runStart + rIdx * stepDur };
      }
    }

    const bgEntry = assets && activeWorld.asset && assets[activeWorld.asset] ? assets[activeWorld.asset].url : null;
    const fgEntry = assets && activeWorld.fgAsset && assets[activeWorld.fgAsset] ? assets[activeWorld.fgAsset].url : null;
    const cutDt = Math.max(0, time - (activeWorld.cutAt || 0));
    const photoMicroZoom = 1.04 - 0.025 * easeOutExpo(cutDt / 0.20);
    const heroIdx = msgs.findIndex((m: Record<string, any>) => m.hero && !m.silent);
    const heroVisible = heroIdx >= 0 && time >= msgs[heroIdx].at;

    // Exact screen coordinates of the bottom hero/last pill after camScale & transformOriginY
    const unscaledPillCy = (height - stackH) / 2 + stackH * (1 - stackBottomPct) - pillH / 2;
    const originYPx = height * originY;
    const endPillScreenW = pillW * endScale;
    const endPillScreenH = pillH * endScale;
    const endPillScreenCy = originYPx + (unscaledPillCy - originYPx) * endScale;
    const heroTint = heroIdx >= 0 ? (msgs[heroIdx].accent || CONFIG.accent) : (activeWorld.accentColor || CONFIG.accent);

    return (
      <div style={{ position: "relative", width, height, overflow: "hidden", backgroundColor: CONFIG.bgColor }}>
        {!isFull && renderBackdrop()}
        <div style={{ position: "absolute", inset: 0, display: "flex", alignItems: "center", justifyContent: "center", opacity: endFade }}>
          <div
            style={{
              position: "relative",
              width: stackW,
              height: stackH,
              borderRadius: isFull ? 0 : Math.round(unit * (isPortrait ? 0.064 : 0.052)),
              overflow: "hidden",
              transform: `scale(${camScale.toFixed(4)})`,
              transformOrigin: `50% ${Math.round(originY * 100)}%`,
              boxShadow: isFull ? "none" : `0 40px 90px ${rgba("#000000", 0.65)}, 0 0 0 4px ${rgba("#111018", 0.92)}, 0 0 0 5.5px ${rgba("#FFFFFF", 0.16)}`,
              background: CONFIG.bgColor,
            }}
          >
            {bgEntry ? (
              <img src={bgEntry} style={{ position: "absolute", inset: 0, width: "100%", height: "100%", objectFit: "cover", transform: `scale(${photoMicroZoom.toFixed(4)})` }} />
            ) : null}
            <div style={{ position: "absolute", inset: 0, background: activeWorld.tone === "light" ? "linear-gradient(180deg, rgba(255,255,255,0.18) 0%, rgba(0,0,0,0) 40%, rgba(0,0,0,0.28) 100%)" : "linear-gradient(180deg, rgba(0,0,0,0.46) 0%, rgba(0,0,0,0.10) 42%, rgba(0,0,0,0.58) 100%)" }} />

            <div style={{ position: "absolute", left: 0, right: 0, top: activeWorld.clockTopPct || (isFull && isPortrait ? "12.5%" : isPortrait ? "8%" : "10%"), display: "flex", justifyContent: "center" }}>
              {renderClock(activeWorld, stackW)}
            </div>
            {fgEntry && activeWorld.clock === "behind" ? (
              <img src={fgEntry} style={{ position: "absolute", inset: 0, width: "100%", height: "100%", objectFit: "cover", transform: `scale(${photoMicroZoom.toFixed(4)})`, pointerEvents: "none" }} />
            ) : null}
            <div style={{ position: "absolute", left: 0, right: 0, top: isFull && isPortrait ? "28%" : isPortrait ? "25%" : "30%", display: "flex", justifyContent: "center" }}>
              {renderWidget(activeWorld, stackW)}
            </div>

            <div style={{ position: "absolute", left: 0, right: 0, bottom: `${(stackBottomPct * 100).toFixed(1)}%`, display: "flex", justifyContent: "center" }}>
              {msgs.map((msg: Record<string, any>, i: number) => {
                if (msg.silent || time < msg.at) return null;
                const dt = time - msg.at;
                const pop = springPop(dt, 18, 0.68);
                let rowsAbove = 0;
                if (!msg.hero) {
                  for (let j = 0; j < msgs.length; j++) {
                    const other: Record<string, any> = msgs[j];
                    if (j === i || other.silent || time < other.at) continue;
                    if (heroVisible && other.hero) {
                      rowsAbove += springPop(time - other.at, 18, 0.72);
                    } else if (!other.hero && j > i) {
                      rowsAbove += springPop(time - other.at, 18, 0.72);
                    }
                  }
                }
                const yPx = -rowsAbove * rowStep + (1 - pop) * pillH * 0.55;
                // Clean fade & shrink so older pills vanish cleanly without muddy ghosts behind bright skies
                const depthScale = rowsAbove > 2.2 ? Math.max(0.84, 1 - (rowsAbove - 2.2) * 0.08) : 1;
                const depthOpacity = rowsAbove > 2.2 ? clamp(1 - (rowsAbove - 2.2) / 0.75, 0, 1) : 1;
                if (depthOpacity <= 0.01) return null;
                const avUrl = msg.avatar && assets && assets[msg.avatar] ? assets[msg.avatar].url : null;
                const appUrl = msg.appIcon && assets && assets[msg.appIcon] ? assets[msg.appIcon].url : null;
                const phUrl = msg.photo && assets && assets[msg.photo] ? assets[msg.photo].url : null;
                const isAppPush = msg.kind === "app" || (!avUrl && msg.sender === CONFIG.notifTitle);
                const iconUrl = avUrl || appUrl || (isAppPush ? customIconUrl : null);

                return (
                  <div
                    key={i}
                    style={{
                      position: "absolute",
                      bottom: 0,
                      opacity: clamp(dt / 0.10, 0, 1) * depthOpacity,
                      transform: `translateY(${yPx.toFixed(1)}px) scale(${((0.92 + 0.08 * pop) * depthScale).toFixed(4)})`,
                      zIndex: msg.hero ? 20 : 10 + i,
                    }}
                  >
                    {renderNotification({
                      title: msg.sender,
                      text: msg.text,
                      timeLabel: msg.time || "now",
                      amount: msg.amount || "",
                      variant: "dark",
                      w: pillW,
                      h: pillH,
                      radius: Math.round(pillH * 0.24),
                      tintHex: msg.accent || CONFIG.accent,
                      iconBg: msg.accent || CONFIG.accent,
                      avatarUrl: iconUrl,
                      roundAvatar: !isAppPush && Boolean(avUrl || !appUrl),
                      photoUrl: phUrl,
                      letter: isAppPush ? "" : msg.sender,
                      isHero: Boolean(msg.hero),
                    })}
                  </div>
                );
              })}
            </div>

            {!isFull && (
              <div style={{ position: "absolute", inset: 0, borderRadius: "inherit", pointerEvents: "none", boxShadow: `inset 3px 0 14px ${rgba("#FFFFFF", 0.22)}, inset -3px 0 14px ${rgba("#FFFFFF", 0.22)}, inset 0 2px 0 ${rgba("#FFFFFF", 0.34)}` }} />
            )}
          </div>
        </div>

        {time >= CONFIG.endCardAt - 0.0001 && renderPillMorphEndCard(time - CONFIG.endCardAt, endPillScreenW, endPillScreenH, endPillScreenCy, Math.round(endPillScreenH * 0.24), heroTint)}
      </div>
    );
  }

  // =========================================================================
  // LAUNCH MODE — Scene 1: Opening Pills (skipped when phoneFirst / 9:16!)
  // =========================================================================
  if (!phoneFirst && time < CONFIG.dropAt - 0.0001) {
    const p1Pop = springPop(time - CONFIG.pill1At, 20, 0.65);
    const p2Pop = CONFIG.openingPills[1] ? springPop(time - CONFIG.pill2At, 19, 0.62) : 0;
    const pill1W = Math.round(isLandscape ? width * 0.44 : width * 0.62);
    const pill1H = Math.round(unit * 0.128);
    const pill2W = Math.round(pill1W * 0.94);
    const pill2H = Math.round(unit * 0.144);
    const shiftUp = p2Pop * Math.round(pill1H * 0.68);
    const p1Opacity = clamp(time / 0.12, 0, 1);
    const p2Opacity = clamp((time - CONFIG.pill2At) / 0.10, 0, 1);
    const preDrop = clamp((time - (CONFIG.dropAt - 0.14)) / 0.14, 0, 1);
    const groupScale = 1.0 - 0.045 * (preDrop * preDrop);

    return (
      <div style={{ position: "relative", width, height, overflow: "hidden" }}>
        {renderBackdrop()}
        <div style={{ position: "absolute", inset: 0, display: "flex", alignItems: "center", justifyContent: "center", transform: `scale(${groupScale.toFixed(4)})` }}>
          {CONFIG.openingPills[0] && <div style={{ position: "absolute", opacity: p1Opacity, transform: `translateY(${(-shiftUp + (1 - p1Pop) * unit * 0.04).toFixed(1)}px) scale(${(0.84 + 0.16 * p1Pop).toFixed(4)})` }}>
            {renderNotification({ title: CONFIG.notifTitle, text: CONFIG.openingPills[0].text, timeLabel: CONFIG.openingPills[0].time, variant: "light", w: pill1W, h: pill1H, radius: Math.round(pill1H * 0.24) })}
          </div>}
          {time >= CONFIG.pill2At && CONFIG.openingPills[1] && (
            <div style={{ position: "absolute", opacity: p2Opacity, transform: `translateY(${(Math.round(pill1H * 0.62) + (1 - p2Pop) * unit * 0.055).toFixed(1)}px) scale(${(0.82 + 0.18 * p2Pop).toFixed(4)})` }}>
              {renderNotification({ title: CONFIG.notifTitle, text: CONFIG.openingPills[1].text, timeLabel: CONFIG.openingPills[1].time, variant: "light", w: pill2W, h: pill2H, radius: Math.round(pill2H * 0.44) })}
            </div>
          )}
        </div>
      </div>
    );
  }

  // =========================================================================
  // LAUNCH MODE — Scene 2: Phone Lock-Screen Montage (with pill-morph ending)
  // =========================================================================
  const looks = CONFIG.looks;
  let activeIdx = 0;
  for (let i = 0; i < looks.length; i++) {
    if (f >= looks[i].cutFrame) activeIdx = i;
  }
  const look: Record<string, any> = looks[activeIdx] || { cutFrame: 0 };
  const imgEntry = assets && assets[look.asset];
  const fgEntry = look.fgAsset && assets && assets[look.fgAsset];

  const montageStart = phoneFirst ? 0.0 : CONFIG.dropAt;
  const phoneProgress = clamp((time - montageStart) / Math.max(0.01, CONFIG.endCardAt - montageStart), 0, 1);
  const easedPush = 0.65 * phoneProgress + 0.35 * easeInOutCubic(phoneProgress);
  const dropDt = time - montageStart;
  const dropSnap = !phoneFirst && dropDt < 0.28 ? 0.90 + 0.10 * springPop(dropDt, 26, 0.56) : 1.0;
  const camScale = (1.0 + CONFIG.cameraPushAmount * easedPush) * dropSnap;

  const endFade = time >= CONFIG.endCardAt ? clamp(1 - (time - CONFIG.endCardAt) / 0.26, 0, 1) : 1;
  const isFullLaunch = frameMode === "full";
  const basePhoneW = isFullLaunch ? width : Math.round(isPortrait ? width * 0.80 : isLandscape ? width * 0.36 : width * 0.58);
  const basePhoneH = isFullLaunch ? height : Math.round(isPortrait ? height * 0.89 : height * 1.06);
  const phoneRadius = isFullLaunch ? 0 : Math.round(basePhoneW * 0.088);
  const liftY = isPortrait ? 0 : Math.round(easedPush * unit * 0.025);

  const cutDt = Math.max(0, (f - look.cutFrame) / 30);
  const photoMicroZoom = 1.035 - 0.025 * easeOutExpo(cutDt / 0.18);

  const isSwapped = activeIdx >= CONFIG.copySwapIndex;
  const activeCopy = (isSwapped && CONFIG.runCopy[1]) || CONFIG.runCopy[0] || { text: "", time: "" };
  const swapFrame = looks[CONFIG.copySwapIndex] ? looks[CONFIG.copySwapIndex].cutFrame : 99999;
  const swapDt = (f - swapFrame) / 30;
  const textSwapOpacity = isSwapped && swapDt >= 0 && swapDt < 0.10 ? 0.35 + 0.65 * clamp(swapDt / 0.10, 0, 1) : 1;
  const textSwapY = isSwapped && swapDt >= 0 && swapDt < 0.12 ? (1 - easeOutExpo(swapDt / 0.12)) * 8 : 0;

  const pillW = Math.round(basePhoneW * (isFullLaunch && isPortrait ? 0.78 : 0.92));
  const pillH = Math.round(basePhoneW * (isFullLaunch && isPortrait ? 0.18 : 0.215));
  const pillTopPctNum = isPortrait ? 0.53 : 0.51;
  const pillLandPop = phoneFirst ? springPop(time - 0.06, 22, 0.64) : 1;
  const endScale = 1.0 + CONFIG.cameraPushAmount;
  const endPillScreenW = pillW * endScale;
  const endPillScreenH = pillH * endScale;
  const unscaledPillCy = height / 2 + basePhoneH * (pillTopPctNum - 0.5);
  const endPillCy = height * 0.44 + (unscaledPillCy - height * 0.44) * endScale + liftY;

  return (
    <div style={{ position: "relative", width, height, overflow: "hidden", backgroundColor: CONFIG.bgColor }}>
      {!isFullLaunch && renderBackdrop()}

      <div style={{ position: "absolute", inset: 0, display: "flex", alignItems: "center", justifyContent: "center", opacity: endFade, transform: `translateY(${liftY}px) scale(${camScale.toFixed(4)})`, transformOrigin: "50% 44%" }}>
        <div
          style={{
            position: "relative",
            width: basePhoneW,
            height: basePhoneH,
            borderRadius: phoneRadius,
            overflow: "hidden",
            backgroundColor: look.tone === "light" ? "#e8e8ee" : "#0b0b12",
            boxShadow: `0 40px 100px ${rgba("#000000", 0.72)}, 0 0 0 4px ${rgba("#111018", 0.92)}, 0 0 0 5.5px ${rgba("#FFFFFF", 0.16)}`,
          }}
        >
          {imgEntry && imgEntry.url ? (
            <img src={imgEntry.url} style={{ position: "absolute", inset: 0, width: "100%", height: "100%", objectFit: "cover", transform: `scale(${photoMicroZoom.toFixed(4)})` }} />
          ) : (
            <div style={{ position: "absolute", inset: 0, background: `linear-gradient(160deg, ${CONFIG.accent} 0%, ${CONFIG.bgColor} 100%)` }} />
          )}

          <div style={{ position: "absolute", left: 0, right: 0, top: 0, height: "44%", background: look.tone === "light" ? "linear-gradient(180deg, rgba(255,255,255,0.18) 0%, rgba(255,255,255,0) 100%)" : "linear-gradient(180deg, rgba(0,0,0,0.42) 0%, rgba(0,0,0,0) 100%)" }} />

          <div style={{ position: "absolute", left: 0, right: 0, top: look.clockTopPct ? look.clockTopPct : isPortrait ? "9%" : "9.5%", display: "flex", flexDirection: "column", alignItems: "center", justifyContent: "flex-start" }}>
            {renderClock(look, basePhoneW)}
          </div>

          {fgEntry && fgEntry.url && look.clock === "behind" ? (
            <img src={fgEntry.url} style={{ position: "absolute", inset: 0, width: "100%", height: "100%", objectFit: "cover", transform: `scale(${photoMicroZoom.toFixed(4)})`, pointerEvents: "none" }} />
          ) : null}

          <div style={{ position: "absolute", left: 0, right: 0, top: isPortrait ? "32%" : "34%", display: "flex", justifyContent: "center", alignItems: "center" }}>
            {renderWidget(look, basePhoneW)}
          </div>

          {(!phoneFirst || time >= 0.06) && (
            <div style={{ position: "absolute", left: "50%", top: `${Math.round(pillTopPctNum * 100)}%`, transform: `translate(-50%, -50%) translateY(${((1 - pillLandPop) * pillH * 0.5).toFixed(1)}px) scale(${(0.92 + 0.08 * pillLandPop).toFixed(4)})`, opacity: phoneFirst ? clamp((time - 0.06) / 0.10, 0, 1) : 1, zIndex: 10 }}>
              {renderNotification({
                title: CONFIG.notifTitle,
                text: activeCopy.text,
                timeLabel: activeCopy.time,
                variant: "dark",
                w: pillW,
                h: pillH,
                radius: Math.round(pillH * 0.25),
                tintHex: look.accentColor,
                iconBg: CONFIG.accent,
                textSwapOpacity,
                textSwapY,
              })}
            </div>
          )}

          <div style={{ position: "absolute", inset: 0, borderRadius: phoneRadius, pointerEvents: "none", boxShadow: `inset 3px 0 14px ${rgba("#FFFFFF", 0.24)}, inset -3px 0 14px ${rgba("#FFFFFF", 0.24)}, inset 0 2px 0 ${rgba("#FFFFFF", 0.34)}` }} />
        </div>
      </div>

      {/* Seamless Pill-to-End-Card morph (last pill opens into brand end card <= 2.0 s) */}
      {time >= CONFIG.endCardAt - 0.0001 && renderPillMorphEndCard(time - CONFIG.endCardAt, endPillScreenW, endPillScreenH, endPillCy, Math.round(endPillScreenH * 0.25), look.accentColor)}
    </div>
  );
}
