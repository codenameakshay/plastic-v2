// size: 1920x1080 or 1080x1920
// Story trailer — Scene 4: Pinned folded archival letter with self-writing cursive handwriting ("make me a companion"), grounded inkwell & quill, exiting via an expanding crimson square portal into Scene 5's lit cottage window.
// Edit CONFIG only. Times are seconds from the start of THIS clip (24 fps).
import { MotionBlur, WriteOn } from "plastic/motion";

export default function Graphic({ time, fps, width, height, assets }) {
  const CONFIG = {
    headline: "no name.",
    letterMeta: "TO VICTOR FRANKENSTEIN  —  UNDATED",
    handwriting: "make me a companion",
    writeStart: 0.08,
    writeEnd: 1.06,
    paper: "#b5ae96",
    wall: "#0c0d08",
    ink: "#0a1114",
    accent: "#9c1d1b",
    headlineFont: "Playfair Display",
    scriptFont: "Cedarville Cursive",
    monoFont: "Courier Prime",
    portalStart: 1.292,
    portalEnd: 1.792,
    duration: 1.792,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const isPortrait = height > width;
  const clamp01 = (v) => Math.max(0, Math.min(1, v));
  const expoOut = (u) => (u >= 1 ? 1 : 1 - Math.pow(2, -10 * u));

  const sheetW = Math.round(width * (isPortrait ? 0.90 : 0.78));
  const sheetH = Math.round(height * (isPortrait ? 0.72 : 0.90));
  const sheetLeft = Math.round((width - sheetW) / 2);
  const sheetTop = Math.round((height - sheetH) / 2 + height * 0.01);

  // Massive lowercase Didone headline filling ~88% of sheet width
  const headText = String(C.headline || "no name.");
  const headSize = Math.round(
    Math.min(
      isPortrait ? height * 0.13 : height * 0.27,
      (sheetW * 0.90) / Math.max(3.2, headText.length * 0.43)
    )
  );
  const scriptSize = Math.round(
    Math.min(
      isPortrait ? height * 0.055 : height * 0.090,
      (sheetW * 0.80) / Math.max(8, C.handwriting.length * (isPortrait ? 0.50 : 0.40))
    )
  );

  // Uneven hand-torn deckled edge for the pinned letter
  const deckleClip =
    "polygon(0.9% 0.7%, 14% 0.2%, 28% 1.1%, 43% 0.4%, 58% 1.0%, 73% 0.3%, 88% 1.1%, 99.2% 0.6%, 99.6% 19%, 98.9% 39%, 99.7% 61%, 99.0% 82%, 99.3% 99.2%, 85% 99.6%, 70% 98.8%, 54% 99.5%, 39% 98.9%, 23% 99.6%, 9% 98.9%, 0.7% 99.3%, 0.4% 79%, 1.1% 58%, 0.5% 37%, 1.0% 18%)";

  const portalOriginX = width * 0.50;
  const portalOriginY = sheetTop + sheetH * 0.68;
  const isPortalFast = time >= C.portalStart + 0.04 && time <= C.portalEnd;
  const grainStep = Math.floor(time * 12);
  const portalCrimson = `color-mix(in srgb, ${C.accent} 62%, #120000)`;

  const renderScene = (t) => {
    const entryU = clamp01(t / 0.20);
    const entryScale = 0.74 + 0.26 * expoOut(entryU);
    const driftU = clamp01((t - 0.20) / Math.max(0.1, C.portalStart - 0.20));
    const camScale = entryScale * (1 + 0.045 * driftU);

    // Expanding crimson square frame revealing Scene 5 (lit cottage window + lone silhouette) inside
    const pU = clamp01((t - C.portalStart) / Math.max(0.05, C.portalEnd - C.portalStart));
    const pEase = Math.pow(pU, 1.85);
    const maxDim = Math.max(width, height) * 1.48;
    const outerSide = pU > 0.001 ? Math.max(18, maxDim * pEase) : 0;
    const innerRatio = 0.22 + 0.46 * Math.pow(pU, 0.8);
    const innerSide = outerSide * innerRatio;
    const pCx = portalOriginX + (width * 0.5 - portalOriginX) * Math.pow(pU, 0.65);
    const pCy = portalOriginY + (height * 0.5 - portalOriginY) * Math.pow(pU, 0.65);

    const paperEdge = `color-mix(in srgb, ${C.paper} 68%, #423c2c)`;

    return (
      <div style={{ ...A, inset: 0, width, height, overflow: "hidden", background: C.wall }}>
        <div
          style={{
            ...A,
            inset: 0,
            transform: `scale(${camScale.toFixed(4)})`,
            transformOrigin: "50% 52%",
          }}
        >
          {/* Dark atmospheric wall */}
          <div
            style={{
              ...A,
              inset: 0,
              background: `radial-gradient(ellipse at 50% 50%, #1d1e17 0%, ${C.wall} 75%)`,
            }}
          />

          {/* Drop-shadow behind deckled letter */}
          <div
            style={{
              ...A,
              left: sheetLeft + 10,
              top: sheetTop + 14,
              width: sheetW,
              height: sheetH,
              background: "rgba(0,0,0,0.72)",
              filter: "blur(24px)",
            }}
          />

          {/* Large pinned folded letter sheet */}
          <div
            style={{
              ...A,
              left: sheetLeft,
              top: sheetTop,
              width: sheetW,
              height: sheetH,
              clipPath: deckleClip,
              WebkitClipPath: deckleClip,
              background: `radial-gradient(ellipse at 50% 42%, ${C.paper} 0%, ${paperEdge} 100%)`,
              overflow: "hidden",
            }}
          >
            {assets && assets.paper ? (
              <img
                src={assets.paper.url}
                style={{
                  ...A,
                  inset: 0,
                  width: "100%",
                  height: "100%",
                  objectFit: "cover",
                  opacity: 0.50,
                  mixBlendMode: "multiply",
                  filter: "sepia(0.24) contrast(1.16)",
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
                  opacity: 0.34,
                  mixBlendMode: "multiply",
                  filter: "grayscale(0.5) contrast(1.25)",
                }}
              />
            ) : null}

            {/* Real letter tri-fold creases, ink blots, ruled lines & fine fibres */}
            <svg width={sheetW} height={sheetH} viewBox="0 0 1000 720" preserveAspectRatio="none" style={{ ...A, inset: 0, width: "100%", height: "100%", pointerEvents: "none" }}>
              {/* Horizontal tri-fold creases */}
              <line x1="0" y1="242" x2="1000" y2="238" stroke="rgba(34,26,15,0.24)" style={{ strokeWidth: 3 }} />
              <line x1="0" y1="245" x2="1000" y2="241" stroke="rgba(255,248,230,0.22)" style={{ strokeWidth: 1.6 }} />
              <line x1="0" y1="484" x2="1000" y2="488" stroke="rgba(34,26,15,0.22)" style={{ strokeWidth: 3 }} />
              <line x1="0" y1="487" x2="1000" y2="491" stroke="rgba(255,248,230,0.20)" style={{ strokeWidth: 1.6 }} />
              {/* Vertical center fold */}
              <line x1="502" y1="0" x2="498" y2="720" stroke="rgba(34,26,15,0.20)" style={{ strokeWidth: 2.5 }} />
              {/* Faint correspondence ruling lines */}
              {[290, 345, 400, 455].map((ly, i) => (
                <line key={i} x1="76" y1={ly} x2="924" y2={ly} stroke="rgba(18,24,24,0.14)" style={{ strokeWidth: 1.1 }} />
              ))}
              {/* Stray quill ink splatters */}
              <circle cx="810" cy="410" r="6" fill={C.ink} opacity="0.55" />
              <circle cx="822" cy="422" r="2.6" fill={C.ink} opacity="0.48" />
              <circle cx="798" cy="425" r="2.0" fill={C.ink} opacity="0.40" />
            </svg>
            {/* Soft feathered organic foxing/tea stain */}
            <div
              style={{
                ...A,
                inset: 0,
                background:
                  "radial-gradient(ellipse 24% 20% at 83% 80%, rgba(92,66,34,0.18) 0%, transparent 72%)",
                pointerEvents: "none",
              }}
            />

            {/* Brass thumbtacks at top corners */}
            <div
              style={{
                ...A,
                left: 22,
                top: 20,
                width: 18,
                height: 18,
                borderRadius: "50%",
                background: "radial-gradient(circle at 35% 35%, #d9c37a 0%, #6b5828 100%)",
                boxShadow: "2px 4px 7px rgba(0,0,0,0.7)",
              }}
            />
            <div
              style={{
                ...A,
                right: 22,
                top: 20,
                width: 18,
                height: 18,
                borderRadius: "50%",
                background: "radial-gradient(circle at 35% 35%, #d9c37a 0%, #6b5828 100%)",
                boxShadow: "2px 4px 7px rgba(0,0,0,0.7)",
              }}
            />

            {/* Small archival correspondence header */}
            {C.letterMeta ? (
              <div
                style={{
                  ...A,
                  left: "8%",
                  right: "8%",
                  top: "4.5%",
                  textAlign: "center",
                  fontFamily: `"${C.monoFont}", monospace`,
                  fontSize: Math.max(11, Math.round(sheetW * 0.013)),
                  letterSpacing: "0.18em",
                  color: C.ink,
                  opacity: 0.54,
                }}
              >
                {C.letterMeta}
              </div>
            ) : null}

            {/* Massive bold lowercase serif headline across upper third (~88% of sheet width) */}
            <div
              style={{
                ...A,
                left: "4%",
                top: "8.5%",
                width: "92%",
                textAlign: "center",
                fontFamily: `"${C.headlineFont}", Georgia, serif`,
                fontWeight: 900,
                fontSize: headSize,
                lineHeight: 0.9,
                letterSpacing: "-0.055em",
                color: C.ink,
                mixBlendMode: "multiply",
              }}
            >
              {headText}
            </div>

            {/* Self-writing cursive handwriting via WriteOn */}
            <WriteOn
              time={t}
              text={C.handwriting}
              start={C.writeStart}
              end={C.writeEnd}
              slant={14}
              feather={16}
              style={{
                position: "absolute",
                left: Math.round(sheetW * 0.11),
                top: Math.round(sheetH * 0.42),
                fontFamily: `"${C.scriptFont}", cursive`,
                fontSize: scriptSize,
                color: "#111411",
                letterSpacing: "0.01em",
              }}
            />

            {/* Grounded antique inkwell, feather quill & wax seal along the bottom of the letter (zero floating) */}
            <svg
              width={Math.round(sheetW * 0.34)}
              height={Math.round(sheetH * 0.30)}
              viewBox="0 0 320 200"
              style={{
                ...A,
                left: "50%",
                bottom: Math.round(sheetH * 0.03),
                marginLeft: -Math.round(sheetW * 0.17),
              }}
            >
              {/* Grounded desk shadow rule */}
              <ellipse cx="160" cy="186" rx="126" ry="8" fill="rgba(10,14,14,0.28)" />
              {/* Antique inkwell bottle */}
              <path d="M 118 182 L 122 142 L 138 134 L 138 122 L 166 122 L 166 134 L 182 142 L 186 182 Z" fill={C.ink} />
              <rect x="134" y="116" width="36" height="8" rx="2" fill={C.ink} />
              {/* Feather quill resting in inkwell */}
              <path d="M 154 122 C 174 86 212 44 252 24 C 244 58 214 96 168 122 Z" fill={C.ink} />
              <path d="M 152 124 L 246 28" stroke="#b5ae96" style={{ strokeWidth: 2 }} opacity="0.55" />
              {/* Broken crimson wax seal beside inkwell */}
              <circle cx="84" cy="168" r="20" fill={C.accent} opacity="0.88" />
              <circle cx="84" cy="168" r="13" fill="none" stroke="rgba(255,235,210,0.35)" style={{ strokeWidth: 1.5 }} />
              {/* Grounded baseline */}
              <line x1="20" y1="184" x2="300" y2="184" stroke={C.ink} style={{ strokeWidth: 2 }} opacity="0.55" />
            </svg>
          </div>
        </div>

        {/* Circular eye-pupil iris vignette fading out on first 4 frames */}
        {entryU < 0.99 ? (
          <div
            style={{
              ...A,
              inset: 0,
              background: `radial-gradient(circle at 50% 50%, transparent ${(32 + 68 * entryU).toFixed(1)}%, rgba(8,10,7,${((1 - entryU) * 0.95).toFixed(3)}) ${(52 + 65 * entryU).toFixed(1)}%)`,
              zIndex: 6,
            }}
          />
        ) : null}

        {/* Expanding crimson square portal revealing NEW Scene 5 (lit cottage window + lone silhouette) inside */}
        {outerSide > 1 ? (
          <div
            style={{
              ...A,
              left: pCx - outerSide / 2,
              top: pCy - outerSide / 2,
              width: outerSide,
              height: outerSide,
              background: portalCrimson,
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              boxShadow: "0 0 36px rgba(0,0,0,0.65)",
              zIndex: 8,
            }}
          >
            <div
              style={{
                position: "relative",
                width: innerSide,
                height: innerSide,
                overflow: "hidden",
                background: "#050706",
              }}
            >
              {/* Preview matching Scene 5's warm lit cottage window & lone silhouette */}
              <div
                style={{
                  ...A,
                  left: "50%",
                  top: "50%",
                  width,
                  height,
                  marginLeft: -width / 2,
                  marginTop: -height / 2,
                  background: "radial-gradient(ellipse 52% 66% at 62% 52%, #c9bf9c 0%, #5b5544 38%, #050706 76%)",
                }}
              >
                {/* Lit paned window preview matching Scene 5 geometry in both 16:9 and 9:16 */}
                <div
                  style={{
                    ...A,
                    left: isPortrait ? "44%" : "52%",
                    top: isPortrait ? "48%" : "36%",
                    width: width * (isPortrait ? 0.48 : 0.24),
                    height: height * (isPortrait ? 0.26 : 0.36),
                    background: "radial-gradient(ellipse at 50% 45%, #ede3c4 0%, #b5a67f 100%)",
                    border: "8px solid #12120f",
                    boxShadow: "0 0 90px rgba(226,214,176,0.65)",
                  }}
                />
                {assets && assets.figure ? (
                  <img
                    src={assets.figure.url}
                    style={{
                      ...A,
                      left: isPortrait ? "6%" : "24%",
                      bottom: "4%",
                      height: height * (isPortrait ? 0.42 : 0.64),
                      width: "auto",
                      filter: "brightness(0) contrast(1.4)",
                    }}
                  />
                ) : null}
              </div>
            </div>
          </div>
        ) : null}

        {/* Living film grain (100% deterministic) */}
        <div
          style={{
            ...A,
            inset: 0,
            opacity: 0.06,
            backgroundImage:
              "repeating-radial-gradient(circle at 20% 30%, rgba(255,255,255,0.45) 0px, transparent 1px, rgba(0,0,0,0.45) 2px, transparent 3px)",
            backgroundSize: "7px 7px",
            backgroundPosition: `${(grainStep * 37) % 7}px ${(grainStep * 53) % 7}px`,
            mixBlendMode: "overlay",
            pointerEvents: "none",
            zIndex: 10,
          }}
        />
      </div>
    );
  };

  if (isPortalFast) {
    return (
      <div style={{ ...A, inset: 0, width, height, overflow: "hidden" }}>
        <MotionBlur time={time} fps={fps || 24} shutter={180} samples={16} render={renderScene} />
      </div>
    );
  }
  return renderScene(time);
}
