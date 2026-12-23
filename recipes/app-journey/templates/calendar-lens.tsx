// size: 1920x1080 (adapts to 1080x1920)
// App journey: paper-white Mac calendar opening on a soft wobbling red blob (0-0.3s), pulling back to
// large close-framed numbers running off the frame, sliding the red dot across 4 days, and opening the
// chosen day into a square photo that tilts and settles. Pair with templates/lens-warp.glsl on top (2.5-8s).
// Edit CONFIG only. Times are seconds from the start of THIS clip.
// Assets (optional): dayPhoto = square/landscape photo revealed inside the chosen day cell.
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, width, height, assets }) {
  const CONFIG = {
    dateHeader: "15 Oct, 2026",
    weekdayHeader: "Thursday",
    paperBg: "#f3f3f3",
    gridLine: "#dcdcdc",
    ink: "#1a1a1a",
    mutedInk: "#949494",
    accent: "#f50a0a",
    // Columns Sun..Sat (7 columns); active dot slides from startCol to targetCol across row 0.
    weekdays: ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    rows: [
      [
        { d: "11", dot: null, pill: null },
        { d: "12", dot: null, pill: null },
        { d: "13", dot: "#52c41a", pill: null },
        { d: "14", dot: "#fa8c16", pill: null },
        { d: "15", dot: null, pill: null },
        { d: "16", dot: null, pill: null },
        { d: "17", dot: "#c41d7f", pill: null },
      ],
      [
        { d: "18", dot: null, pill: null },
        { d: "19", dot: null, pill: "#a8e4ef" },
        { d: "20", dot: null, pill: null },
        { d: "21", dot: null, pill: "#a6b2f0" },
        { d: "22", dot: "#f5222d", pill: null },
        { d: "23", dot: null, pill: null },
        { d: "24", dot: null, pill: "#f2d3a8" },
      ],
      [
        { d: "25", dot: null, pill: null },
        { d: "26", dot: null, pill: "#c4eb9b" },
        { d: "27", dot: null, pill: "#a8e4ef" },
        { d: "28", dot: null, pill: "#a6b2f0" },
        { d: "29", dot: null, pill: null },
        { d: "30", dot: "#52c41a", pill: null },
        { d: "31", dot: null, pill: null },
      ],
    ],
    startCol: 0,
    targetCol: 4,
    // Key timings (seconds from start of clip; clip runs ~4.87s)
    blobEnd: 0.42,
    zoomOutEnd: 0.85,
    slideStart: 1.12,
    slideEnd: 2.65,
    photoOpenStart: 3.62,
    photoOpenEnd: 4.15,
    blurSamples: 8,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const clamp = (x, a, b) => Math.max(a, Math.min(b, x));
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x, 0, 1), 3);
  const easeInOutCubic = (x) => {
    const t = clamp(x, 0, 1);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };
  const easeOutBack = (x) => {
    const t = clamp(x, 0, 1);
    const c1 = 1.65;
    const c3 = c1 + 1;
    return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2);
  };

  const portrait = height > width;
  const W = portrait ? 1080 : 1920;
  const H = portrait ? 1920 : 1080;
  const fitScale = Math.min(width / W, height / H);

  // Large close-framed calendar geometry so numbers are bold and grid runs off the frame.
  // Flat coordinates here; templates/lens-warp.glsl on the top track applies the real barrel bulge (2.5-8s).
  const cellW = portrait ? 245 : 300;
  const cellH = portrait ? 235 : 272;
  const gridLeft = portrait ? 60 : 620;
  const gridTop = portrait ? 540 : 340;
  const colCenter = (c) => gridLeft + (c + 0.5) * cellW;
  const rowCenter = (r) => gridTop + (r + 0.5) * cellH;

  // Build organic wobbling SVG blob path for 0..0.42s opening (morphs cleanly into exact circle)
  const makeBlobPath = (radius, wobble, t) => {
    const pts = 48;
    const cx = 140;
    const cy = 140;
    let d = "";
    for (let i = 0; i < pts; i++) {
      const a = (i / pts) * Math.PI * 2;
      const wave =
        1 +
        wobble *
          (0.11 * Math.sin(3 * a + t * 14 + 0.4) +
            0.075 * Math.cos(5 * a - t * 11 + 1.1) +
            0.06 * Math.sin(2 * a - t * 8 + 2.0));
      const r = radius * wave;
      const x = cx + Math.cos(a) * r;
      const y = cy + Math.sin(a) * r;
      d += `${i === 0 ? "M" : "L"} ${x.toFixed(1)} ${y.toFixed(1)} `;
    }
    return d + "Z";
  };

  // Compute red dot column progress: gentle first step then rapid sweep across 4 days
  const dotColAt = (t) => {
    if (t <= C.slideStart) return C.startCol;
    if (t >= C.slideEnd) return C.targetCol;
    const u = (t - C.slideStart) / (C.slideEnd - C.slideStart);
    if (u < 0.32) {
      const s = easeInOutCubic(u / 0.32);
      return C.startCol + 1.0 * s;
    }
    const s2 = easeInOutCubic((u - 0.32) / 0.68);
    return C.startCol + 1.0 + (C.targetCol - C.startCol - 1.0) * s2;
  };

  const renderFrame = (t) => {
    const colPos = dotColAt(t);
    const dotX = colCenter(colPos);
    const dotY = rowCenter(0);

    // Camera framing:
    // 0.00-0.85s: opens super close on wobbling red blob (3.85x), pulls back to ~1.6x closer overview (1.06x)
    //             where 4 columns (Sun..Wed) + big header fill the right 65% and grid runs off right/bottom.
    // 1.45-2.65s: follows red dot to Thu (col 4), settling at camScale=0.88 so that when lens-warp.glsl
    //             ramps to strength=1.35 (~1.67x center zoom), exactly 5 cols (Tue..Sat) x 2 rows fill the frame!
    const zoomOutP = easeInOutCubic(t / C.zoomOutEnd);
    const trackP = easeInOutCubic((t - 1.45) / 1.15);
    const driftP = clamp((t - 2.65) / 2.2, 0, 1);

    const startZoom = portrait ? 3.2 : 3.85;
    const midZoom = portrait ? 0.96 : 1.08;
    const endZoom = portrait ? 0.98 : 1.04;
    let camScale = startZoom + (midZoom - startZoom) * zoomOutP;
    camScale = camScale + (endZoom - midZoom) * trackP + driftP * 0.02;

    // Overview centers left of Sun so Sun..Wed sit on right ~62% of frame like reference
    const overviewX = portrait ? colCenter(1.2) : colCenter(0.55);
    const overviewY = portrait ? rowCenter(0.45) : rowCenter(0.42);
    let camX = colCenter(C.startCol) + (overviewX - colCenter(C.startCol)) * zoomOutP;
    let camY = rowCenter(0) + (overviewY - rowCenter(0)) * zoomOutP;

    const followX = dotX;
    const followY = dotY + (portrait ? 38 : 26);
    camX = camX + (followX - camX) * trackP;
    camY = camY + (followY - camY) * trackP;

    // Subtle organic roll at opening (0 -> 0.50s)
    const openRoll = (1 - easeOutCubic(t / 0.50)) * -4.0;

    // Wobbling soft-edged red blob factor during 0..0.42s
    const blobP = 1 - easeOutCubic(t / C.blobEnd);
    const blobBlurPx = blobP * 9.5;
    // Neighboring numerals softly defocus while inside the opening macro blob zoom
    const gridDefocusPx = blobP * 2.8;

    // Red dot -> Square day photo morph with tilt and settle (3.62 -> 4.55s)
    const openP = clamp((t - C.photoOpenStart) / (C.photoOpenEnd - C.photoOpenStart), 0, 1);
    const openEase = easeOutBack(openP);
    const openClean = easeOutCubic(openP);
    const dotBaseD = portrait ? 168 : 182;
    const photoTargetW = portrait ? 256 : 292;
    const curW = dotBaseD + (photoTargetW - dotBaseD) * openEase;
    const curH = dotBaseD + (photoTargetW - dotBaseD) * openEase;
    // Morphs from full circle (50%) into crisp slightly-rounded square photo (6px)
    const curRadius = (curW / 2) * (1 - openClean) + 6 * openClean;
    const redOverlayOp = 1 - easeInOutCubic((t - (C.photoOpenStart + 0.14)) / 0.38);
    const photoOp = easeInOutCubic((t - C.photoOpenStart) / 0.26);

    // Photo tilt & spring settle as it grows from the dot (starts tilted -9deg, swings to +2.8deg, settles at -1.4deg)
    const tiltP = clamp((t - C.photoOpenStart) / 0.92, 0, 1);
    const photoTilt =
      t < C.photoOpenStart
        ? 0
        : -1.4 + Math.exp(-tiltP * 4.4) * Math.cos(tiltP * Math.PI * 2.15) * -7.8;

    // Header fades cleanly as we zoom onto the 5-col grid
    const headerOp = 1 - easeInOutCubic((t - 1.80) / 0.45);
    const dayPhoto = assets && assets.dayPhoto;

    // Velocity stretch on fast horizontal dot slide
    const velX = (dotColAt(t + 0.02) - dotColAt(t - 0.02)) / 0.04;
    const stretchX = 1 + Math.min(0.16, Math.abs(velX) * 0.032);
    const stretchY = 1 / Math.sqrt(stretchX);

    return (
      <div
        style={{
          ...A,
          left: 0,
          top: 0,
          width: W,
          height: H,
          background: C.paperBg,
          overflow: "hidden",
          fontFamily: "Plus Jakarta Sans, Inter, sans-serif",
        }}
      >
        {/* Subtle paper ambient vignette */}
        <div
          style={{
            ...A,
            inset: 0,
            background:
              "radial-gradient(ellipse at 50% 45%, rgba(255,255,255,0.52) 0%, rgba(232,232,232,0.42) 100%)",
          }}
        />

        {/* Camera container */}
        <div
          style={{
            ...A,
            left: 0,
            top: 0,
            width: W,
            height: H,
            transformOrigin: "0 0",
            transform: `translate(${W / 2}px, ${H / 2}px) rotate(${openRoll}deg) scale(${camScale}) translate(${-camX}px, ${-camY}px)`,
          }}
        >
          {/* Large Calendar Date Header */}
          <div
            style={{
              ...A,
              left: gridLeft + 46,
              top: gridTop - 255,
              opacity: headerOp,
              display: "flex",
              alignItems: "baseline",
              gap: 24,
              whiteSpace: "nowrap",
            }}
          >
            <span style={{ fontSize: 64, fontWeight: 700, color: C.ink, letterSpacing: -1.4 }}>
              {C.dateHeader}
            </span>
            <span style={{ fontSize: 60, fontWeight: 500, color: C.mutedInk, letterSpacing: -0.8 }}>
              {C.weekdayHeader}
            </span>
          </div>

          {/* Crisp flat grid lines (real lens-warp.glsl on top track curves them across edges!) */}
          <svg
            width={cellW * 10}
            height={cellH * 5}
            viewBox={`${gridLeft - cellW * 1.5} ${gridTop - cellH * 1.0} ${cellW * 10} ${cellH * 5}`}
            style={{
              ...A,
              left: gridLeft - cellW * 1.5,
              top: gridTop - cellH * 1.0,
              overflow: "visible",
              filter: gridDefocusPx > 0.2 ? `blur(${gridDefocusPx.toFixed(1)}px)` : "none",
            }}
          >
            {[0, 1, 2, 3].map((r) => (
              <line
                key={`hl-${r}`}
                x1={gridLeft - cellW * 1.5}
                y1={gridTop + r * cellH}
                x2={gridLeft + cellW * 8.5}
                y2={gridTop + r * cellH}
                stroke={C.gridLine}
                strokeWidth={2.0}
              />
            ))}
            {[0, 1, 2, 3, 4, 5, 6, 7].map((c) => (
              <line
                key={`vl-${c}`}
                x1={gridLeft + c * cellW}
                y1={gridTop - cellH * 0.7}
                x2={gridLeft + c * cellW}
                y2={gridTop + cellH * 3.8}
                stroke={C.gridLine}
                strokeWidth={2.0}
              />
            ))}
          </svg>

          {/* Large Weekday Labels */}
          {C.weekdays.map((wd, ci) => {
            const activeCol = Math.abs(colPos - ci) < 0.65;
            return (
              <div
                key={`wd-${ci}`}
                style={{
                  ...A,
                  left: colCenter(ci),
                  top: gridTop - 72,
                  transform: "translate(-50%, -50%)",
                  fontSize: 60,
                  fontWeight: 500,
                  color: activeCol && t > 2.2 ? "#6e6e6e" : C.mutedInk,
                  letterSpacing: -0.6,
                  filter: gridDefocusPx > 0.2 ? `blur(${gridDefocusPx.toFixed(1)}px)` : "none",
                }}
              >
                {wd}
              </div>
            );
          })}

          {/* Large Day Numbers, Pastel Pills, and Colored Event Dots */}
          {C.rows.map((row, ri) =>
            row.map((cell, ci) => {
              const isPassed = ri === 0 && ci < colPos - 0.35;
              const isUnderDot = ri === 0 && Math.abs(ci - colPos) < 0.35;
              const fadePast = isPassed ? 0.22 : 1;
              return (
                <div
                  key={`c-${ri}-${ci}`}
                  style={{
                    ...A,
                    left: colCenter(ci),
                    top: rowCenter(ri),
                    transform: "translate(-50%, -50%)",
                    display: "flex",
                    flexDirection: "column",
                    alignItems: "center",
                    justifyContent: "center",
                    filter: gridDefocusPx > 0.2 ? `blur(${(gridDefocusPx * 0.85).toFixed(1)}px)` : "none",
                  }}
                >
                  {cell.pill ? (
                    <div
                      style={{
                        width: 112,
                        height: 112,
                        borderRadius: 16,
                        background: cell.pill,
                        display: "flex",
                        alignItems: "center",
                        justifyContent: "center",
                        fontSize: 68,
                        fontWeight: 600,
                        color: C.ink,
                      }}
                    >
                      {cell.d}
                    </div>
                  ) : (
                    <div
                      style={{
                        fontSize: 72,
                        fontWeight: 500,
                        color: C.ink,
                        opacity: isUnderDot ? 0 : fadePast,
                      }}
                    >
                      {cell.d}
                    </div>
                  )}
                  {cell.dot ? (
                    <div
                      style={{
                        marginTop: 10,
                        width: 18,
                        height: 18,
                        borderRadius: "50%",
                        background: cell.dot,
                        opacity: fadePast,
                      }}
                    />
                  ) : null}
                </div>
              );
            })
          )}

          {/* Hero Wobbling Red Blob (0-0.42s) -> Crisp Red Date Dot -> Tilted Square Day Photo */}
          {blobP > 0.01 ? (
            <div
              style={{
                ...A,
                left: dotX,
                top: dotY,
                width: 280,
                height: 280,
                transform: `translate(-50%, -50%) scale(${(curW / 182) * (1 + blobP * 0.16)})`,
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
              }}
            >
              <svg
                width={280}
                height={280}
                viewBox="0 0 280 280"
                style={{
                  ...A,
                  inset: 0,
                  overflow: "visible",
                  filter: blobBlurPx > 0.2 ? `blur(${blobBlurPx.toFixed(1)}px)` : "none",
                }}
              >
                <path d={makeBlobPath(94, blobP, t)} fill={C.accent} />
              </svg>
              <span
                style={{
                  position: "relative",
                  zIndex: 2,
                  fontSize: 70,
                  fontWeight: 500,
                  color: "#ffffff",
                  letterSpacing: -1,
                }}
              >
                {C.rows[0][C.startCol].d}
              </span>
            </div>
          ) : (
            <div
              style={{
                ...A,
                left: dotX,
                top: dotY,
                width: curW,
                height: curH,
                transform: `translate(-50%, -50%) rotate(${photoTilt}deg) scale(${stretchX}, ${stretchY})`,
                borderRadius: curRadius,
                background: C.accent,
                overflow: "hidden",
                boxShadow:
                  openClean > 0.05
                    ? `0 ${14 * openClean}px ${32 * openClean}px rgba(0,0,0,${0.28 * openClean})`
                    : "none",
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
              }}
            >
              {/* Revealed square day photo */}
              {photoOp > 0.01 ? (
                dayPhoto ? (
                  <img
                    src={dayPhoto.url}
                    style={{
                      ...A,
                      inset: 0,
                      width: "100%",
                      height: "100%",
                      objectFit: "cover",
                      opacity: photoOp,
                      transform: `scale(${1.10 - 0.10 * openClean})`,
                    }}
                  />
                ) : (
                  <div
                    style={{
                      ...A,
                      inset: 0,
                      opacity: photoOp,
                      background: "linear-gradient(135deg, #2b86d6 0%, #68c5e8 55%, #f4b87e 100%)",
                    }}
                  />
                )
              ) : null}

              {/* Red tint overlay fading out cleanly as photo blooms */}
              {redOverlayOp > 0.01 ? (
                <div
                  style={{
                    ...A,
                    inset: 0,
                    background: C.accent,
                    opacity: redOverlayOp * (photoOp > 0.05 ? 0.65 : 1),
                  }}
                />
              ) : null}

              {/* Active date numeral inside red dot */}
              {redOverlayOp > 0.05 ? (
                <span
                  style={{
                    position: "relative",
                    zIndex: 2,
                    fontSize: 70,
                    fontWeight: 500,
                    color: "#ffffff",
                    opacity: redOverlayOp,
                    letterSpacing: -1,
                  }}
                >
                  {C.rows[0][Math.round(clamp(colPos, 0, 6))].d}
                </span>
              ) : null}
            </div>
          )}
        </div>
      </div>
    );
  };

  // Real MotionBlur only during the fast horizontal slide sweep (1.55s - 2.55s)
  const fastMove = time > 1.55 && time < 2.55;

  return (
    <div style={{ ...A, left: 0, top: 0, width, height, background: C.paperBg, overflow: "hidden" }}>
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
