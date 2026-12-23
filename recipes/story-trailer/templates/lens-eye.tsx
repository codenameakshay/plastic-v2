// size: 1920x1080 or 1080x1920
// Story trailer — Scene 3: Pull back from an opening eye seen through a round brass lantern-slide lens mounted on aged archival specimen paper, then plunge straight into the pupil.
// Edit CONFIG only. Set frameKind: "lantern-slide" | "brass-lens" | "keyhole". No television.
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, fps, width, height, assets }) {
  const CONFIG = {
    frameKind: "lantern-slide", // "lantern-slide" | "brass-lens" | "keyhole"
    slideLabelTop: "LANTERN SLIDE NO. IV  —  INGOLSTADT LABORATORY",
    slideLabelBot: "OPTICAL SPECIMEN · MAGNIFICATION 4× · NOV. 1818",
    plateCode: "PL. IV",
    lines: ["it opens", "its eyes."],
    wordTimes: [0.28, 0.42, 0.62, 0.78],
    paper: "#bfb395",
    lensTint: "#74806e",
    ink: "#091012",
    nextPaper: "#a6a28d",
    font: "Playfair Display",
    monoFont: "Courier Prime",
    pullEnd: 0.42,
    zoomStart: 1.38,
    zoomEnd: 2.083,
    duration: 2.083,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const isPortrait = height > width;
  const clamp01 = (v) => Math.max(0, Math.min(1, v));
  const expoOut = (u) => (u >= 1 ? 1 : 1 - Math.pow(2, -10 * u));

  const wordsByLine = C.lines.map((ln) => ln.split(/\s+/).filter(Boolean));
  const longestLine = Math.max(...C.lines.map((l) => l.length), 5);
  // Massive ~85% width lowercase Didone type cleanly readable on aged specimen paper
  const headlineSize = Math.round(
    Math.min(
      isPortrait ? height * 0.11 : height * 0.23,
      (width * (isPortrait ? 0.90 : 0.85)) / Math.max(3.8, longestLine * (isPortrait ? 0.50 : 0.48))
    )
  );

  // Round antique brass lantern-slide lens centered slightly below upper text
  const portraitLensRatio = C.frameKind === "brass-lens" ? 0.60 : 0.66;
  const lensD = Math.round(Math.min(width * (isPortrait ? portraitLensRatio : 0.34), height * (isPortrait ? 0.36 : 0.56)));
  const lensCx = width * 0.50;
  const lensCy = height * (isPortrait ? 0.56 : 0.55);

  const isPullFast = time <= C.pullEnd * 0.65;
  const isZoomFast = time >= C.zoomStart + 0.06 && time <= C.zoomEnd - 0.14;
  const grainStep = Math.floor(time * 12);

  const deckleClip =
    "polygon(0.7% 0.9%, 14% 0.4%, 29% 1.1%, 45% 0.5%, 61% 1.0%, 77% 0.4%, 92% 1.1%, 99.3% 0.8%, 99.5% 22%, 98.9% 46%, 99.6% 71%, 99.1% 99.1%, 84% 99.5%, 66% 98.9%, 48% 99.5%, 31% 98.8%, 13% 99.4%, 0.8% 99.0%, 0.4% 74%, 1.0% 50%, 0.5% 25%)";

  const renderScene = (t) => {
    // 1) Fast expo-out pull-back from opening eye filling the lens
    const pullU = clamp01(t / C.pullEnd);
    const pullScale = 3.05 - 2.05 * expoOut(pullU);

    // 2) Slow ominous creep while headline holds
    const holdU = clamp01((t - C.pullEnd) / Math.max(0.1, C.zoomStart - C.pullEnd));
    const holdScale = 1 + 0.08 * holdU;

    // 3) Exponential zoom straight into the dark pupil
    const zoomU = clamp01((t - C.zoomStart) / Math.max(0.1, C.zoomEnd - C.zoomStart));
    const zoomAdd = 13.5 * Math.pow(zoomU, 2.25);
    const camScale = pullScale * holdScale + zoomAdd;

    // Eyelid horizontal slit opening on first 4 frames (bridges Scene 2 exit!)
    const slitU = clamp01(t / 0.18);
    const slitOpen = expoOut(slitU);

    // Inside-the-pupil preview of Scene 4's pinned letter during final 4 frames
    const portalU = clamp01((t - (C.zoomEnd - 0.18)) / 0.18);
    const portalScale = 0.08 + 0.64 * Math.pow(portalU, 1.35);

    let globalIdx = 0;
    const renderedLines = wordsByLine.map((lineWords, li) => (
      <div key={li} style={{ lineHeight: 0.84 }}>
        {lineWords.map((w, wi) => {
          const wt = C.wordTimes[globalIdx] !== undefined ? C.wordTimes[globalIdx] : 0.28 + globalIdx * 0.16;
          globalIdx += 1;
          const wu = clamp01((t - wt) / 0.08);
          const op = expoOut(wu);
          return (
            <span
              key={`${li}-${wi}`}
              style={{
                display: "inline-block",
                marginRight: wi < lineWords.length - 1 ? "0.18em" : 0,
                opacity: op,
              }}
            >
              {w}
            </span>
          );
        })}
      </div>
    ));

    const paperDark = `color-mix(in srgb, ${C.paper} 76%, #4a412d)`;

    return (
      <div style={{ ...A, inset: 0, width, height, overflow: "hidden", background: "#11100c" }}>
        <div
          style={{
            ...A,
            inset: 0,
            transform: `scale(${camScale.toFixed(4)})`,
            transformOrigin: `${((lensCx / width) * 100).toFixed(2)}% ${((lensCy / height) * 100).toFixed(2)}%`,
          }}
        >
          {/* Aged archival specimen paper sheet with uneven deckled edge */}
          <div
            style={{
              ...A,
              inset: 0,
              clipPath: deckleClip,
              WebkitClipPath: deckleClip,
              background: `radial-gradient(ellipse at 50% 48%, ${C.paper} 0%, ${paperDark} 100%)`,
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
                  opacity: 0.54,
                  mixBlendMode: "multiply",
                  filter: "sepia(0.24) contrast(1.14)",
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

            {/* Engraved optical mount markings, fold creases, stains, and specimen rulings */}
            <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0, pointerEvents: "none" }}>
              {/* Paper fold creases */}
              <line x1={width * 0.5} y1="0" x2={width * 0.498} y2={height} stroke="rgba(42,32,18,0.20)" style={{ strokeWidth: 3 }} />
              <line x1="0" y1={height * 0.55} x2={width} y2={height * 0.548} stroke="rgba(42,32,18,0.18)" style={{ strokeWidth: 2.2 }} />
              {C.frameKind === "brass-lens" ? (
                <g>
                  <circle cx={lensCx} cy={lensCy} r={lensD * 0.69} fill="rgba(34,29,21,0.08)" stroke="rgba(16,22,22,0.52)" style={{ strokeWidth: 2.5 }} />
                  <circle cx={lensCx} cy={lensCy} r={lensD * 0.65} fill="none" stroke="rgba(16,22,22,0.32)" style={{ strokeWidth: 1.2, strokeDasharray: "6 4" }} />
                  <text x={lensCx} y={lensCy - lensD * 0.72} fill={C.ink} style={{ fontFamily: `"${C.monoFont}", monospace`, fontSize: "18px", fontWeight: 700, textAnchor: "middle" }}>N</text>
                  <text x={lensCx} y={lensCy + lensD * 0.76} fill={C.ink} style={{ fontFamily: `"${C.monoFont}", monospace`, fontSize: "18px", fontWeight: 700, textAnchor: "middle" }}>S</text>
                  <text x={lensCx - lensD * 0.75} y={lensCy + 6} fill={C.ink} style={{ fontFamily: `"${C.monoFont}", monospace`, fontSize: "18px", fontWeight: 700, textAnchor: "middle" }}>W</text>
                  <text x={lensCx + lensD * 0.75} y={lensCy + 6} fill={C.ink} style={{ fontFamily: `"${C.monoFont}", monospace`, fontSize: "18px", fontWeight: 700, textAnchor: "middle" }}>E</text>
                </g>
              ) : C.frameKind === "keyhole" ? (
                <g>
                  {/* Ornate vertical antique escutcheon plate framing the keyhole */}
                  <path
                    d={`M ${lensCx - lensD * 0.56} ${lensCy - lensD * 0.62} Q ${lensCx} ${lensCy - lensD * 0.78} ${lensCx + lensD * 0.56} ${lensCy - lensD * 0.62} L ${lensCx + lensD * 0.50} ${lensCy + lensD * 0.78} Q ${lensCx} ${lensCy + lensD * 0.94} ${lensCx - lensD * 0.50} ${lensCy + lensD * 0.78} Z`}
                    fill="rgba(36,30,22,0.16)"
                    stroke="rgba(16,22,22,0.58)"
                    style={{ strokeWidth: 2.8 }}
                  />
                  <path
                    d={`M ${lensCx - lensD * 0.49} ${lensCy - lensD * 0.56} Q ${lensCx} ${lensCy - lensD * 0.70} ${lensCx + lensD * 0.49} ${lensCy - lensD * 0.56} L ${lensCx + lensD * 0.43} ${lensCy + lensD * 0.72} Q ${lensCx} ${lensCy + lensD * 0.86} ${lensCx - lensD * 0.43} ${lensCy + lensD * 0.72} Z`}
                    fill="none"
                    stroke="rgba(16,22,22,0.30)"
                    style={{ strokeWidth: 1.3, strokeDasharray: "6 4" }}
                  />
                  {[
                    [lensCx - lensD * 0.40, lensCy - lensD * 0.52],
                    [lensCx + lensD * 0.40, lensCy - lensD * 0.52],
                    [lensCx - lensD * 0.36, lensCy + lensD * 0.68],
                    [lensCx + lensD * 0.36, lensCy + lensD * 0.68],
                  ].map(([px, py], pi) => (
                    <g key={pi}>
                      <circle cx={px} cy={py} r="7" fill="#3a3020" stroke={C.ink} style={{ strokeWidth: 2 }} />
                      <circle cx={px - 1.5} cy={py - 1.5} r="2.2" fill="#b8a16b" />
                    </g>
                  ))}
                  {/* Flared lower keyhole ward slot descending beneath the circular eye bore */}
                  <path
                    d={`M ${lensCx - lensD * 0.24} ${lensCy + lensD * 0.34} L ${lensCx + lensD * 0.24} ${lensCy + lensD * 0.34} L ${lensCx + lensD * 0.34} ${lensCy + lensD * 0.80} L ${lensCx - lensD * 0.34} ${lensCy + lensD * 0.80} Z`}
                    fill="#0d0f0e"
                    stroke="#4b4333"
                    style={{ strokeWidth: 10, strokeLinejoin: "round" }}
                  />
                  <path
                    d={`M ${lensCx - lensD * 0.20} ${lensCy + lensD * 0.38} L ${lensCx + lensD * 0.20} ${lensCy + lensD * 0.38} L ${lensCx + lensD * 0.28} ${lensCy + lensD * 0.76} L ${lensCx - lensD * 0.28} ${lensCy + lensD * 0.76} Z`}
                    fill="#060808"
                    stroke="#6b5e42"
                    style={{ strokeWidth: 2.5 }}
                  />
                </g>
              ) : (
                <g>
                  {/* Lantern slide wooden/pasteboard mounting plate corners */}
                  <rect
                    x={lensCx - lensD * 0.76}
                    y={lensCy - lensD * 0.66}
                    width={lensD * 1.52}
                    height={lensD * 1.32}
                    rx="6"
                    fill="rgba(34,29,21,0.10)"
                    stroke="rgba(16,22,22,0.48)"
                    style={{ strokeWidth: 2.2 }}
                  />
                  <rect
                    x={lensCx - lensD * 0.72}
                    y={lensCy - lensD * 0.62}
                    width={lensD * 1.44}
                    height={lensD * 1.24}
                    fill="none"
                    stroke="rgba(16,22,22,0.28)"
                    style={{ strokeWidth: 1.2, strokeDasharray: "6 4" }}
                  />
                </g>
              )}
              {/* Fine optical axis lines radiating from lens */}
              <line x1={width * 0.05} y1={lensCy} x2={width * 0.95} y2={lensCy} stroke="rgba(16,22,22,0.26)" style={{ strokeWidth: 1.2 }} />
              <line x1={lensCx} y1={height * 0.08} x2={lensCx} y2={height * 0.92} stroke="rgba(16,22,22,0.24)" style={{ strokeWidth: 1.2 }} />
              {/* Degree tick marks around outer brass ring (lantern-slide & brass-lens) */}
              {C.frameKind !== "keyhole"
                ? Array.from({ length: 36 }).map((_, i) => {
                    const ang = (i * 10 * Math.PI) / 180;
                    const r1 = lensD * 0.565;
                    const r2 = lensD * (i % 3 === 0 ? 0.615 : 0.59);
                    return (
                      <line
                        key={i}
                        x1={lensCx + Math.cos(ang) * r1}
                        y1={lensCy + Math.sin(ang) * r1}
                        x2={lensCx + Math.cos(ang) * r2}
                        y2={lensCy + Math.sin(ang) * r2}
                        stroke={C.ink}
                        style={{ strokeWidth: i % 3 === 0 ? 2.2 : 1.1 }}
                        opacity="0.58"
                      />
                    );
                  })
                : null}
              {/* 4 riveted corner brass pins on the lantern slide plate */}
              {C.frameKind === "lantern-slide"
                ? [
                    [lensCx - lensD * 0.68, lensCy - lensD * 0.58],
                    [lensCx + lensD * 0.68, lensCy - lensD * 0.58],
                    [lensCx - lensD * 0.68, lensCy + lensD * 0.58],
                    [lensCx + lensD * 0.68, lensCy + lensD * 0.58],
                  ].map(([px, py], pi) => (
                    <g key={pi}>
                      <circle cx={px} cy={py} r="7" fill="#443822" stroke={C.ink} style={{ strokeWidth: 2 }} />
                      <circle cx={px - 1.5} cy={py - 1.5} r="2.2" fill="#b8a16b" />
                    </g>
                  ))
                : null}
            </svg>

            {/* Real set optical specimen typography top & bottom */}
            <div
              style={{
                ...A,
                left: "6%",
                right: "6%",
                top: isPortrait ? "5%" : "4.5%",
                display: "flex",
                justifyContent: "space-between",
                fontFamily: `"${C.monoFont}", monospace`,
                fontSize: Math.max(12, Math.round(Math.min(width, height) * 0.017)),
                fontWeight: 700,
                letterSpacing: "0.14em",
                color: C.ink,
                opacity: 0.66,
                borderBottom: `1.5px solid rgba(10,17,20,0.38)`,
                paddingBottom: 6,
              }}
            >
              <span>{C.slideLabelTop}</span>
              <span>{C.plateCode || ""}</span>
            </div>

            <div
              style={{
                ...A,
                left: "6%",
                right: "6%",
                bottom: isPortrait ? "5%" : "4.2%",
                textAlign: "center",
                fontFamily: `"${C.monoFont}", monospace`,
                fontSize: Math.max(12, Math.round(Math.min(width, height) * 0.016)),
                fontWeight: 700,
                letterSpacing: "0.16em",
                color: C.ink,
                opacity: 0.66,
                borderTop: `1.5px solid rgba(10,17,20,0.38)`,
                paddingTop: 6,
              }}
            >
              {C.slideLabelBot}
            </div>

            {/* Antique Blackened-Brass Round Lantern-Slide Optical Lens Housing */}
            <div
              style={{
                ...A,
                left: lensCx - lensD / 2 - 22,
                top: lensCy - lensD / 2 - 22,
                width: lensD + 44,
                height: lensD + 44,
                borderRadius: "50%",
                background:
                  "radial-gradient(circle at 32% 28%, #4b4333 0%, #24211a 46%, #0b0d0c 82%, #1e1a13 100%)",
                boxShadow:
                  "0 24px 54px rgba(0,0,0,0.72), inset 0 3px 6px rgba(255,244,210,0.22), inset 0 -4px 10px rgba(0,0,0,0.85)",
                zIndex: 3,
              }}
            >
              {/* Inner milled brass retainer ring */}
              <div
                style={{
                  ...A,
                  left: 14,
                  top: 14,
                  width: lensD + 16,
                  height: lensD + 16,
                  borderRadius: "50%",
                  border: "4px solid #6b5e42",
                  boxSizing: "border-box",
                  boxShadow: "inset 0 0 18px rgba(0,0,0,0.9)",
                }}
              />
              {/* Round Glass Optical Aperture holding the REAL opening eye video */}
              <div
                style={{
                  ...A,
                  left: 22,
                  top: 22,
                  width: lensD,
                  height: lensD,
                  borderRadius: "50%",
                  overflow: "hidden",
                  background: C.lensTint,
                  boxShadow: "inset 0 0 46px rgba(0,0,0,0.88)",
                }}
              >
                {assets && assets.eye ? (
                  <img
                    src={assets.eye.url}
                    style={{
                      ...A,
                      left: "-20%",
                      top: "-10%",
                      width: "140%",
                      height: "120%",
                      objectFit: "cover",
                      objectPosition: "52% 48%",
                      filter:
                        "grayscale(0.72) sepia(0.32) hue-rotate(46deg) contrast(1.30) brightness(0.98)",
                    }}
                  />
                ) : (
                  <div
                    style={{
                      ...A,
                      inset: 0,
                      background:
                        "radial-gradient(circle at 50% 50%, #090d0c 0%, #090d0c 16%, #455240 17%, #263122 34%, #959c84 36%, #565b4c 100%)",
                    }}
                  />
                )}

                {/* Subtle glass lens curvature shading + faint optical reticle + antique glass reflection */}
                <div
                  style={{
                    ...A,
                    inset: 0,
                    background:
                      "radial-gradient(circle at 50% 50%, transparent 56%, rgba(8,12,10,0.72) 100%)",
                  }}
                />
                <div
                  style={{
                    ...A,
                    left: "12%",
                    top: "10%",
                    width: "34%",
                    height: "18%",
                    borderRadius: "50%",
                    transform: "rotate(-26deg)",
                    background:
                      "radial-gradient(ellipse at 50% 50%, rgba(255,250,234,0.22) 0%, transparent 72%)",
                  }}
                />
              </div>
            </div>

            {/* Soft feathered organic foxing stains */}
            <div
              style={{
                ...A,
                inset: 0,
                background:
                  "radial-gradient(ellipse 20% 18% at 15% 78%, rgba(92,66,34,0.15) 0%, transparent 72%), radial-gradient(ellipse 22% 18% at 85% 24%, rgba(84,60,30,0.14) 0%, transparent 70%)",
                pointerEvents: "none",
              }}
            />

            {/* Huge lowercase Didone serif headline (~85% width!) cleanly framing the upper lens without covering the pupil */}
            <div
              style={{
                ...A,
                left: "5%",
                top: isPortrait ? "10%" : "6.5%",
                width: "90%",
                textAlign: "center",
                fontFamily: `"${C.font}", Georgia, serif`,
                fontWeight: 900,
                fontSize: headlineSize,
                letterSpacing: "-0.056em",
                color: C.ink,
                zIndex: 5,
                opacity: 1 - clamp01((t - (C.zoomStart + 0.14)) / 0.16),
                textShadow: "0 2px 16px rgba(196,184,154,0.82), 0 0 28px rgba(196,184,154,0.65)",
              }}
            >
              {renderedLines}
            </div>

            {/* Vignette around aged specimen page */}
            <div
              style={{
                ...A,
                inset: 0,
                background: "radial-gradient(ellipse at 50% 50%, transparent 56%, rgba(24,18,11,0.36) 100%)",
                pointerEvents: "none",
                zIndex: 6,
              }}
            />
          </div>
        </div>

        {/* Opening horizontal slit bars on first 4 frames (match cut from Scene 2) */}
        {slitOpen < 0.995 ? (
          <>
            <div
              style={{
                ...A,
                left: 0,
                right: 0,
                top: 0,
                height: `${(44 * (1 - slitOpen)).toFixed(2)}%`,
                background: "#090c0d",
                zIndex: 8,
              }}
            />
            <div
              style={{
                ...A,
                left: 0,
                right: 0,
                bottom: 0,
                height: `${(44 * (1 - slitOpen)).toFixed(2)}%`,
                background: "#090c0d",
                zIndex: 8,
              }}
            />
          </>
        ) : null}

        {/* Dark pupil portal emerging into Scene 4's pinned letter on final 4 frames */}
        {portalU > 0.001 ? (
          <div
            style={{
              ...A,
              inset: 0,
              background: `rgba(11, 13, 8, ${(portalU * 0.96).toFixed(3)})`,
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              zIndex: 9,
            }}
          >
            <div
              style={{
                width: width * (isPortrait ? 0.86 : 0.76),
                height: height * (isPortrait ? 0.68 : 0.90),
                background: `radial-gradient(ellipse at 50% 44%, ${C.nextPaper} 0%, #6d6a59 100%)`,
                transform: `scale(${portalScale.toFixed(4)})`,
                opacity: Math.min(1, portalU * 1.4),
                boxShadow: "0 0 60px rgba(0,0,0,0.9)",
              }}
            />
          </div>
        ) : null}

        {/* Living film grain (100% deterministic) */}
        <div
          style={{
            ...A,
            inset: 0,
            opacity: 0.055,
            backgroundImage:
              "repeating-radial-gradient(circle at 20% 30%, rgba(255,255,255,0.45) 0px, transparent 1px, rgba(0,0,0,0.45) 2px, transparent 3px)",
            backgroundSize: "7px 7px",
            backgroundPosition: `${(grainStep * 29) % 7}px ${(grainStep * 43) % 7}px`,
            mixBlendMode: "overlay",
            pointerEvents: "none",
            zIndex: 10,
          }}
        />
      </div>
    );
  };

  if (isPullFast || isZoomFast) {
    return (
      <div style={{ ...A, inset: 0, width, height, overflow: "hidden" }}>
        <MotionBlur
          time={time}
          fps={fps || 24}
          shutter={180}
          samples={isZoomFast ? 20 : 14}
          render={renderScene}
        />
      </div>
    );
  }
  return renderScene(time);
}
