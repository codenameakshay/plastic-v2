// size: 1920x1080 (16:9) or 1080x1920 (9:16)
// Typed story (Round 2) — serene closing card matching the opening rain-night light (or dark composer ground).
// Supports optional custom mark image via assets[CONFIG.markAsset], else renders CONFIG.markPaths SVG.
// Edit CONFIG only.

export default function Graphic({ time, width, height, assets = {} }) {
  const CONFIG = {
    name: "Linden", // Brand / product name
    accent: "#2B5B84", // Single brand accent
    theme: "paper", // "paper" | "dark"
    light: "rain-night", // Matches Entry 1 ("rain-night" | "cold-2am" | "morning-sun" | "warm-lamp" | "winter-grey")
    ground: "", // Optional explicit background hex override
    ending: "Keep looking.", // Quiet closing line
    fontDisplay: "Fraunces",
    fontSans: "Plus Jakarta Sans",
    markAsset: "", // Optional asset key in `assets` (non-square logos preserve aspect)
    markRadius: 0, // Opt-in corner radius for markAsset
    markViewBox: "0 0 32 32", // SVG viewBox for markPaths (any aspect/bounds)
    markPaths: [
      { d: "M22.8 8.4A10.2 10.2 0 1 0 25.4 19.6", fill: false, strokeWidth: 2.8 },
      { d: "M16 16m-3.1 0a3.1 3.1 0 1 0 6.2 0a3.1 3.1 0 1 0-6.2 0", fill: true, strokeWidth: 0 },
    ],
    duration: 1.8,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const easeOutCubic = (u) => 1 - Math.pow(1 - clamp(u, 0, 1), 3);
  const hexToRgb = (hex) => {
    const h = String(hex || "#2B5B84").replace("#", "").trim();
    const f = h.length === 3 ? h.split("").map((ch) => ch + ch).join("") : h.slice(0, 6);
    const n = parseInt(f, 16);
    if (Number.isNaN(n)) return [43, 91, 132];
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  const rgba = (hex, a) => {
    const [r, g, b] = hexToRgb(hex);
    return `rgba(${r},${g},${b},${clamp(a, 0, 1).toFixed(3)})`;
  };

  const isDark = C.theme === "dark";
  const bg = C.ground || (isDark ? "#0B0C10" : C.light === "rain-night" ? "#E6EBF1" : "#F6F3EC");
  const ink = isDark ? "#F4F2EE" : "#14171C";
  const inkMuted = isDark ? "#7E8290" : "#687280";
  const accent = C.accent || "#2B5B84";
  const isPortrait = height > width;
  const unit = Math.min(width, height);

  const nameLenFactor = C.name.length > 9 ? clamp(10.5 / C.name.length, 0.56, 1) : 1;
  const brandSize = Math.round(unit * (isPortrait ? 0.095 : 0.072) * nameLenFactor);
  const endingSize = Math.round(unit * (isPortrait ? 0.036 : 0.025));

  const enter = easeOutCubic(time / 0.42);
  const drift = Math.sin(time * 0.7) * unit * 0.002;
  const exit = C.duration > 1.0 ? 1 - 0.14 * clamp((time - (C.duration - 0.45)) / 0.45, 0, 1) : 1;
  const scale = 0.985 + 0.015 * enter + (time / Math.max(0.5, C.duration)) * 0.012;

  const drops = (C.light === "rain-night")
    ? Array.from({ length: 10 }, (_, i) => ({
        x: ((i * 73 + 19) % 100),
        y: (((time * (0.22 + (i % 4) * 0.06) + i * 0.21) % 1.35) - 0.2) * 100,
        len: 8 + (i % 4) * 5,
        op: isDark ? (0.10 + (i % 3) * 0.04) : (0.07 + (i % 3) * 0.03),
      }))
    : [];

  return (
    <div style={{
      position: "relative", width, height, overflow: "hidden", background: bg,
      display: "flex", flexDirection: "column", alignItems: "center", justifyContent: "center",
    }}>
      <div style={{
        ...A, inset: 0, pointerEvents: "none",
        background: `radial-gradient(ellipse 74% 62% at 44% 26%, ${isDark ? rgba(accent, 0.14) : "rgba(182,198,218,0.34)"} 0%, transparent 72%)`,
      }} />
      {drops.map((d, i) => (
        <div key={i} style={{
          ...A, left: `${d.x}%`, top: `${d.y.toFixed(1)}%`, width: 3, height: `${d.len}%`,
          borderRadius: 4,
          background: isDark
            ? "linear-gradient(180deg, transparent, rgba(185,212,240,0.75), transparent)"
            : "linear-gradient(180deg, transparent, rgba(58,78,104,0.6), transparent)",
          transform: "rotate(7deg)", filter: "blur(2.5px)", opacity: d.op,
        }} />
      ))}

      <div style={{
        position: "relative",
        display: "flex", flexDirection: "column", alignItems: "center",
        opacity: enter * exit,
        transform: `translateY(${drift + (1 - enter) * unit * 0.016}px) scale(${scale.toFixed(4)})`,
      }}>
        <div style={{ display: "flex", alignItems: "center", gap: Math.round(unit * 0.022) }}>
          {C.markAsset && assets && assets[C.markAsset] && assets[C.markAsset].url ? (
            <img src={assets[C.markAsset].url} style={{
              height: Math.round(brandSize * 0.74), width: "auto", maxWidth: Math.round(brandSize * 1.8),
              objectFit: "contain", borderRadius: C.markRadius || 0, flexShrink: 0,
            }} />
          ) : (
            <svg width={Math.round(brandSize * 0.74)} height={Math.round(brandSize * 0.74)} viewBox={C.markViewBox || "0 0 32 32"}>
              {C.markPaths.map((p, i) => (
                <path key={i} d={p.d} style={{
                  fill: p.fill ? accent : "none",
                  stroke: p.fill ? "none" : accent,
                  strokeWidth: p.strokeWidth || 0,
                  strokeLinecap: "round",
                }} />
              ))}
            </svg>
          )}
          <div style={{
            fontFamily: `${C.fontDisplay}, Georgia, serif`,
            fontSize: brandSize, fontWeight: 600,
            letterSpacing: "-0.028em", color: ink, lineHeight: 1,
          }}>{C.name}</div>
        </div>
        {C.ending ? (
          <div style={{
            marginTop: Math.round(unit * 0.026),
            fontFamily: `${C.fontSans}, Inter, sans-serif`,
            fontSize: endingSize, fontWeight: 400,
            letterSpacing: "0.015em", color: inkMuted,
            maxWidth: Math.round(width * 0.78), textAlign: "center", lineHeight: 1.3, textWrap: "balance",
          }}>{C.ending}</div>
        ) : null}
      </div>

      <svg width={width} height={height} style={{
        ...A, inset: 0, pointerEvents: "none",
        opacity: isDark ? 0.05 : 0.04,
        mixBlendMode: isDark ? "screen" : "multiply",
      }}>
        <filter id="ts-end-grain-r2">
          <feTurbulence type="fractalNoise" baseFrequency="0.72" numOctaves="2" stitchTiles="stitch" />
          <feColorMatrix type="saturate" values="0" />
        </filter>
        <rect width={width} height={height} filter="url(#ts-end-grain-r2)" />
      </svg>
    </div>
  );
}
