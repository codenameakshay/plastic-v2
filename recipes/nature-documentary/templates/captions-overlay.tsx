// size: 1080x1920 (9:16) or 1920x1080 (16:9)
// Nature documentary — quiet burned-in caption overlay for 9:16 social posts.
// Same fixed safe position in every shot; max two lines; soft bottom gradient; zero karaoke bounce.
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height }) {
  const CONFIG = {
    fontFamily: "Cormorant Garamond",     // Documentary book serif (override for any brand font)
    fontWeight: 600,                      // Crisp on mobile screens over moving footage
    fontStyle: "normal",                  // 'normal' | 'italic'
    ink: "#F4F6F5",                       // Soft documentary off-white text
    accent: "#8EBAB2",                    // Optional tint for subtle gradient undertone
    scrimBg: "#040A0B",                   // Deep cool charcoal-teal gradient base
    gradientOpacity: 0.72,                // Soft bottom gradient strength (0..0.92)
    fadeIn: 0.16,                         // Gentle opacity reveal per line (s)
    fadeOut: 0.14,                        // Gentle opacity exit per line (s)
    fontWidthPct: 0.052,                  // 5.2% of frame width at 9:16 (auto-clamped at 16:9)
    bottomPct: 0.23,                      // Fixed bottom anchor (keeps text inside 12%–78% phone safe band)
    leftPct: 0.08,                        // Left phone safe margin (8%..86% width clears right UI rail)
    rightPct: 0.14,                       // Right phone safe margin (100% - 86% = 14%)
    textAlign: "left",                    // 'left' | 'center'
    duration: 6.0,                        // Total overlay duration in seconds
    lines: [                              // Ordered list of short captions (<= 2 lines each)
      { start: 0.25, end: 2.90, text: "Beneath the morning hush,\na small ritual begins." },
      { start: 3.15, end: 5.75, text: "Neither creature wishes\nto move first." },
    ],
  };

  const C = CONFIG;
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const easeOutCubic = (u) => 1 - Math.pow(1 - clamp(u, 0, 1), 3);
  const easeInOutSine = (u) => -(Math.cos(Math.PI * clamp(u, 0, 1)) - 1) / 2;

  const hexToRgb = (hex) => {
    const h = String(hex || "#040A0B").replace("#", "");
    const f = h.length === 3 ? h.split("").map((c) => c + c).join("") : h.slice(0, 6);
    const n = parseInt(f, 16) || 0;
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  const rgba = (hex, a) => {
    const [r, g, b] = hexToRgb(hex);
    return `rgba(${r}, ${g}, ${b}, ${a})`;
  };

  const t = clamp(time, 0, C.duration);
  const isPortrait = height > width;

  // Find active line for this frame
  const active = (C.lines || []).find((ln) => t >= ln.start && t <= ln.end) || null;

  let lineOpacity = 0;
  let liftPx = 0;
  if (active) {
    const enter = easeOutCubic((t - active.start) / Math.max(0.04, C.fadeIn));
    const exit = 1 - easeInOutSine((t - (active.end - C.fadeOut)) / Math.max(0.04, C.fadeOut));
    lineOpacity = clamp(enter * exit, 0, 1);
    liftPx = Math.round((1 - enter) * Math.min(width, height) * 0.008);
  }

  // Exact 5.2% of width on 9:16; keep tasteful readable scale if reused on 16:9
  const fontSize = Math.round(isPortrait ? width * C.fontWidthPct : height * 0.046);
  const leftPx = Math.round(width * (isPortrait ? C.leftPct : 0.12));
  const rightPx = Math.round(width * (isPortrait ? C.rightPct : 0.12));
  const bottomPx = Math.round(height * (isPortrait ? C.bottomPct : 0.09));

  // Soft bottom gradient stays gently visible while captions are active so cuts never flash
  const gradAlpha = active ? C.gradientOpacity * Math.max(0.35, lineOpacity) : 0;

  return (
    <div
      style={{
        position: "relative",
        width,
        height,
        overflow: "hidden",
        background: "transparent",
        pointerEvents: "none",
      }}
    >
      {/* Soft borderless gradient below captions (never a hard rectangle) */}
      {gradAlpha > 0.01 && (
        <div
          style={{
            position: "absolute",
            left: 0,
            right: 0,
            bottom: 0,
            height: `${isPortrait ? 44 : 30}%`,
            opacity: gradAlpha,
            background: `linear-gradient(180deg, ${rgba(C.scrimBg, 0)} 0%, ${rgba(C.scrimBg, 0.36)} 38%, ${rgba(C.scrimBg, 0.78)} 78%, ${rgba(C.scrimBg, 0.94)} 100%)`,
          }}
        />
      )}

      {/* Fixed-position two-line documentary caption inside phone safe area */}
      {active && lineOpacity > 0.005 && (
        <div
          style={{
            position: "absolute",
            left: leftPx,
            right: rightPx,
            bottom: bottomPx,
            textAlign: C.textAlign,
            fontFamily: `"${C.fontFamily}", "Cormorant Garamond", Inter, sans-serif`,
            fontSize,
            fontWeight: C.fontWeight,
            fontStyle: C.fontStyle,
            lineHeight: 1.18,
            letterSpacing: "0.01em",
            color: C.ink,
            opacity: lineOpacity,
            transform: `translateY(${liftPx}px)`,
            textShadow: "0 2px 16px rgba(0,0,0,0.88), 0 1px 4px rgba(0,0,0,0.72)",
            whiteSpace: "pre-line",
            display: "-webkit-box",
            WebkitLineClamp: 2,
            WebkitBoxOrient: "vertical",
            overflow: "hidden",
          }}
        >
          {active.text}
        </div>
      )}
    </div>
  );
}
