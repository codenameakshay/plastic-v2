// size: 1920x1080 (adapts to 1080x1920)
// App journey: the 3D blue route road pulls back into a rounded photo inside a dark social post,
// the caption types on character-by-character as the camera punches in and tracks right,
// and the next destination lights up with a vibrant lime glow.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
// Assets (optional): avatar = traveller profile portrait.
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, width, height, assets }) {
  const CONFIG = {
    darkBg: "#1d1d1d",
    accent: "#0472fb",
    glowAccent: "#96f016",
    handle: "Maya",
    followLabel: "Follow",
    timestamp: "2 Days ago",
    captionPrefix: "Lighthouse Ridge DONE! Otw to ",
    nextDestination: "Harbour Point",
    // Key timings (clip runs ~4.27s, global 28.87s - 33.13s)
    pullBackEnd: 0.42,
    typeStart: 0.14,
    typeEnd: 3.12,
    punchInAt: 1.24,
    punchInEnd: 1.54,
    panStart: 1.52,
    panEnd: 3.30,
    glowStart: 3.14,
    glowEnd: 3.52,
    blurSamples: 8,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const clamp = (x, a, b) => Math.max(a, Math.min(b, x));
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x, 0, 1), 3);
  const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -10 * clamp(x, 0, 1)));
  const easeInOutCubic = (x) => {
    const t = clamp(x, 0, 1);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };

  const portrait = height > width;
  const W = portrait ? 1080 : 1920;
  const H = portrait ? 1920 : 1080;
  const fitScale = Math.min(width / W, height / H);

  const avatar = assets && assets.avatar;
  const fullCaption = C.captionPrefix + C.nextDestination;
  const parseHex = (hex) => {
    const h = (hex || "#000000").replace("#", "");
    const full = h.length === 3 ? h.split("").map((c) => c + c).join("") : h;
    return [parseInt(full.slice(0, 2), 16), parseInt(full.slice(2, 4), 16), parseInt(full.slice(4, 6), 16)];
  };
  const mixHex = (a, b, t) => {
    const [r1, g1, b1] = parseHex(a);
    const [r2, g2, b2] = parseHex(b);
    const r = Math.round(r1 + (r2 - r1) * t);
    const g = Math.round(g1 + (g2 - g1) * t);
    const bl = Math.round(b1 + (b2 - b1) * t);
    return `#${((1 << 24) + (r << 16) + (g << 8) + bl).toString(16).slice(1)}`;
  };
  const withAlpha = (hex, a) => {
    const [r, g, b] = parseHex(hex);
    return `rgba(${r},${g},${b},${clamp(a, 0, 1).toFixed(3)})`;
  };
  const ribbonMid = mixHex(C.accent, "#ffffff", 0.315);
  const ribbonLight = mixHex(C.accent, "#ffffff", 0.38);
  const ribbonDark = mixHex(ribbonMid, "#000000", 0.07);
  const domeLight = mixHex(C.accent, "#ffffff", 0.34);
  const domeDark = mixHex(C.accent, "#000000", 0.34);
  const verifiedColor = mixHex(C.accent, "#ffffff", 0.16);
  const shadowColor = withAlpha(mixHex(C.accent, "#000000", 0.46), 0.28);
  const glowTextColor = mixHex(C.glowAccent, "#fff8c8", 0.50);
  const captionFontSize = Math.min(35, Math.round((portrait ? 900 : 1000) / Math.max(28, fullCaption.length * 0.62)));

  const renderFrame = (t) => {
    // 1. Pull back from full-screen 3D blue route road into rounded social post attachment (0.0 -> 0.42s)
    const pullP = easeOutExpo(t / C.pullBackEnd);

    // 2. Typing character count (0.25 -> 3.25s)
    const typeP = clamp((t - C.typeStart) / (C.typeEnd - C.typeStart), 0, 1);
    const charCount = Math.floor(typeP * fullCaption.length + 0.001);
    const visiblePrefix = fullCaption.slice(0, Math.min(charCount, C.captionPrefix.length));
    const visibleDest =
      charCount > C.captionPrefix.length
        ? fullCaption.slice(C.captionPrefix.length, charCount)
        : "";

    // 3. Camera punch-in on beat (1.28 -> 1.56s) and smooth rightward pan following typed caption (1.55 -> 3.35s)
    const punchP = easeOutExpo((t - C.punchInAt) / (C.punchInEnd - C.punchInAt));
    const panP = easeInOutCubic((t - C.panStart) / (C.panEnd - C.panStart));
    const holdDrift = clamp((t - C.glowStart) / 1.0, 0, 1);

    // 4. Lime glow blooms on nextDestination (3.25 -> 3.62s)
    const glowP = easeOutCubic((t - C.glowStart) / (C.glowEnd - C.glowStart));

    // Social card dimensions in design space
    const cardW = portrait ? 940 : 1040;
    const cardLeft = (W - cardW) / 2;
    const cardTop = portrait ? 460 : 96;
    const photoW = cardW;
    const photoH = portrait ? 680 : 665;
    const photoTopInCard = 178;

    // Camera starts zoomed right onto the photo card center, then punches into header+caption (~2.42x) and pans right
    const photoCenterX = W / 2;
    const photoCenterY = cardTop + photoTopInCard + photoH / 2;

    const overviewX = W / 2;
    const overviewY = H / 2;
    const headerStartX = portrait ? cardLeft + 340 : cardLeft + 355;
    const headerEndX = portrait ? cardLeft + 625 : cardLeft + 735;
    const headerY = cardTop + 188;

    const initScale = portrait ? 1.9 : 2.15;
    const midScale = portrait ? 0.96 : 0.98;
    const punchScale = portrait ? 1.72 : 2.42;

    let camScale = initScale + (midScale - initScale) * pullP;
    camScale = camScale + (punchScale - midScale) * punchP + holdDrift * 0.03;

    let camX = photoCenterX + (overviewX - photoCenterX) * pullP;
    let camY = photoCenterY + (overviewY - photoCenterY) * pullP;

    const trackX = headerStartX + (headerEndX - headerStartX) * panP;
    camX = camX + (trackX - camX) * punchP;
    camY = camY + (headerY - camY) * punchP;

    // Gentle road puck glide forward while inside the photo card
    const puckFloatY = -clamp(t / 4.2, 0, 1) * 34;

    return (
      <div
        style={{
          ...A,
          left: 0,
          top: 0,
          width: W,
          height: H,
          background: C.darkBg,
          overflow: "hidden",
          fontFamily: "Plus Jakarta Sans, Inter, sans-serif",
        }}
      >
        {/* Camera container */}
        <div
          style={{
            ...A,
            left: 0,
            top: 0,
            width: W,
            height: H,
            transformOrigin: "0 0",
            transform: `translate(${W / 2}px, ${H / 2}px) scale(${camScale}) translate(${-camX}px, ${-camY}px)`,
          }}
        >
          {/* Social Post Container */}
          <div
            style={{
              ...A,
              left: cardLeft,
              top: cardTop,
              width: cardW,
            }}
          >
            {/* Author Header (fades in crisply as pull-back reveals it) */}
            <div
              style={{
                display: "flex",
                alignItems: "center",
                gap: 18,
                opacity: clamp(pullP * 1.4, 0, 1),
              }}
            >
              {/* Circular Avatar */}
              <div
                style={{
                  width: 66,
                  height: 66,
                  borderRadius: "50%",
                  overflow: "hidden",
                  background: "#f0c93a",
                  border: "2px solid rgba(255,255,255,0.14)",
                  flexShrink: 0,
                }}
              >
                {avatar ? (
                  <img
                    src={avatar.url}
                    style={{ width: "100%", height: "100%", objectFit: "cover" }}
                  />
                ) : (
                  <div
                    style={{
                      width: "100%",
                      height: "100%",
                      background: "linear-gradient(135deg, #f59e0b, #fbbf24)",
                    }}
                  />
                )}
              </div>

              <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
                <div style={{ display: "flex", alignItems: "center", gap: 9 }}>
                  <span style={{ fontSize: 30, fontWeight: 700, color: "#f5f5f5", letterSpacing: -0.4 }}>
                    {C.handle}
                  </span>
                  {/* Verified badge */}
                  <svg width={24} height={24} viewBox="0 0 24 24">
                    <circle cx={12} cy={12} r={10} fill={verifiedColor} />
                    <path
                      d="M8 12.4l2.7 2.7 5.5-5.8"
                      fill="none"
                      stroke="#ffffff"
                      strokeWidth={2.4}
                      strokeLinecap="round"
                      strokeLinejoin="round"
                    />
                  </svg>
                  <span style={{ fontSize: 24, fontWeight: 600, color: verifiedColor }}>
                    • {C.followLabel}
                  </span>
                </div>
                <div style={{ fontSize: 19, fontWeight: 500, color: "#767676" }}>
                  {C.timestamp}
                </div>
              </div>
            </div>

            {/* Typing Caption Line with Accent Glow on Next Destination */}
            <div
              style={{
                marginTop: 20,
                height: 56,
                fontSize: captionFontSize,
                fontWeight: 500,
                color: "#eaeaea",
                letterSpacing: -0.4,
                whiteSpace: "pre",
                display: "flex",
                alignItems: "center",
              }}
            >
              <span style={{ whiteSpace: "pre" }}>{visiblePrefix}</span>
              {visibleDest.length > 0 ? (
                <span style={{ position: "relative", display: "inline-block" }}>
                  {/* Soft glow halo behind next destination */}
                  {glowP > 0.01 ? (
                    <span
                      style={{
                        ...A,
                        left: -10,
                        right: -10,
                        top: -4,
                        bottom: -4,
                        borderRadius: 10,
                        background: withAlpha(C.glowAccent, 0.28 * glowP),
                        filter: "blur(8px)",
                        zIndex: 0,
                      }}
                    />
                  ) : null}
                  <span
                    style={{
                      position: "relative",
                      zIndex: 1,
                      fontWeight: glowP > 0.2 ? 600 : 500,
                      color: glowP > 0.05 ? glowTextColor : "#eaeaea",
                      textShadow:
                        glowP > 0.02
                          ? `0 0 ${14 * glowP}px ${C.glowAccent}, 0 0 ${32 * glowP}px ${withAlpha(C.glowAccent, 0.85 * glowP)}`
                          : "none",
                    }}
                  >
                    {visibleDest}
                  </span>
                </span>
              ) : null}
            </div>

            {/* Rounded Photo Attachment showing the 3D Blue Route Road + Glossy Blue Puck */}
            <div
              style={{
                marginTop: 26,
                width: photoW,
                height: photoH,
                borderRadius: 24 * pullP,
                overflow: "hidden",
                background: "#ffffff",
                position: "relative",
                boxShadow: "0 20px 60px rgba(0,0,0,0.42)",
              }}
            >
              {/* Exact projective SVG 3D Blue Route Road reaching 100% flush from top edge to bottom edge! */}
              <svg
                width={photoW}
                height={photoH}
                viewBox={`0 0 ${photoW} ${photoH}`}
                style={{ ...A, inset: 0 }}
              >
                <defs>
                  <linearGradient id="roadGrad" x1="0%" y1="0%" x2="100%" y2="0%">
                    <stop offset="0%" stopColor={ribbonLight} />
                    <stop offset="50%" stopColor={ribbonMid} />
                    <stop offset="100%" stopColor={ribbonDark} />
                  </linearGradient>
                  <radialGradient id="puckDome" cx="44%" cy="34%" r="65%">
                    <stop offset="0%" stopColor={domeLight} />
                    <stop offset="58%" stopColor={C.accent} />
                    <stop offset="100%" stopColor={domeDark} />
                  </radialGradient>
                </defs>
                {/* Wide bold receding route road polygon flush with top (y=0) and bottom (y=photoH) */}
                <polygon
                  points={`${photoW * 0.5 - 92},0 ${photoW * 0.5 + 92},0 ${photoW * 0.5 + 255},${photoH} ${photoW * 0.5 - 255},${photoH}`}
                  fill="url(#roadGrad)"
                />
                {/* Foreshortened 3D glossy navigation coin puck + directional tip */}
                <g transform={`translate(${photoW * 0.5}, ${photoH * 0.52 + puckFloatY})`}>
                  {/* Soft contact shadow on road */}
                  <ellipse cx={0} cy={14} rx={126} ry={52} fill={shadowColor} />
                  {/* Top directional triangle matching route-ribbon */}
                  <polygon points="0,-72 38,-36 -38,-36" fill={C.accent} stroke={C.accent} strokeWidth={5} strokeLinejoin="round" />
                  <polygon points="0,-60 16,-43 -16,-43" fill="#ffffff" />
                  {/* White navigation ring + glossy blue dome */}
                  <ellipse cx={0} cy={0} rx={118} ry={48} fill="#ffffff" />
                  <ellipse cx={0} cy={-2} rx={98} ry={39} fill="url(#puckDome)" />
                </g>
              </svg>
            </div>
          </div>
        </div>
      </div>
    );
  };

  // Real MotionBlur only during the initial pull-back and beat punch-in
  const fastMove = time < C.pullBackEnd || (time >= C.punchInAt && time <= C.punchInEnd);

  return (
    <div style={{ ...A, left: 0, top: 0, width, height, background: C.darkBg, overflow: "hidden" }}>
      <div
        style={{
          ...A,
          left: (width - W * fitScale) / 2,
          top: (height - H * fitScale) / 2,
          width: W,
          height: H,
          transformOrigin: "0 0",
          transform: `scale(${fitScale})`,
          overflow: "hidden",
        }}
      >
        <MotionBlur
          time={time}
          shutter={fastMove ? 180 : 0}
          samples={C.blurSamples}
          render={renderFrame}
        />
      </div>
    </div>
  );
}
