// size: 1920x1080 or 1080x1920
// Story trailer — Scene 2: Archival engraved plate / printed broadsheet where book-specific pieces slide together and black stitches (or redaction ink) lock across them, zooming into a dark horizontal slit.
// Edit CONFIG only. Set plateKind: "anatomy" | "broadsheet" | "chart" for any book.
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, fps, width, height, assets }) {
  const CONFIG = {
    plateKind: "anatomy", // "anatomy" (parts slide + surgical stitches) | "broadsheet" (real set newspaper + halftone + redaction) | "chart" (nautical/folio plate)
    plateHeader: "TABULA IV — OSTEOLOGIA & MYOLOGIA",
    issueLine: "INGOLSTADT ANATOMICAL FOLIO — NOVEMBER MDCCCXVIII — FOL. 42",
    leftColHeading: "OBSERVATIO I.",
    leftColText:
      "The bones from charnel-houses were collected with profane fingers; the dissecting room and the slaughter-house furnished many of the materials assembled in a solitary chamber at the top of the house.",
    leftColMeta: ["SCALE 1 : 6.4", "SECTIO CORONALIS", "NO. 1818-IV"],
    rightColHeading: "SUTURA & NERVI.",
    rightColText:
      "His limbs were in proportion, and the features selected as of vast stature. Sinew joined to clavicle, vessel bound to vessel by black waxed thread, awaiting the spark of being.",
    rightColMeta: ["LIGATURA NIGRA", "CAPUT ET THORAX", "FOLIO IV"],
    figLabels: ["FIG. I — CRANIUM", "FIG. II — THORAX ET COR", "FIG. III-A", "FIG. III-B"],
    chartLabels: ["NORTH INLET", "10 FATH.", "SPYGLASS HILL", "REEF", "ANCHORAGE", "ISLAND"],
    captionLine: "FIG. I CRANIUM  ·  FIG. II THORAX  ·  FIG. III ARTICULATIO",
    lines: ["he builds", "a man."],
    wordTimes: [0.06, 0.24, 0.56, 0.74],
    assembleStart: 0.08,
    assembleEnd: 0.62,
    stitchTimes: [0.36, 0.52, 0.68, 0.84, 0.98, 1.10],
    paper: "#bfb498",
    ink: "#0a1114",
    accent: "#9c1d1b",
    tableBg: "#0d0f0d",
    font: "Playfair Display",
    monoFont: "Courier Prime",
    zoomStart: 1.24,
    zoomEnd: 2.042,
    duration: 2.042,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const isPortrait = height > width;
  const clamp01 = (v) => Math.max(0, Math.min(1, v));
  const expoOut = (u) => (u >= 1 ? 1 : 1 - Math.pow(2, -10 * u));

  const wordsByLine = C.lines.map((ln) => ln.split(/\s+/).filter(Boolean));
  const longestLine = Math.max(...C.lines.map((l) => l.length), 5);
  const sheetW = isPortrait ? width * 0.94 : width * 0.88;
  const sheetX = (width - sheetW) / 2;

  // Massive ~85% width lowercase Didone type filling the plate cleanly
  const headlineSize = Math.round(
    Math.min(
      isPortrait ? height * 0.115 : height * 0.235,
      (width * (isPortrait ? 0.88 : 0.85)) / Math.max(3.8, longestLine * 0.435)
    )
  );

  // Uneven hand-torn deckled paper edge polygon
  const deckleClip =
    "polygon(0.7% 0.8%, 12% 0.3%, 25% 1.0%, 38% 0.4%, 52% 0.9%, 66% 0.3%, 79% 1.0%, 91% 0.5%, 99.3% 0.9%, 99.6% 18%, 99.0% 37%, 99.7% 55%, 99.1% 74%, 99.6% 91%, 99.2% 99.1%, 85% 99.6%, 71% 98.9%, 57% 99.5%, 43% 98.9%, 28% 99.5%, 14% 99.0%, 0.7% 99.3%, 0.3% 81%, 0.9% 62%, 0.4% 43%, 1.0% 24%)";

  const isZoomFast = time >= C.zoomStart + 0.06 && time <= C.zoomEnd;
  const grainStep = Math.floor(time * 12);

  // 6 black surgical stitch clusters sewing neck, sternum, shoulder, wrist, and flank seams
  const stitchSeams = [
    // Neck seam (joining cranium to torso)
    { x1: 425, y1: 376, x2: 575, y2: 376, count: 7, len: 24, angle: 0 },
    // Left clavicle / shoulder seam
    { x1: 302, y1: 416, x2: 392, y2: 472, count: 6, len: 26, angle: 32 },
    // Right clavicle / shoulder seam
    { x1: 698, y1: 416, x2: 608, y2: 472, count: 6, len: 26, angle: -32 },
    // Central sternum vertical suture
    { x1: 500, y1: 420, x2: 500, y2: 675, count: 9, len: 30, angle: 90 },
    // Left forearm / wrist seam
    { x1: 230, y1: 635, x2: 318, y2: 652, count: 5, len: 22, angle: 11 },
    // Right forearm / wrist seam
    { x1: 682, y1: 652, x2: 770, y2: 635, count: 5, len: 22, angle: -11 },
  ];

  // Broadsheet redaction bars (only used when plateKind === "broadsheet")
  const barSpecs = [
    { x: 0.30, y: 0.48, w: 0.40, h: 0.056, tilt: -1.1 },
    { x: 0.28, y: 0.55, w: 0.44, h: 0.058, tilt: 0.8 },
    { x: 0.30, y: 0.62, w: 0.41, h: 0.058, tilt: -0.6 },
    { x: 0.28, y: 0.69, w: 0.44, h: 0.060, tilt: 0.9 },
    { x: 0.05, y: 0.57, w: 0.20, h: 0.044, tilt: -0.7 },
    { x: 0.75, y: 0.52, w: 0.20, h: 0.048, tilt: 0.6 },
  ];

  const renderScene = (t) => {
    const entryU = clamp01(t / 0.16);
    const entryScale = 1.08 - 0.08 * expoOut(entryU);

    const holdU = clamp01((t - 0.16) / Math.max(0.1, C.zoomStart - 0.16));
    const zoomU = clamp01((t - C.zoomStart) / Math.max(0.1, C.zoomEnd - C.zoomStart));
    const camScale = entryScale * (1 + 0.04 * holdU) + 7.2 * Math.pow(zoomU, 2.35);

    // Focus straight into the dark horizontal suture/slit across the upper chest/neck (match-cuts into Scene 3 opening eye!)
    const focusY = isPortrait ? "44%" : "41%";

    // Assembly progress: anatomical parts slide from outer plate margins into tight center registration
    const asmU = expoOut(clamp01((t - C.assembleStart) / Math.max(0.12, C.assembleEnd - C.assembleStart)));
    const headDy = (1 - asmU) * -145;
    const leftArmDx = (1 - asmU) * -210;
    const leftArmRot = (1 - asmU) * -14;
    const rightArmDx = (1 - asmU) * 210;
    const rightArmRot = (1 - asmU) * 14;
    const torsoDy = (1 - asmU) * 115;

    let globalIdx = 0;
    const renderedLines = wordsByLine.map((lineWords, li) => (
      <div key={li} style={{ lineHeight: 0.84 }}>
        {lineWords.map((w, wi) => {
          const wt = C.wordTimes[globalIdx] !== undefined ? C.wordTimes[globalIdx] : 0.08 + globalIdx * 0.18;
          globalIdx += 1;
          const wu = clamp01((t - wt) / 0.08);
          const op = expoOut(wu);
          const dy = (1 - op) * 10;
          return (
            <span
              key={`${li}-${wi}`}
              style={{
                display: "inline-block",
                marginRight: wi < lineWords.length - 1 ? "0.18em" : 0,
                opacity: op,
                transform: `translateY(${dy.toFixed(1)}px)`,
              }}
            >
              {w}
            </span>
          );
        })}
      </div>
    ));

    const paperShade = `color-mix(in srgb, ${C.paper} 76%, #4b4330)`;
    const bodyTextSize = Math.max(12, Math.round(sheetW * (isPortrait ? 0.021 : 0.0135)));
    const headRuleSize = Math.max(13, Math.round(sheetW * (isPortrait ? 0.023 : 0.0155)));

    // Dark slit closes slightly at very end of zoom so transition into opening eye is seamless
    const slitDark = clamp01((t - (C.zoomEnd - 0.16)) / 0.16);

    return (
      <div style={{ ...A, inset: 0, width, height, overflow: "hidden", background: C.tableBg }}>
        {/* SVG halftone/engraving filter (used for any stock portrait in broadsheet mode — zero recognisable faces) */}
        <svg width="0" height="0" style={{ position: "absolute" }}>
          <defs>
            <filter id="plate-halftone" colorInterpolationFilters="sRGB">
              <feColorMatrix type="saturate" values="0" result="g" />
              <feGaussianBlur in="g" stdDeviation="1.4" result="b" />
              <feComponentTransfer in="b">
                <feFuncR type="discrete" tableValues="0.06 0.06 0.34 0.74 0.74" />
                <feFuncG type="discrete" tableValues="0.07 0.07 0.33 0.71 0.71" />
                <feFuncB type="discrete" tableValues="0.07 0.07 0.28 0.62 0.62" />
              </feComponentTransfer>
            </filter>
            <pattern id="engrave-hatch" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(-32)">
              <line x1="0" y1="0" x2="0" y2="6" stroke={C.ink} style={{ strokeWidth: 1.1 }} opacity="0.22" />
            </pattern>
            <pattern id="engrave-cross" width="7" height="7" patternUnits="userSpaceOnUse" patternTransform="rotate(35)">
              <line x1="0" y1="0" x2="0" y2="7" stroke={C.ink} style={{ strokeWidth: 0.9 }} opacity="0.16" />
            </pattern>
          </defs>
        </svg>

        <div
          style={{
            ...A,
            inset: 0,
            transform: `scale(${camScale.toFixed(4)})`,
            transformOrigin: `50% ${focusY}`,
          }}
        >
          {/* Dark laboratory/press timber margins left & right */}
          <div
            style={{
              ...A,
              inset: 0,
              background: `linear-gradient(90deg, #090a08 0%, #1b1812 10%, #0a0b09 50%, #1b1812 90%, #090a08 100%)`,
            }}
          />

          {/* Aged Folded Archival Folio / Anatomy Plate Sheet with uneven deckled edge */}
          <div
            style={{
              ...A,
              left: sheetX,
              top: height * 0.018,
              width: sheetW,
              height: height * 0.964,
              clipPath: deckleClip,
              WebkitClipPath: deckleClip,
              background: `radial-gradient(ellipse at 50% 48%, ${C.paper} 0%, ${paperShade} 100%)`,
              boxShadow: "0 18px 56px rgba(0,0,0,0.92)",
              overflow: "hidden",
            }}
          >
            {/* Aged paper & fold textures */}
            {assets && assets.paper ? (
              <img
                src={assets.paper.url}
                style={{
                  ...A,
                  inset: 0,
                  width: "100%",
                  height: "100%",
                  objectFit: "cover",
                  opacity: 0.52,
                  mixBlendMode: "multiply",
                  filter: "sepia(0.26) contrast(1.16)",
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
                  opacity: 0.28,
                  mixBlendMode: "multiply",
                  filter: "grayscale(0.55) contrast(1.22)",
                }}
              />
            ) : null}

            {/* Real engraved plate border, fold creases, stains, and optical alignment hairlines */}
            <svg
              width={sheetW}
              height={height * 0.964}
              viewBox="0 0 1000 1000"
              preserveAspectRatio="none"
              style={{ ...A, inset: 0, width: "100%", height: "100%", pointerEvents: "none" }}
            >
              {/* Double hairline plate border */}
              <rect x="20" y="22" width="960" height="956" fill="none" stroke={C.ink} style={{ strokeWidth: 2.2 }} opacity="0.58" />
              <rect x="28" y="30" width="944" height="940" fill="none" stroke={C.ink} style={{ strokeWidth: 0.9 }} opacity="0.42" />
              {/* Center fold crease + horizontal crease */}
              <line x1="500" y1="0" x2="498" y2="1000" stroke="rgba(38,28,16,0.22)" style={{ strokeWidth: 3 }} />
              <line x1="503" y1="0" x2="501" y2="1000" stroke="rgba(255,248,230,0.20)" style={{ strokeWidth: 1.5 }} />
              <line x1="0" y1="502" x2="1000" y2="498" stroke="rgba(38,28,16,0.16)" style={{ strokeWidth: 2 }} />
            </svg>
            {/* Soft feathered organic foxing stains */}
            <div
              style={{
                ...A,
                inset: 0,
                background:
                  "radial-gradient(ellipse 20% 16% at 15% 83%, rgba(92,64,32,0.16) 0%, transparent 72%), radial-gradient(ellipse 22% 16% at 86% 22%, rgba(86,60,30,0.15) 0%, transparent 70%)",
                pointerEvents: "none",
              }}
            />

            {/* Real Set Typography: Masthead + Issue Rule */}
            <div
              style={{
                ...A,
                left: "4.2%",
                right: "4.2%",
                top: "3.6%",
                textAlign: "center",
                color: C.ink,
                borderBottom: `3px double ${C.ink}`,
                paddingBottom: Math.round(height * 0.006),
                opacity: 0.85,
              }}
            >
              <div
                style={{
                  fontFamily: `"${C.font}", Georgia, serif`,
                  fontWeight: 900,
                  fontSize: Math.max(18, Math.round(sheetW * (isPortrait ? 0.044 : 0.030))),
                  letterSpacing: "0.08em",
                  lineHeight: 1.05,
                }}
              >
                {C.plateHeader}
              </div>
              <div
                style={{
                  fontFamily: `"${C.monoFont}", monospace`,
                  fontSize: Math.max(10, Math.round(sheetW * (isPortrait ? 0.017 : 0.011))),
                  letterSpacing: "0.14em",
                  marginTop: 4,
                  borderTop: `1px solid ${C.ink}`,
                  paddingTop: 3,
                }}
              >
                {C.issueLine}
              </div>
            </div>

            {/* Real Set Multi-Column Printed Type (16:9 side columns + compact 9:16 lower ledger) */}
            {isPortrait ? (
              <div
                style={{
                  ...A,
                  left: "5.5%",
                  right: "5.5%",
                  bottom: "9.2%",
                  display: "flex",
                  gap: "4%",
                  borderTop: `1.5px solid rgba(10,17,20,0.45)`,
                  paddingTop: 14,
                  color: C.ink,
                  opacity: 0.78,
                  zIndex: 4,
                }}
              >
                <div style={{ flex: 1, borderRight: `1px solid rgba(10,17,20,0.38)`, paddingRight: "3%" }}>
                  <div
                    style={{
                      fontFamily: `"${C.font}", Georgia, serif`,
                      fontWeight: 800,
                      fontSize: headRuleSize,
                      letterSpacing: "0.05em",
                      marginBottom: 6,
                    }}
                  >
                    {C.leftColHeading}
                  </div>
                  <div
                    style={{
                      fontFamily: `"${C.font}", Georgia, serif`,
                      fontWeight: 700,
                      fontSize: bodyTextSize,
                      lineHeight: 1.35,
                    }}
                  >
                    {C.leftColText}
                  </div>
                </div>
                <div style={{ flex: 1 }}>
                  <div
                    style={{
                      fontFamily: `"${C.font}", Georgia, serif`,
                      fontWeight: 800,
                      fontSize: headRuleSize,
                      letterSpacing: "0.05em",
                      marginBottom: 6,
                    }}
                  >
                    {C.rightColHeading}
                  </div>
                  <div
                    style={{
                      fontFamily: `"${C.font}", Georgia, serif`,
                      fontWeight: 700,
                      fontSize: bodyTextSize,
                      lineHeight: 1.35,
                    }}
                  >
                    {C.rightColText}
                  </div>
                </div>
              </div>
            ) : (
              <>
                <div
                  style={{
                    ...A,
                    left: "4.2%",
                    top: "40%",
                    width: "21%",
                    borderRight: `1px solid rgba(10,17,20,0.42)`,
                    paddingRight: "1.6%",
                    color: C.ink,
                    opacity: 0.72,
                    zIndex: 2,
                  }}
                >
                  <div
                    style={{
                      fontFamily: `"${C.font}", Georgia, serif`,
                      fontWeight: 800,
                      fontSize: headRuleSize,
                      letterSpacing: "0.05em",
                      borderBottom: `1px solid rgba(10,17,20,0.45)`,
                      paddingBottom: 4,
                      marginBottom: 8,
                    }}
                  >
                    {C.leftColHeading}
                  </div>
                  <div
                    style={{
                      fontFamily: `"${C.font}", Georgia, serif`,
                      fontWeight: 700,
                      fontSize: bodyTextSize,
                      lineHeight: 1.38,
                      textAlign: "justify",
                    }}
                  >
                    {C.leftColText}
                  </div>
                  {C.leftColMeta && C.leftColMeta.length > 0 ? (
                    <div
                      style={{
                        marginTop: 14,
                        paddingTop: 8,
                        borderTop: `1px solid rgba(10,17,20,0.35)`,
                        fontFamily: `"${C.monoFont}", monospace`,
                        fontSize: Math.max(10, Math.round(bodyTextSize * 0.82)),
                        letterSpacing: "0.06em",
                        lineHeight: 1.45,
                      }}
                    >
                      {C.leftColMeta.map((line, i) => (
                        <span key={i}>
                          {line}
                          {i < C.leftColMeta.length - 1 ? <br /> : null}
                        </span>
                      ))}
                    </div>
                  ) : null}
                </div>

                <div
                  style={{
                    ...A,
                    right: "4.2%",
                    top: "40%",
                    width: "21%",
                    borderLeft: `1px solid rgba(10,17,20,0.42)`,
                    paddingLeft: "1.6%",
                    color: C.ink,
                    opacity: 0.72,
                    zIndex: 2,
                  }}
                >
                  <div
                    style={{
                      fontFamily: `"${C.font}", Georgia, serif`,
                      fontWeight: 800,
                      fontSize: headRuleSize,
                      letterSpacing: "0.05em",
                      borderBottom: `1px solid rgba(10,17,20,0.45)`,
                      paddingBottom: 4,
                      marginBottom: 8,
                    }}
                  >
                    {C.rightColHeading}
                  </div>
                  <div
                    style={{
                      fontFamily: `"${C.font}", Georgia, serif`,
                      fontWeight: 700,
                      fontSize: bodyTextSize,
                      lineHeight: 1.38,
                      textAlign: "justify",
                    }}
                  >
                    {C.rightColText}
                  </div>
                  {C.rightColMeta && C.rightColMeta.length > 0 ? (
                    <div
                      style={{
                        marginTop: 14,
                        paddingTop: 8,
                        borderTop: `1px solid rgba(10,17,20,0.35)`,
                        fontFamily: `"${C.monoFont}", monospace`,
                        fontSize: Math.max(10, Math.round(bodyTextSize * 0.82)),
                        letterSpacing: "0.06em",
                        lineHeight: 1.45,
                      }}
                    >
                      {C.rightColMeta.map((line, i) => (
                        <span key={i}>
                          {line}
                          {i < C.rightColMeta.length - 1 ? <br /> : null}
                        </span>
                      ))}
                    </div>
                  ) : null}
                </div>
              </>
            )}

            {/* CENTER ENGRAVED OBJECT — Broadsheet, Nautical/Survey Chart, or Anatomy Plate (default) */}
            {C.plateKind === "broadsheet" ? (
              <div
                style={{
                  ...A,
                  left: isPortrait ? "14%" : "29%",
                  top: isPortrait ? "30%" : "36%",
                  width: isPortrait ? "72%" : "42%",
                  height: isPortrait ? "38%" : "52%",
                  border: `2px solid ${C.ink}`,
                  overflow: "hidden",
                  background: "#968c74",
                  zIndex: 2,
                }}
              >
                {assets && assets.portrait ? (
                  <img
                    src={assets.portrait.url}
                    decoding="sync"
                    style={{
                      width: "100%",
                      height: "100%",
                      objectFit: "cover",
                      filter: "grayscale(1) sepia(0.24) contrast(2.35) brightness(1.06)",
                    }}
                  />
                ) : null}
                <div
                  style={{
                    ...A,
                    inset: 0,
                    backgroundImage:
                      "repeating-linear-gradient(-32deg, rgba(10,17,20,0.22) 0px, rgba(10,17,20,0.22) 1px, transparent 1px, transparent 6px)",
                    pointerEvents: "none",
                  }}
                />
                <svg width="100%" height="100%" viewBox="0 0 1000 1000" preserveAspectRatio="none" style={{ ...A, inset: 0 }}>
                  {barSpecs.map((b, bi) => {
                    const bt = C.stitchTimes[bi] ?? 0.36 + bi * 0.14;
                    const prog = expoOut(clamp01((t - bt) / 0.13));
                    if (prog <= 0.001) return null;
                    const bx = b.x * 1000;
                    const by = b.y * 1000;
                    const bw = b.w * 1000 * prog;
                    const bh = b.h * 1000;
                    return (
                      <rect
                        key={bi}
                        x={bx}
                        y={by}
                        width={bw}
                        height={bh}
                        fill={C.ink}
                        transform={`rotate(${b.tilt} ${bx + b.w * 500} ${by + bh * 0.5})`}
                      />
                    );
                  })}
                </svg>
              </div>
            ) : C.plateKind === "chart" ? (
              /* Engraved 4-quadrant chart with sliding sectors, compass rose, plotted bearings & crimson X */
              <svg
                width={sheetW}
                height={height * 0.964}
                viewBox="0 0 1000 920"
                preserveAspectRatio="xMidYMid meet"
                style={{ ...A, inset: 0, width: "100%", height: "100%", zIndex: 3, overflow: "visible" }}
              >
                {/* Faint nautical rhumb lines & drafting rings */}
                <g opacity="0.28" stroke={C.ink} fill="none">
                  <circle cx="500" cy="495" r="320" style={{ strokeWidth: 1.4, strokeDasharray: "6 5" }} />
                  <circle cx="500" cy="495" r="215" style={{ strokeWidth: 1.0 }} />
                  <line x1="120" y1="415" x2="880" y2="415" style={{ strokeWidth: 1.1, strokeDasharray: "5 4" }} />
                  <line x1="500" y1="180" x2="500" y2="810" style={{ strokeWidth: 1.1, strokeDasharray: "8 4" }} />
                  <line x1="180" y1="260" x2="820" y2="730" style={{ strokeWidth: 0.9 }} />
                  <line x1="820" y1="260" x2="180" y2="730" style={{ strokeWidth: 0.9 }} />
                </g>

                {/* QUADRANT 1 (Top-Left) */}
                <g transform={`translate(${(leftArmDx * 0.65).toFixed(2)}, ${(headDy * 0.65).toFixed(2)})`}>
                  <rect x="168" y="235" width="330" height="255" fill="rgba(218,208,182,0.52)" stroke={C.ink} style={{ strokeWidth: 1.5, strokeDasharray: "6 3" }} />
                  <path d="M 498 490 L 498 300 C 446 286 382 292 332 320 C 296 340 278 378 292 418 C 306 456 266 472 254 490 Z" fill="#cfc5a8" stroke={C.ink} style={{ strokeWidth: 3.2 }} />
                  <path d="M 498 490 L 498 300 C 446 286 382 292 332 320 C 296 340 278 378 292 418 C 306 456 266 472 254 490 Z" fill="url(#engrave-hatch)" />
                  <path d="M 488 455 C 440 436 392 442 360 468" fill="none" stroke={C.ink} style={{ strokeWidth: 1.5 }} opacity="0.65" />
                  <text x="330" y="274" fill={C.ink} style={{ fontFamily: `"${C.monoFont}", monospace`, fontSize: "15px", fontWeight: 700, textAnchor: "middle", letterSpacing: "2px" }}>{(C.chartLabels && C.chartLabels[0]) || ""}</text>
                  <text x="236" y="400" fill={C.ink} style={{ fontFamily: `"${C.monoFont}", monospace`, fontSize: "13px", fontWeight: 700, textAnchor: "middle" }}>{(C.chartLabels && C.chartLabels[1]) || ""}</text>
                </g>

                {/* QUADRANT 2 (Top-Right) */}
                <g transform={`translate(${(rightArmDx * 0.65).toFixed(2)}, ${(headDy * 0.65).toFixed(2)})`}>
                  <rect x="502" y="235" width="330" height="255" fill="rgba(218,208,182,0.52)" stroke={C.ink} style={{ strokeWidth: 1.5, strokeDasharray: "6 3" }} />
                  <path d="M 502 490 L 502 300 C 568 296 638 326 672 368 C 708 412 740 448 730 490 Z" fill="#cfc5a8" stroke={C.ink} style={{ strokeWidth: 3.2 }} />
                  <path d="M 502 490 L 502 300 C 568 296 638 326 672 368 C 708 412 740 448 730 490 Z" fill="url(#engrave-cross)" />
                  <path d="M 548 424 L 584 366 L 620 424 M 566 424 L 584 388 L 602 424" fill="none" stroke={C.ink} style={{ strokeWidth: 2.2 }} />
                  <text x="656" y="274" fill={C.ink} style={{ fontFamily: `"${C.monoFont}", monospace`, fontSize: "15px", fontWeight: 700, textAnchor: "middle", letterSpacing: "2px" }}>{(C.chartLabels && C.chartLabels[2]) || ""}</text>
                  <text x="772" y="395" fill={C.ink} style={{ fontFamily: `"${C.monoFont}", monospace`, fontSize: "13px", fontWeight: 700, textAnchor: "middle" }}>{(C.chartLabels && C.chartLabels[3]) || ""}</text>
                </g>

                {/* QUADRANT 3 (Bottom-Left + Compass Rose) */}
                <g transform={`translate(${(leftArmDx * 0.65).toFixed(2)}, ${(torsoDy * 0.72).toFixed(2)})`}>
                  <rect x="168" y="494" width="330" height="255" fill="rgba(218,208,182,0.50)" stroke={C.ink} style={{ strokeWidth: 1.5, strokeDasharray: "6 3" }} />
                  <path d="M 498 494 L 254 494 C 242 544 268 610 326 646 C 378 678 442 668 498 638 Z" fill="#cfc5a8" stroke={C.ink} style={{ strokeWidth: 3.2 }} />
                  <path d="M 498 494 L 254 494 C 242 544 268 610 326 646 C 378 678 442 668 498 638 Z" fill="url(#engrave-hatch)" />
                  <g transform="translate(242, 668)" stroke={C.ink} fill="none">
                    <circle cx="0" cy="0" r="46" style={{ strokeWidth: 2 }} />
                    <circle cx="0" cy="0" r="36" style={{ strokeWidth: 1, strokeDasharray: "3 3" }} />
                    <polygon points="0,-54 10,-10 0,0 -10,-10" fill={C.ink} />
                    <polygon points="0,54 8,8 0,0 -8,8" fill="none" style={{ strokeWidth: 1.8 }} />
                    <polygon points="-54,0 -8,-8 0,0 -8,8" fill="none" style={{ strokeWidth: 1.8 }} />
                    <polygon points="54,0 8,-8 0,0 8,8" fill={C.ink} opacity="0.65" />
                    <text x="0" y="-58" fill={C.ink} style={{ fontFamily: `"${C.font}", Georgia, serif`, fontWeight: 900, fontSize: "15px", textAnchor: "middle" }}>N</text>
                  </g>
                  <text x="394" y="726" fill={C.ink} style={{ fontFamily: `"${C.monoFont}", monospace`, fontSize: "14px", fontWeight: 700, textAnchor: "middle", letterSpacing: "2px" }}>{(C.chartLabels && C.chartLabels[4]) || ""}</text>
                </g>

                {/* QUADRANT 4 (Bottom-Right) */}
                <g transform={`translate(${(rightArmDx * 0.65).toFixed(2)}, ${(torsoDy * 0.72).toFixed(2)})`}>
                  <rect x="502" y="494" width="330" height="255" fill="rgba(218,208,182,0.50)" stroke={C.ink} style={{ strokeWidth: 1.5, strokeDasharray: "6 3" }} />
                  <path d="M 502 494 L 730 494 C 718 552 664 600 606 622 C 562 638 528 632 502 638 Z" fill="#cfc5a8" stroke={C.ink} style={{ strokeWidth: 3.2 }} />
                  <path d="M 502 494 L 730 494 C 718 552 664 600 606 622 C 562 638 528 632 502 638 Z" fill="url(#engrave-cross)" />
                  <path d="M 738 614 C 764 596 802 604 806 626 C 808 646 774 662 746 650 C 728 642 724 624 738 614 Z" fill="#cfc5a8" stroke={C.ink} style={{ strokeWidth: 2.6 }} />
                  <text x="748" y="688" fill={C.ink} style={{ fontFamily: `"${C.monoFont}", monospace`, fontSize: "14px", fontWeight: 700, textAnchor: "middle", letterSpacing: "1.5px" }}>{(C.chartLabels && C.chartLabels[5]) || ""}</text>
                </g>

                {/* Plotted ink bearings, sounding ticks & crimson X locking on beat */}
                {[
                  { x1: 185, y1: 492, x2: 815, y2: 492, color: C.ink, ticks: 10 },
                  { x1: 500, y1: 252, x2: 500, y2: 734, color: C.ink, ticks: 8 },
                  { x1: 242, y1: 668, x2: 584, y2: 416, color: C.ink, ticks: 6 },
                  { x1: 766, y1: 628, x2: 584, y2: 416, color: C.ink, ticks: 5 },
                  { x1: 546, y1: 378, x2: 622, y2: 454, color: C.accent, ticks: 0, thick: 12 },
                  { x1: 622, y1: 378, x2: 546, y2: 454, color: C.accent, ticks: 0, thick: 12 },
                ].map((s, si) => {
                  const st = C.stitchTimes[si] ?? 0.34 + si * 0.14;
                  const prog = expoOut(clamp01((t - st) / 0.14));
                  if (prog <= 0.001) return null;
                  const curX2 = s.x1 + (s.x2 - s.x1) * prog;
                  const curY2 = s.y1 + (s.y2 - s.y1) * prog;
                  const dx = s.x2 - s.x1;
                  const dy = s.y2 - s.y1;
                  const segLen = Math.hypot(dx, dy) || 1;
                  const nx = -dy / segLen;
                  const ny = dx / segLen;
                  const visibleTicks = Math.floor(s.ticks * prog + 0.35);
                  return (
                    <g key={si}>
                      <line
                        x1={s.x1}
                        y1={s.y1}
                        x2={curX2}
                        y2={curY2}
                        stroke={s.color}
                        style={{ strokeWidth: s.thick || 5.2, strokeLinecap: "round" }}
                      />
                      {Array.from({ length: visibleTicks }).map((_, ti) => {
                        const frac = (ti + 0.5) / Math.max(1, s.ticks);
                        const px = s.x1 + dx * frac;
                        const py = s.y1 + dy * frac;
                        const half = 11;
                        return (
                          <line
                            key={ti}
                            x1={px - nx * half}
                            y1={py - ny * half}
                            x2={px + nx * half}
                            y2={py + ny * half}
                            stroke={s.color}
                            style={{ strokeWidth: 3.4, strokeLinecap: "round" }}
                          />
                        );
                      })}
                    </g>
                  );
                })}
              </svg>
            ) : (
              /* 19th-Century Public-Domain Engraved Anatomy Plate: Cranium, Thorax/Ribcage, Articulated Limbs sliding together + Black Surgical Stitches */
              <svg
                width={sheetW}
                height={height * 0.964}
                viewBox="0 0 1000 920"
                preserveAspectRatio="xMidYMid meet"
                style={{ ...A, inset: 0, width: "100%", height: "100%", zIndex: 3, overflow: "visible" }}
              >
                {/* Faint compass/proportion drafting circles & center registration crosshairs */}
                <g opacity="0.28" stroke={C.ink} fill="none">
                  <circle cx="500" cy="520" r="295" style={{ strokeWidth: 1.4, strokeDasharray: "6 5" }} />
                  <circle cx="500" cy="520" r="220" style={{ strokeWidth: 1.0 }} />
                  <line x1="180" y1="376" x2="820" y2="376" style={{ strokeWidth: 1.0, strokeDasharray: "4 4" }} />
                  <line x1="500" y1="160" x2="500" y2="830" style={{ strokeWidth: 1.0, strokeDasharray: "8 4" }} />
                  <line x1="250" y1="520" x2="750" y2="520" style={{ strokeWidth: 0.9 }} />
                </g>

                {/* PART 1: CRANIUM & JAW PLATE — slides down from top into neck socket */}
                <g transform={`translate(0, ${headDy.toFixed(2)})`}>
                  {/* Plate cut-out paper card edge behind skull so sliding pieces feel like separate cut engravings */}
                  <rect x="404" y="176" width="192" height="202" fill="rgba(218,208,182,0.55)" stroke={C.ink} style={{ strokeWidth: 1.3, strokeDasharray: "5 3" }} />
                  {/* Engraved Cranium dome */}
                  <path
                    d="M 432 282 C 424 232 454 192 500 192 C 546 192 576 232 568 282 C 566 306 554 322 544 334 L 540 364 C 524 374 476 374 460 364 L 456 334 C 446 322 434 306 432 282 Z"
                    fill="#cfc5a8"
                    stroke={C.ink}
                    style={{ strokeWidth: 3.2 }}
                  />
                  {/* Engraving crosshatch shading on skull */}
                  <path
                    d="M 432 282 C 424 232 454 192 500 192 C 546 192 576 232 568 282 C 566 306 554 322 544 334 L 540 364 C 524 374 476 374 460 364 L 456 334 C 446 322 434 306 432 282 Z"
                    fill="url(#engrave-hatch)"
                  />
                  {/* Cranial suture line */}
                  <path d="M 444 242 L 456 238 L 466 245 L 480 236 L 494 244 L 508 236 L 522 245 L 538 238 L 554 244" fill="none" stroke={C.ink} style={{ strokeWidth: 1.6 }} />
                  {/* Hollow eye orbits */}
                  <ellipse cx="472" cy="284" rx="20" ry="16" fill={C.ink} />
                  <ellipse cx="528" cy="284" rx="20" ry="16" fill={C.ink} />
                  {/* Nasal cavity */}
                  <path d="M 500 296 L 491 322 L 509 322 Z" fill={C.ink} />
                  {/* Cheekbone & maxilla engraving strokes */}
                  <path d="M 442 294 Q 456 318 474 316 M 558 294 Q 544 318 526 316" fill="none" stroke={C.ink} style={{ strokeWidth: 2.0 }} />
                  {/* Teeth grid */}
                  <path d="M 468 342 L 532 342 M 472 356 L 528 356 M 478 342 L 478 356 M 488 342 L 488 356 M 500 342 L 500 356 M 512 342 L 512 356 M 522 342 L 522 356" fill="none" stroke={C.ink} style={{ strokeWidth: 1.6 }} />
                  <text x="500" y="168" fill={C.ink} style={{ fontFamily: `"${C.monoFont}", monospace`, fontSize: "14px", fontWeight: 700, textAnchor: "middle", letterSpacing: "2px" }}>{(C.figLabels && C.figLabels[0]) || ""}</text>
                </g>

                {/* PART 2: THORAX, RIBCAGE, CLAVICLES & SPINE — slides up from below */}
                <g transform={`translate(0, ${torsoDy.toFixed(2)})`}>
                  {/* Cut engraving plate border */}
                  <rect x="348" y="382" width="304" height="398" fill="rgba(218,208,182,0.52)" stroke={C.ink} style={{ strokeWidth: 1.3, strokeDasharray: "5 3" }} />
                  {/* Neck vertebrae */}
                  {[388, 400, 412].map((vy, i) => (
                    <rect key={i} x="484" y={vy} width="32" height="9" rx="3" fill="#cec3a5" stroke={C.ink} style={{ strokeWidth: 2 }} />
                  ))}
                  {/* Clavicles (collarbones) */}
                  <path d="M 500 426 Q 430 412 374 426 Q 368 434 380 438 Q 432 426 500 438 Z" fill="#d4cab0" stroke={C.ink} style={{ strokeWidth: 2.4 }} />
                  <path d="M 500 426 Q 570 412 626 426 Q 632 434 620 438 Q 568 426 500 438 Z" fill="#d4cab0" stroke={C.ink} style={{ strokeWidth: 2.4 }} />
                  {/* Thoracic Silhouette & Shading */}
                  <path d="M 380 442 C 362 500 374 606 410 666 L 444 654 L 444 762 L 556 762 L 556 654 L 590 666 C 626 606 638 500 620 442 Z" fill="url(#engrave-cross)" stroke="none" />
                  {/* Central Spine & Sternum */}
                  <path d="M 488 436 L 512 436 L 508 618 L 500 634 L 492 618 Z" fill="#cfc4a6" stroke={C.ink} style={{ strokeWidth: 2.5 }} />
                  {[642, 660, 678, 696, 714, 732, 750].map((sy, i) => (
                    <rect key={i} x="486" y={sy} width="28" height="13" rx="3" fill="#cfc4a6" stroke={C.ink} style={{ strokeWidth: 2.0 }} />
                  ))}
                  {/* 7 Pairs of Engraved Anatomical Ribs */}
                  {[0, 1, 2, 3, 4, 5, 6].map((ri) => {
                    const ry = 454 + ri * 26;
                    const span = 104 + Math.sin((ri / 6) * Math.PI) * 32;
                    const drop = 18 + ri * 4;
                    return (
                      <g key={ri} fill="none" stroke={C.ink}>
                        <path d={`M 490 ${ry} C ${490 - span * 0.55} ${ry - 10} ${490 - span} ${ry + 4} ${490 - span + 8} ${ry + drop} C ${490 - span + 20} ${ry + drop + 12} ${490 - span * 0.4} ${ry + drop + 4} 490 ${ry + 12}`} style={{ strokeWidth: 3.0 }} />
                        <path d={`M 510 ${ry} C ${510 + span * 0.55} ${ry - 10} ${510 + span} ${ry + 4} ${510 + span - 8} ${ry + drop} C ${510 + span - 20} ${ry + drop + 12} ${510 + span * 0.4} ${ry + drop + 4} 510 ${ry + 12}`} style={{ strokeWidth: 3.0 }} />
                        {/* Fine rib hatching */}
                        <path d={`M ${490 - span * 0.85} ${ry + 8} L ${490 - span * 0.65} ${ry + 15}`} style={{ strokeWidth: 1.2 }} opacity="0.65" />
                        <path d={`M ${510 + span * 0.85} ${ry + 8} L ${510 + span * 0.65} ${ry + 15}`} style={{ strokeWidth: 1.2 }} opacity="0.65" />
                      </g>
                    );
                  })}
                  {/* Anatomical Heart & Major Vessels inside ribcage */}
                  <path d="M 505 496 C 482 486 468 514 484 544 C 496 564 522 578 534 556 C 546 534 532 504 505 496 Z" fill={C.ink} opacity="0.72" />
                  <path d="M 505 496 C 504 470 518 462 522 484" fill="none" stroke={C.ink} style={{ strokeWidth: 4 }} />
                  <text x="500" y="806" fill={C.ink} style={{ fontFamily: `"${C.monoFont}", monospace`, fontSize: "14px", fontWeight: 700, textAnchor: "middle", letterSpacing: "2px" }}>{(C.figLabels && C.figLabels[1]) || ""}</text>
                </g>

                {/* PART 3: LEFT ARM & ARTICULATED SKELETAL HAND — slides in from left (organic 19th-c. bone engraving) */}
                <g transform={`translate(${leftArmDx.toFixed(2)}, 0) rotate(${leftArmRot.toFixed(2)} 348 446)`}>
                  <rect x="206" y="424" width="146" height="378" fill="rgba(218,208,182,0.46)" stroke={C.ink} style={{ strokeWidth: 1.2, strokeDasharray: "5 3" }} />
                  {/* Anatomical Humerus with rounded shoulder head & elbow condyle */}
                  <path d="M 342 436 C 322 430 302 448 300 472 C 298 498 290 554 276 610 C 266 620 268 634 284 636 C 300 638 308 624 304 612 C 314 558 326 504 338 476 C 350 462 354 442 342 436 Z" fill="#cec3a5" stroke={C.ink} style={{ strokeWidth: 2.5 }} />
                  <path d="M 342 436 C 322 430 302 448 300 472 C 298 498 290 554 276 610 L 304 612 C 314 558 326 504 338 476 Z" fill="url(#engrave-hatch)" />
                  {/* Curved Radius & Ulna forearm bones */}
                  <path d="M 272 638 C 262 666 254 696 248 724 C 254 730 264 730 268 724 C 272 696 280 668 286 640 Z" fill="#d4cab0" stroke={C.ink} style={{ strokeWidth: 2.1 }} />
                  <path d="M 290 640 C 294 668 292 696 284 724 C 288 730 296 730 300 724 C 306 696 310 668 304 638 Z" fill="#d4cab0" stroke={C.ink} style={{ strokeWidth: 2.1 }} />
                  {/* Carpals + organic curved phalanges (skeletal hand reaching downward) */}
                  <path d="M 248 728 C 260 724 286 724 298 730 C 304 742 300 752 292 756 C 278 758 258 758 244 752 Z" fill="#cec3a5" stroke={C.ink} style={{ strokeWidth: 2.0 }} />
                  <path d="M 248 752 C 240 768 232 782 224 794 M 260 756 C 254 776 248 794 244 808 M 274 756 C 272 778 270 796 268 812 M 286 756 C 288 776 292 792 294 804 M 298 742 C 310 750 320 762 324 772" fill="none" stroke={C.ink} style={{ strokeWidth: 3.1, strokeLinecap: "round" }} />
                  {/* Knuckle articulation joints */}
                  <g fill={C.ink}>
                    <circle cx="236" cy="774" r="2.2" /><circle cx="252" cy="782" r="2.2" /><circle cx="271" cy="784" r="2.2" /><circle cx="290" cy="780" r="2.2" />
                  </g>
                  <text x="278" y="414" fill={C.ink} style={{ fontFamily: `"${C.monoFont}", monospace`, fontSize: "13px", fontWeight: 700, textAnchor: "middle" }}>{(C.figLabels && C.figLabels[2]) || ""}</text>
                </g>

                {/* PART 4: RIGHT ARM & ARTICULATED SKELETAL HAND — slides in from right */}
                <g transform={`translate(${rightArmDx.toFixed(2)}, 0) rotate(${rightArmRot.toFixed(2)} 652 446)`}>
                  <rect x="648" y="424" width="146" height="378" fill="rgba(218,208,182,0.46)" stroke={C.ink} style={{ strokeWidth: 1.2, strokeDasharray: "5 3" }} />
                  <path d="M 658 436 C 678 430 698 448 700 472 C 702 498 710 554 724 610 C 734 620 732 634 716 636 C 700 638 692 624 696 612 C 686 558 674 504 662 476 C 650 462 646 442 658 436 Z" fill="#cec3a5" stroke={C.ink} style={{ strokeWidth: 2.5 }} />
                  <path d="M 658 436 C 678 430 698 448 700 472 C 702 498 710 554 724 610 L 696 612 C 686 558 674 504 662 476 Z" fill="url(#engrave-hatch)" />
                  <path d="M 728 638 C 738 666 746 696 752 724 C 746 730 736 730 732 724 C 728 696 720 668 714 640 Z" fill="#d4cab0" stroke={C.ink} style={{ strokeWidth: 2.1 }} />
                  <path d="M 710 640 C 706 668 708 696 716 724 C 712 730 704 730 700 724 C 694 696 690 668 696 638 Z" fill="#d4cab0" stroke={C.ink} style={{ strokeWidth: 2.1 }} />
                  <path d="M 752 728 C 740 724 714 724 702 730 C 696 742 700 752 708 756 C 722 758 742 758 756 752 Z" fill="#cec3a5" stroke={C.ink} style={{ strokeWidth: 2.0 }} />
                  <path d="M 752 752 C 760 768 768 782 776 794 M 740 756 C 746 776 752 794 756 808 M 726 756 C 728 778 730 796 732 812 M 714 756 C 712 776 708 792 706 804 M 702 742 C 690 750 680 762 676 772" fill="none" stroke={C.ink} style={{ strokeWidth: 3.1, strokeLinecap: "round" }} />
                  <g fill={C.ink}>
                    <circle cx="764" cy="774" r="2.2" /><circle cx="748" cy="782" r="2.2" /><circle cx="729" cy="784" r="2.2" /><circle cx="710" cy="780" r="2.2" />
                  </g>
                  <text x="722" y="414" fill={C.ink} style={{ fontFamily: `"${C.monoFont}", monospace`, fontSize: "13px", fontWeight: 700, textAnchor: "middle" }}>{(C.figLabels && C.figLabels[3]) || ""}</text>
                </g>

                {/* BLACK SURGICAL STITCHES SEWING THE JOINTS ON THE WORD! */}
                {stitchSeams.map((s, si) => {
                  const st = C.stitchTimes[si] ?? 0.36 + si * 0.14;
                  const prog = expoOut(clamp01((t - st) / 0.14));
                  if (prog <= 0.001) return null;
                  const curX2 = s.x1 + (s.x2 - s.x1) * prog;
                  const curY2 = s.y1 + (s.y2 - s.y1) * prog;
                  const dx = s.x2 - s.x1;
                  const dy = s.y2 - s.y1;
                  const segLen = Math.hypot(dx, dy) || 1;
                  const nx = -dy / segLen;
                  const ny = dx / segLen;
                  const visibleTicks = Math.floor(s.count * prog + 0.35);

                  return (
                    <g key={si}>
                      {/* Dark incision / seam line */}
                      <line
                        x1={s.x1}
                        y1={s.y1}
                        x2={curX2}
                        y2={curY2}
                        stroke={C.ink}
                        style={{ strokeWidth: 6.5, strokeLinecap: "round" }}
                      />
                      {/* Crossed surgical thread stitches with slight hand-pulled irregularity */}
                      {Array.from({ length: visibleTicks }).map((_, ti) => {
                        const frac = (ti + 0.5) / s.count;
                        const px = s.x1 + dx * frac;
                        const py = s.y1 + dy * frac;
                        const jitter = ((ti * 17 + si * 11) % 7) - 3;
                        const half = s.len * 0.54;
                        return (
                          <g key={ti}>
                            <line
                              x1={px - nx * half + jitter}
                              y1={py - ny * half - jitter * 0.5}
                              x2={px + nx * half - jitter}
                              y2={py + ny * half + jitter * 0.5}
                              stroke={C.ink}
                              style={{ strokeWidth: 5.2, strokeLinecap: "round" }}
                            />
                            <circle cx={px - nx * half + jitter} cy={py - ny * half - jitter * 0.5} r="2.6" fill={C.ink} />
                            <circle cx={px + nx * half - jitter} cy={py + ny * half + jitter * 0.5} r="2.6" fill={C.ink} />
                          </g>
                        );
                      })}
                    </g>
                  );
                })}
              </svg>
            )}

            {/* Bottom plate caption */}
            <div
              style={{
                ...A,
                left: "5%",
                right: "5%",
                bottom: "3.4%",
                textAlign: "center",
                fontFamily: `"${C.monoFont}", monospace`,
                fontSize: Math.max(11, Math.round(sheetW * (isPortrait ? 0.018 : 0.012))),
                fontWeight: 700,
                letterSpacing: "0.14em",
                color: C.ink,
                opacity: 0.78,
                borderTop: `1px solid rgba(10,17,20,0.4)`,
                paddingTop: 6,
                zIndex: 4,
              }}
            >
              {C.captionLine}
            </div>

            {/* Huge lowercase Didone serif headline (~85% width!) centered cleanly over upper plate */}
            <div
              style={{
                ...A,
                left: "3%",
                top: isPortrait ? "14%" : "10.5%",
                width: "94%",
                textAlign: "center",
                fontFamily: `"${C.font}", Georgia, serif`,
                fontWeight: 900,
                fontSize: headlineSize,
                letterSpacing: "-0.056em",
                color: C.ink,
                textShadow: "0 2px 14px rgba(196,184,154,0.82), 0 0 28px rgba(196,184,154,0.65)",
                zIndex: 6,
              }}
            >
              {renderedLines}
            </div>

            {/* Soft aged vignette inside sheet */}
            <div
              style={{
                ...A,
                inset: 0,
                background:
                  "radial-gradient(ellipse at 50% 50%, transparent 62%, rgba(22,16,10,0.34) 100%)",
                pointerEvents: "none",
                zIndex: 7,
              }}
            />
          </div>
        </div>

        {/* Closing horizontal slit darkening on last 3 frames to match-cut cleanly into Scene 3 opening eye */}
        {slitDark > 0.001 ? (
          <>
            <div
              style={{
                ...A,
                left: 0,
                right: 0,
                top: 0,
                height: `${(46 * slitDark).toFixed(2)}%`,
                background: "#090c0d",
                zIndex: 9,
              }}
            />
            <div
              style={{
                ...A,
                left: 0,
                right: 0,
                bottom: 0,
                height: `${(46 * slitDark).toFixed(2)}%`,
                background: "#090c0d",
                zIndex: 9,
              }}
            />
          </>
        ) : null}

        {/* Fine film grain (100% deterministic) */}
        <div
          style={{
            ...A,
            inset: 0,
            opacity: 0.06,
            backgroundImage:
              "repeating-radial-gradient(circle at 25% 35%, rgba(255,255,255,0.45) 0px, transparent 1px, rgba(0,0,0,0.45) 2px, transparent 3px)",
            backgroundSize: "7px 7px",
            backgroundPosition: `${(grainStep * 31) % 7}px ${(grainStep * 47) % 7}px`,
            mixBlendMode: "overlay",
            pointerEvents: "none",
            zIndex: 10,
          }}
        />
      </div>
    );
  };

  if (isZoomFast) {
    return (
      <div style={{ ...A, inset: 0, width, height, overflow: "hidden" }}>
        <MotionBlur time={time} fps={fps || 24} shutter={180} samples={18} render={renderScene} />
      </div>
    );
  }
  return renderScene(time);
}
