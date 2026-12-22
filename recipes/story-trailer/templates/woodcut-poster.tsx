// size: 1920x1080 or 1080x1920
// Story trailer — Scene 8: Stark high-contrast two-tone woodcut poster face on aged folded cream paper + cleanly cut upright standing figure planted squarely between the closing words (or replacing the letter I).
// Edit CONFIG only. Set figureMode: "between" | "replace-i". Times are seconds from start of THIS clip (24 fps).

export default function Graphic({ time, width, height, assets }) {
  const CONFIG = {
    word1: "THE",
    word2: "MONSTER",
    figureMode: "between", // "between" (standing figure planted cleanly between word1 & word2) | "replace-i" (figure replaces "I" in word2)
    word1At: 0.042,
    word2At: 0.208,
    paper: "#cbcab8",
    ink: "#101413",
    font: "Archivo Black",
    faceCropY: "50%",
    duration: 1.958,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const isPortrait = height > width;
  const clamp01 = (v) => Math.max(0, Math.min(1, v));
  const expoOut = (u) => (u >= 1 ? 1 : 1 - Math.pow(2, -10 * u));

  const w1 = String(C.word1 || "").trim();
  const w2 = String(C.word2 || "").trim();
  const totalChars = Math.max(4, w1.length + w2.length + (w1 && w2 ? 1.5 : 0));

  // Giant heavy poster display type spanning ~92% of poster width
  const posterBandH = isPortrait ? height * 0.22 : height * 0.255;
  const titleSize = Math.round(
    Math.min(
      isPortrait ? height * 0.10 : height * 0.215,
      (width * 0.93) / (totalChars * 0.65)
    )
  );

  // Cleanly cut upright standing figure height — matches word cap-height + rises slightly into nose bridge without floating!
  const figH = Math.round(titleSize * (isPortrait ? 1.18 : 1.24));
  const figSlotW = Math.round(figH * 0.39);

  // Subtle living creep during deliberate final poster hold
  const creepU = clamp01(time / Math.max(0.2, C.duration));
  const camScale = 1 + 0.025 * creepU;

  const w1U = clamp01((time - C.word1At) / 0.12);
  const w2U = clamp01((time - C.word2At) / 0.14);
  const w1Op = expoOut(w1U);
  const w2Op = expoOut(w2U);

  const grainStep = Math.floor(time * 12);
  const padX = Math.round(width * 0.018);
  const padTop = Math.round(height * 0.016);
  const faceH = Math.round(height - posterBandH - padTop * 1.25);
  const faceW = Math.round(width - padX * 2);

  // Helper to render the cleanly cut standing silhouette grounded squarely on the text baseline
  const renderStandingFigure = (key = "fig") => (
    <span
      key={key}
      style={{
        position: "relative",
        display: "inline-flex",
        alignItems: "flex-end",
        justifyContent: "center",
        width: figSlotW,
        height: Math.round(titleSize * 0.76),
        verticalAlign: "baseline",
        margin: `0 ${Math.round(titleSize * 0.05)}px`,
        flexShrink: 0,
      }}
    >
      {assets && assets.figure ? (
        <img
          src={assets.figure.url}
          style={{
            position: "absolute",
            bottom: -Math.round(titleSize * 0.02),
            left: "50%",
            height: figH,
            width: "auto",
            transform: "translateX(-50%)",
            // Crisp clean ink cutout with thin cream paper halo so feet & coat never bleed awkwardly into letters
            filter: `brightness(0) drop-shadow(0 0 2px ${C.paper}) drop-shadow(0 0 5px ${C.paper})`,
          }}
        />
      ) : (
        <svg
          width={figSlotW}
          height={figH}
          viewBox="0 0 110 260"
          style={{
            position: "absolute",
            bottom: -Math.round(titleSize * 0.02),
            left: "50%",
            transform: "translateX(-50%)",
            display: "block",
          }}
        >
          <g fill={C.ink} stroke={C.paper} style={{ strokeWidth: 4 }}>
            <circle cx="55" cy="36" r="18" />
            <path d="M 28 66 Q 55 56 82 66 L 90 198 L 72 198 L 72 254 L 58 254 L 55 198 L 52 254 L 38 254 L 38 198 L 20 198 Z" />
          </g>
        </svg>
      )}
    </span>
  );

  // Build title row: either word1 [standing figure] word2, OR replace the first "I" in word2 with the standing figure
  const renderTitleLockup = () => {
    if (C.figureMode === "replace-i") {
      const combined = [w1, w2].filter(Boolean).join(" ").toUpperCase();
      const iPos = combined.indexOf("I");
      if (iPos >= 0) {
        const before = combined.slice(0, iPos);
        const after = combined.slice(iPos + 1);
        return (
          <div style={{ display: "inline-flex", alignItems: "baseline", justifyContent: "center", whiteSpace: "nowrap" }}>
            <span style={{ opacity: w1Op }}>{before}</span>
            {renderStandingFigure("fig-i")}
            <span style={{ opacity: w2Op }}>{after}</span>
          </div>
        );
      }
    }
    // Default "between" mode: clean standing figure planted squarely between word1 and word2 on the baseline!
    return (
      <div
        style={{
          display: "inline-flex",
          alignItems: "baseline",
          justifyContent: "center",
          whiteSpace: "nowrap",
        }}
      >
        {w1 ? <span style={{ opacity: w1Op, display: "inline-block" }}>{w1}</span> : null}
        {renderStandingFigure("fig-mid")}
        {w2 ? <span style={{ opacity: w2Op, display: "inline-block" }}>{w2}</span> : null}
      </div>
    );
  };

  return (
    <div style={{ ...A, inset: 0, width, height, overflow: "hidden", background: C.paper }}>
      {/* SVG definitions: strong two-tone woodcut/linocut discrete threshold + engraved crosshatch lines (unrecognisable print art) */}
      <svg width="0" height="0" style={{ position: "absolute" }}>
        <defs>
          <filter id="woodcut-thresh" colorInterpolationFilters="sRGB">
            <feColorMatrix
              type="matrix"
              values="
                0.35 0.55 0.10 0 0
                0.35 0.55 0.10 0 0
                0.35 0.55 0.10 0 0
                0    0    0    1 0"
              result="gray"
            />
            <feGaussianBlur in="gray" stdDeviation="1.8" result="soft" />
            <feComponentTransfer in="soft" result="thresh">
              <feFuncR type="discrete" tableValues="0.063 0.063 0.796 0.796 0.796 0.796" />
              <feFuncG type="discrete" tableValues="0.078 0.078 0.792 0.792 0.792 0.792" />
              <feFuncB type="discrete" tableValues="0.075 0.075 0.722 0.722 0.722 0.722" />
            </feComponentTransfer>
          </filter>
          <pattern id="woodcut-lines" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(-26)">
            <line x1="0" y1="0" x2="0" y2="5" stroke={C.paper} style={{ strokeWidth: 1.5 }} opacity="0.34" />
          </pattern>
        </defs>
      </svg>

      <div
        style={{
          ...A,
          inset: 0,
          transform: `scale(${camScale.toFixed(4)})`,
          transformOrigin: "50% 45%",
        }}
      >
        {/* Aged cream poster paper base */}
        <div
          style={{
            ...A,
            inset: 0,
            background: `radial-gradient(ellipse at 50% 48%, ${C.paper} 0%, color-mix(in srgb, ${C.paper} 84%, #75705b) 100%)`,
          }}
        />

        {/* Upper 74% — Approved stark unrecognisable two-tone woodcut eyes & brow */}
        <div
          style={{
            ...A,
            left: padX,
            top: padTop,
            width: faceW,
            height: faceH,
            overflow: "hidden",
            background: C.paper,
          }}
        >
          {assets && assets.posterFace ? (
            <img
              src={assets.posterFace.url}
              style={{
                ...A,
                left: isPortrait ? "-32%" : "-28%",
                top: isPortrait ? "-24%" : "-82%",
                width: isPortrait ? "164%" : "156%",
                height: isPortrait ? "168%" : "285%",
                objectFit: "cover",
                objectPosition: `50% ${C.faceCropY}`,
                filter: "url(#woodcut-thresh) contrast(1.55) brightness(1.08)",
              }}
            />
          ) : (
            <svg width={faceW} height={faceH} viewBox="0 0 1200 540" style={{ display: "block" }}>
              <rect width="1200" height="540" fill={C.paper} />
              <path d="M 40 120 Q 290 40 530 150 L 500 220 Q 290 120 80 190 Z" fill={C.ink} />
              <path d="M 1160 120 Q 910 40 670 150 L 700 220 Q 910 120 1120 190 Z" fill={C.ink} />
              <ellipse cx="320" cy="280" rx="135" ry="62" fill={C.ink} />
              <ellipse cx="320" cy="280" rx="88" ry="42" fill={C.paper} />
              <circle cx="320" cy="280" r="38" fill={C.ink} />
              <circle cx="332" cy="268" r="10" fill={C.paper} />
              <ellipse cx="880" cy="280" rx="135" ry="62" fill={C.ink} />
              <ellipse cx="880" cy="280" rx="88" ry="42" fill={C.paper} />
              <circle cx="880" cy="280" r="38" fill={C.ink} />
              <circle cx="892" cy="268" r="10" fill={C.paper} />
              <path d="M 560 220 L 635 220 L 650 480 L 545 480 Z" fill={C.ink} opacity="0.92" />
            </svg>
          )}

          {/* Engraved linocut crosshatch lines over the portrait */}
          <svg width={faceW} height={faceH} style={{ ...A, inset: 0, pointerEvents: "none" }}>
            <rect width={faceW} height={faceH} fill="url(#woodcut-lines)" />
          </svg>
        </div>

        {/* Lower 25% — Giant heavy display words with cleanly grounded standing figure between them */}
        <div
          style={{
            ...A,
            left: padX,
            right: padX,
            bottom: Math.round(height * (isPortrait ? 0.045 : 0.018)),
            height: posterBandH,
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
            fontFamily: `"${C.font}", Impact, sans-serif`,
            fontWeight: 400,
            fontSize: titleSize,
            lineHeight: 0.88,
            letterSpacing: "-0.045em",
            color: C.ink,
            textTransform: "uppercase",
            zIndex: 5,
          }}
        >
          {renderTitleLockup()}
        </div>

        {/* Subtle physical poster fold creases */}
        <svg width={width} height={height} viewBox="0 0 1920 1080" preserveAspectRatio="none" style={{ ...A, inset: 0, pointerEvents: "none", zIndex: 6 }}>
          <line x1="960" y1="0" x2="958" y2="1080" stroke="rgba(42,34,20,0.16)" style={{ strokeWidth: 2.5 }} />
          <line x1="0" y1="540" x2="1920" y2="537" stroke="rgba(42,34,20,0.14)" style={{ strokeWidth: 2.2 }} />
        </svg>

        {/* Aged paper & fold textures over whole poster */}
        {assets && assets.paper ? (
          <img
            src={assets.paper.url}
            style={{
              ...A,
              inset: 0,
              width: "100%",
              height: "100%",
              objectFit: "cover",
              opacity: 0.34,
              mixBlendMode: "multiply",
              filter: "grayscale(0.55) contrast(1.12)",
              zIndex: 7,
            }}
          />
        ) : null}
        {assets && assets.paperFold ? (
          <img
            src={assets.paperFold.url}
            style={{
              ...A,
              inset: 0,
              width: "100%",
              height: "100%",
              objectFit: "cover",
              opacity: 0.20,
              mixBlendMode: "multiply",
              filter: "grayscale(0.6) contrast(1.18)",
              zIndex: 7,
            }}
          />
        ) : null}
      </div>

      {/* Living print grain (100% deterministic) */}
      <div
        style={{
          ...A,
          inset: 0,
          opacity: 0.055,
          backgroundImage:
            "repeating-radial-gradient(circle at 20% 30%, rgba(20,18,14,0.5) 0px, transparent 1px, rgba(255,250,235,0.4) 2px, transparent 3px)",
          backgroundSize: "7px 7px",
          backgroundPosition: `${(grainStep * 33) % 7}px ${(grainStep * 51) % 7}px`,
          mixBlendMode: "multiply",
          pointerEvents: "none",
          zIndex: 10,
        }}
      />
    </div>
  );
}
