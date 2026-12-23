// size: 1920x1080 or 1080x1920
// Lyric Stage: Giant glowing full moon behind a rooftop performer with ultra-tall condensed stacked display words,
// plus 'serif-flash' mode (dramatic 8-frame giant white editorial serif flash behind the performer's face).
// Edit CONFIG only.

export default function Graphic({ time, frame, fps = 30, width, height, assets = {} }) {
  const CONFIG = {
    mode: "moon-stack", // 'moon-stack' | 'serif-flash'
    accent: "#93C5FD", // cool moonlight halo tint
    warmBulb: "#FDE68A",
    inkColor: "#FFFFFF",
    fontCondensed: "Anton",
    fontSerif: "Playfair Display",
    // Used in 'moon-stack': stacked vertical lines popping onto the moon
    lines: [
      { text: "CLAIM", at: 0.08 },
      { text: "THE", at: 0.24 },
      { text: "MOON", at: 0.38 },
    ],
    // Used in 'serif-flash': dramatic single-word flash behind head
    flashWord: "G·L·O·W",
    edgeSafe: "cover", // 'cover' | 'full-figure'
    performerScale: 1.04,
    performerX: 0.15, // slight right offset keeps moon-stack 100% readable on left
    performerY: 0.0,
    performerAlignY: 0.08,
    duration: 0.633,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const isPortrait = height > width;
  const unit = Math.min(width, height);
  const t = Math.max(0, time);
  const dur = Math.max(0.08, C.duration);
  const u = Math.min(1, t / dur);
  const grainSeed = (frame % 24) + 1;

  const camScale = C.mode === "serif-flash" ? 1.05 - 0.05 * u : 1.0 + 0.05 * u;

  // Edge-safe performer rect inside SVG viewBox
  const computePerformerRect = (asset) => {
    const aw = Math.max(1, asset.width || 1920);
    const ah = Math.max(1, asset.height || 1080);
    const coverScale = Math.max(width / aw, height / ah);
    const px = isPortrait ? 0 : (C.performerX || 0);
    if (C.edgeSafe === "cover") {
      const reqScale = Math.max(1.0, C.performerScale || 1.0, 1 + 2 * Math.abs(px));
      const imgW = aw * coverScale * reqScale;
      const imgH = ah * coverScale * reqScale;
      let imgX = (width - imgW) / 2 + px * width;
      let imgY = (height - imgH) * (C.performerAlignY ?? 0.08) + (C.performerY || 0) * height;
      imgX = Math.min(0, Math.max(width - imgW, imgX));
      imgY = Math.min(0, Math.max(height - imgH, imgY));
      return { imgX, imgY, imgW, imgH };
    }
    const containScale = isPortrait ? (height * 0.72) / ah : coverScale;
    const imgW = aw * containScale * (C.performerScale || 0.94);
    const imgH = ah * containScale * (C.performerScale || 0.94);
    const imgX = (width - imgW) / 2 + px * width;
    const imgY = (height - imgH) + (C.performerY || 0) * height;
    return { imgX, imgY, imgW, imgH };
  };

  // Giant procedural cratered moon
  const moonDiam = Math.round(unit * (isPortrait ? 0.90 : 0.94));
  const moonLeft = isPortrait ? (width - moonDiam) / 2 : width * 0.56 - moonDiam / 2;
  const moonTop = isPortrait ? height * 0.10 : height * 0.03;

  const renderMoon = () => (
    <>
      <div
        style={{
          ...A,
          inset: 0,
          zIndex: 5,
          background: `radial-gradient(circle at ${isPortrait ? "50% 34%" : "56% 48%"}, color-mix(in srgb, ${C.accent} 44%, rgba(255,255,255,0.42)) 0%, color-mix(in srgb, ${C.accent} 16%, transparent) 44%, transparent 72%)`,
        }}
      />
      <div
        style={{
          ...A,
          left: moonLeft,
          top: moonTop,
          width: moonDiam,
          height: moonDiam,
          borderRadius: "50%",
          zIndex: 6,
          overflow: "hidden",
        }}
      >
        <svg width={moonDiam} height={moonDiam} viewBox="0 0 400 400" style={{ display: "block" }}>
          <defs>
            <radialGradient id="moonFace" cx="42%" cy="38%" r="64%">
              <stop offset="0%" stopColor="#FFFFFF" />
              <stop offset="50%" stopColor="#E4EBF4" />
              <stop offset="84%" stopColor="#B4C3D8" />
              <stop offset="100%" stopColor="#7286A1" />
            </radialGradient>
            <filter id="moonMariaBlur" x="-20%" y="-20%" width="140%" height="140%">
              <feGaussianBlur stdDeviation="14" />
            </filter>
          </defs>
          <circle cx="200" cy="200" r="200" fill="url(#moonFace)" />
          <g filter="url(#moonMariaBlur)">
            <ellipse cx="145" cy="135" rx="74" ry="52" fill="#7D8FA8" style={{ opacity: 0.36 }} transform="rotate(-18 145 135)" />
            <ellipse cx="255" cy="155" rx="58" ry="68" fill="#6F829C" style={{ opacity: 0.30 }} transform="rotate(14 255 155)" />
            <ellipse cx="178" cy="245" rx="82" ry="48" fill="#8294AD" style={{ opacity: 0.28 }} transform="rotate(-8 178 245)" />
            <circle cx="112" cy="215" r="34" fill="#6D8099" style={{ opacity: 0.30 }} />
            <circle cx="268" cy="252" r="42" fill="#7A8CA5" style={{ opacity: 0.26 }} />
            <circle cx="215" cy="96" r="28" fill="#8193AC" style={{ opacity: 0.26 }} />
            <circle cx="290" cy="195" r="24" fill="#667891" style={{ opacity: 0.30 }} />
            <circle cx="150" cy="295" r="26" fill="#6C7E98" style={{ opacity: 0.28 }} />
          </g>
        </svg>
      </div>
    </>
  );

  // Auto-size serif-flash word to span frame width cleanly around performer head
  const flashWord = (C.flashWord || "GLOW").toUpperCase();
  const flashBase = Math.round(unit * (isPortrait ? 0.28 : 0.30));
  const flashFont = Math.max(
    42,
    Math.min(flashBase, Math.floor((width * 0.90) / Math.max(2.5, flashWord.length * 0.68))),
  );

  // Auto-size moon-stack lines cleanly for 3..14 char words with generous vertical breathing room
  const stackLines = C.lines || [];
  let maxStackLen = 1;
  for (let i = 0; i < stackLines.length; i++) {
    maxStackLen = Math.max(maxStackLen, stackLines[i].text.length);
  }
  const stackColW = isPortrait ? width * 0.84 : width * 0.36;
  const stackBaseH = Math.round((height * (isPortrait ? 0.38 : 0.62)) / Math.max(2, stackLines.length));
  const stackFont = Math.max(
    36,
    Math.min(stackBaseH, Math.floor(stackColW / Math.max(2.5, maxStackLen * 0.44))),
  );

  const perfRect = assets.performer ? computePerformerRect(assets.performer) : null;

  // Split serif-flash word left/right of center when performer is present in 16:9 so all letters read cleanly!
  const splitFlash = Boolean(C.mode === "serif-flash" && assets.performer && !isPortrait && flashWord.length >= 4);
  const flashHalf = Math.ceil(flashWord.length / 2);
  const flashLeft = flashWord.slice(0, flashHalf).replace(/[·.\s]+$/, "");
  const flashRight = flashWord.slice(flashHalf).replace(/^[·.\s]+/, "");

  return (
    <div style={{ ...A, inset: 0, width, height, overflow: "hidden", background: "#0b162c" }}>
      <div style={{ ...A, inset: 0, transform: `scale(${camScale})`, transformOrigin: "50% 48%" }}>
        {/* LAYER 1: Night rooftop skyline — well-lit blue hour so rooftop & city lights read at a glance */}
        {assets.set ? (
          <img
            src={assets.set.url}
            style={{
              ...A,
              inset: 0,
              width: "100%",
              height: "100%",
              objectFit: "cover",
              filter: "brightness(0.84) contrast(1.08) saturate(1.12)",
            }}
          />
        ) : (
          <div
            style={{
              ...A,
              inset: 0,
              background: `radial-gradient(ellipse at 50% 40%, color-mix(in srgb, ${C.accent} 32%, #15284c), #091326 80%)`,
            }}
          />
        )}

        {/* Giant Glowing Full Moon */}
        {renderMoon()}

        {/* Subtle warm distant rooftop bokeh bulbs */}
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0, zIndex: 8, pointerEvents: "none" }}>
          <defs>
            <radialGradient id="moonBulbBokeh" cx="50%" cy="50%" r="50%">
              <stop offset="0%" stopColor="#FFFDF5" stopOpacity="0.95" />
              <stop offset="32%" stopColor={C.warmBulb} stopOpacity="0.54" />
              <stop offset="100%" stopColor={C.warmBulb} stopOpacity="0" />
            </radialGradient>
          </defs>
          {[0.08, 0.16, 0.24, 0.76, 0.84, 0.92].map((fx, bi) => (
            <circle key={`mb-${bi}`} cx={width * fx} cy={height * 0.66} r={unit * 0.018} fill="url(#moonBulbBokeh)" />
          ))}
        </svg>

        {/* LAYER 2 (BEHIND performer): Giant Serif Flash OR Ultra-Condensed Moon Stack */}
        {C.mode === "serif-flash" ? (
          splitFlash ? (
            <div
              style={{
                ...A,
                left: "4%",
                right: "4%",
                top: "50%",
                transform: `translateY(-50%) scale(${1.06 - 0.06 * u})`,
                display: "flex",
                alignItems: "center",
                justifyContent: "space-between",
                zIndex: 14,
              }}
            >
              {[flashLeft, flashRight].map((part, pi) => (
                <span
                  key={`fp-${pi}`}
                  style={{
                    fontFamily: `"${C.fontSerif}", serif`,
                    fontWeight: 900,
                    fontSize: flashFont,
                    letterSpacing: "0.06em",
                    color: C.inkColor,
                    whiteSpace: "nowrap",
                    textShadow: `0 0 ${Math.round(flashFont * 0.14)}px color-mix(in srgb, ${C.accent} 45%, #FFFFFF), 0 12px 32px rgba(0,0,0,0.55)`,
                  }}
                >
                  {part}
                </span>
              ))}
            </div>
          ) : (
            <div
              style={{
                ...A,
                inset: 0,
                display: "flex",
                alignItems: isPortrait ? "flex-start" : "center",
                justifyContent: "center",
                paddingTop: isPortrait ? height * 0.18 : 0,
                zIndex: 14,
              }}
            >
              <span
                style={{
                  fontFamily: `"${C.fontSerif}", serif`,
                  fontWeight: 900,
                  fontSize: flashFont,
                  letterSpacing: "0.06em",
                  color: C.inkColor,
                  whiteSpace: "nowrap",
                  textShadow: `0 0 ${Math.round(flashFont * 0.14)}px color-mix(in srgb, ${C.accent} 45%, #FFFFFF), 0 12px 32px rgba(0,0,0,0.55)`,
                  transform: `scale(${1.06 - 0.06 * u})`,
                }}
              >
                {flashWord}
              </span>
            </div>
          )
        ) : (
          <div
            style={{
              ...A,
              left: isPortrait ? width * 0.08 : width * 0.07,
              top: isPortrait ? height * 0.10 : height * 0.12,
              width: stackColW,
              display: "flex",
              flexDirection: "column",
              alignItems: isPortrait ? "center" : "flex-start",
              justifyContent: "flex-start",
              gap: Math.round(stackFont * 0.16),
              zIndex: 14,
            }}
          >
            {stackLines.map((ln, li) => {
              if (t < ln.at) return null;
              const lp = Math.min(1, (t - ln.at) / 0.14);
              const le = 1 - Math.pow(1 - lp, 3);
              return (
                <div
                  key={`ms-${li}`}
                  style={{
                    fontFamily: `"${C.fontCondensed}", "Oswald", Inter, sans-serif`,
                    fontWeight: 400,
                    fontSize: stackFont,
                    lineHeight: 0.92,
                    letterSpacing: "-0.02em",
                    color: C.inkColor,
                    textTransform: "uppercase",
                    transformOrigin: isPortrait ? "50% 50%" : "0% 50%",
                    transform: `translateY(${(1 - le) * 28}px) scaleX(0.78) scaleY(${1.14 * (0.85 + 0.15 * le)})`,
                    textShadow: "0 6px 24px rgba(4,8,18,0.82), 0 0 18px rgba(0,0,0,0.48)",
                    whiteSpace: "nowrap",
                  }}
                >
                  {ln.text}
                </div>
              );
            })}
          </div>
        )}

        {/* LAYER 3: Integrated cut-out performer (eroded+softened matte, moonlit rim INSIDE matte ONLY, ZERO outer glow, ZERO hue-rotate) */}
        {assets.performer && perfRect ? (
          <svg
            width={width}
            height={height}
            viewBox={`0 0 ${width} ${height}`}
            style={{ ...A, inset: 0, width: "100%", height: "100%", zIndex: 20, pointerEvents: "none" }}
          >
            <defs>
              <filter id="moonPersonInt" colorInterpolationFilters="sRGB" x="0%" y="0%" width="100%" height="100%">
                <feMorphology in="SourceAlpha" operator="erode" radius="1.5" result="eroded" />
                <feGaussianBlur in="eroded" stdDeviation="0.9" result="softAlpha" />
                {/* Natural skin + cool moonlit black level — ZERO hue-rotate! */}
                <feComponentTransfer in="SourceGraphic" result="graded">
                  <feFuncR type="linear" slope="1.06" intercept="0.020" />
                  <feFuncG type="linear" slope="1.07" intercept="0.025" />
                  <feFuncB type="linear" slope="1.10" intercept="0.036" />
                </feComponentTransfer>
                <feComposite in="graded" in2="softAlpha" operator="in" result="cleanPerson" />
                {/* Bright lunar backlight rim wrap strictly INSIDE matte */}
                <feComponentTransfer in="softAlpha" result="invAlpha">
                  <feFuncA type="table" tableValues="1 0" />
                </feComponentTransfer>
                <feGaussianBlur in="invAlpha" stdDeviation="16" result="invBlur" />
                <feOffset in="invBlur" dx="0" dy="6" result="moonRimMask" />
                <feFlood floodColor={C.accent} floodOpacity="0.44" result="moonFlood" />
                <feComposite in="moonFlood" in2="moonRimMask" operator="in" result="moonRaw" />
                <feComposite in="moonRaw" in2="softAlpha" operator="in" result="moonIn" />
                <feBlend in="cleanPerson" in2="moonIn" mode="screen" result="litPerson" />
                <feComposite in="litPerson" in2="softAlpha" operator="in" />
              </filter>

              <filter id="moonMatteMask" colorInterpolationFilters="sRGB" x="0%" y="0%" width="100%" height="100%">
                <feMorphology in="SourceAlpha" operator="erode" radius="1.5" result="eroded" />
                <feGaussianBlur in="eroded" stdDeviation="0.9" result="softAlpha" />
                <feFlood floodColor="#FFFFFF" floodOpacity="1" result="w" />
                <feComposite in="w" in2="softAlpha" operator="in" />
              </filter>
              <mask id="moonPersonMask" maskUnits="userSpaceOnUse" x="0" y="0" width={width} height={height}>
                <image
                  href={assets.performer.url}
                  x={perfRect.imgX}
                  y={perfRect.imgY}
                  width={perfRect.imgW}
                  height={perfRect.imgH}
                  preserveAspectRatio="xMidYMid slice"
                  filter="url(#moonMatteMask)"
                />
              </mask>
              <linearGradient id="moonKeyGrad" x1="50%" y1="0%" x2="50%" y2="85%">
                <stop offset="0%" stopColor={C.accent} stopOpacity="0.34" />
                <stop offset="55%" stopColor={C.accent} stopOpacity="0.12" />
                <stop offset="100%" stopColor={C.accent} stopOpacity="0" />
              </linearGradient>
            </defs>

            <image
              href={assets.performer.url}
              x={perfRect.imgX}
              y={perfRect.imgY}
              width={perfRect.imgW}
              height={perfRect.imgH}
              preserveAspectRatio="xMidYMid slice"
              filter="url(#moonPersonInt)"
            />

            <rect
              x="0"
              y="0"
              width={width}
              height={height}
              fill="url(#moonKeyGrad)"
              mask="url(#moonPersonMask)"
              style={{ mixBlendMode: "soft-light" }}
            />
          </svg>
        ) : null}

        {/* Moonlit mist haze wrapping subtly IN FRONT of performer */}
        <div
          style={{
            ...A,
            inset: 0,
            zIndex: 25,
            pointerEvents: "none",
            background: `radial-gradient(circle at ${isPortrait ? "50% 34%" : "56% 48%"}, color-mix(in srgb, ${C.accent} 18%, rgba(255,255,255,0.16)) 0%, transparent 56%)`,
            mixBlendMode: "screen",
          }}
        />

        {/* Gentle moonlit vignette */}
        <div
          style={{
            ...A,
            inset: 0,
            zIndex: 35,
            pointerEvents: "none",
            background: "radial-gradient(ellipse at 50% 46%, transparent 60%, rgba(4,8,18,0.40) 100%)",
          }}
        />

        {/* Shared subtle film grain */}
        <svg
          width={width}
          height={height}
          viewBox={`0 0 ${width} ${height}`}
          style={{ ...A, inset: 0, zIndex: 38, pointerEvents: "none", opacity: 0.045, mixBlendMode: "overlay" }}
        >
          <filter id="moonGrain" x="0%" y="0%" width="100%" height="100%">
            <feTurbulence type="fractalNoise" baseFrequency="0.78" numOctaves="2" seed={grainSeed} />
            <feColorMatrix type="saturate" values="0" />
          </filter>
          <rect x="0" y="0" width={width} height={height} filter="url(#moonGrain)" />
        </svg>
      </div>
    </div>
  );
}
