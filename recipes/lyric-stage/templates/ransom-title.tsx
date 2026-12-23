// size: 1920x1080 or 1080x1920
// Lyric Stage: Cut-out magazine ransom letters popping onto crisp studio white,
// optionally followed by 4 vertical preview cards + animated cursor click & zoom into the next set.
// Edit CONFIG only. Works standalone with any 1-2 line title.
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, frame, fps = 30, width, height, assets = {} }) {
  const CONFIG = {
    bg: "#FFFFFF",
    accent: "#D92638", // drives the ransom palette via color-mix
    lines: ["LYRIC", "STAGE"],
    startAt: 0.07, // first letter pop time (s)
    letterStep: 0.095, // seconds between letter pops
    showCards: true, // set false for standalone ransom title card
    cardsAt: 1.40, // when the 4 vertical preview cards pop in
    clickAt: 3.12, // when the cursor clicks pickIndex card
    zoomStart: 3.30, // when picked card zooms to fill the frame
    zoomEnd: 3.78,
    pickIndex: 3, // 0..3
    cardLabels: ["DINER", "ARCADE", "ROOFTOP", "HALL"],
    duration: 3.833,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const isPortrait = height > width;
  const unit = Math.min(width, height);
  const t = Math.max(0, time);

  // Build deterministic varied ransom-cutout palette derived from CONFIG.accent
  const blockThemes = [
    { bg: C.accent, fg: "#FFFFFF", font: "Archivo Black", weight: 400, italic: false },
    { bg: `color-mix(in srgb, ${C.accent} 18%, #F4C430)`, fg: "#18181B", font: "Playfair Display", weight: 900, italic: false },
    { bg: `color-mix(in srgb, ${C.accent} 22%, #1D4ED8)`, fg: "#FFFFFF", font: "Oswald", weight: 700, italic: false },
    { bg: "#F4F1EA", fg: "#161618", font: "Playfair Display", weight: 900, italic: false },
    { bg: `color-mix(in srgb, ${C.accent} 42%, #4C1D95)`, fg: "#F8FAFC", font: "Fredoka", weight: 700, italic: false },
    { bg: "#18181B", fg: "#FFFFFF", font: "Rubik", weight: 900, italic: false },
    { bg: `color-mix(in srgb, ${C.accent} 24%, #0F766E)`, fg: "#FFFFFF", font: "Oswald", weight: 700, italic: false },
    { bg: "#EDE8DC", fg: C.accent, font: "Archivo Black", weight: 400, italic: false },
  ];

  // Auto-size letters to fit longest line cleanly at 16:9 and 9:16
  const cleanLines = (C.lines || []).filter(Boolean);
  let longest = 1;
  for (let i = 0; i < cleanLines.length; i++) {
    longest = Math.max(longest, cleanLines[i].length);
  }
  const maxRowW = width * (isPortrait ? 0.88 : 0.78);
  const baseTile = Math.round(unit * (isPortrait ? 0.145 : 0.165));
  const tileSize = Math.max(30, Math.min(baseTile, Math.floor(maxRowW / Math.max(3, longest * 0.92))));

  // Elastic back-out helper
  const backOut = (p) => {
    const x = Math.max(0, Math.min(1, p));
    const c1 = 1.95;
    const c3 = c1 + 1;
    return 1 + c3 * Math.pow(x - 1, 3) + c1 * Math.pow(x - 1, 2);
  };
  const easeInOutExpo = (p) => {
    const x = Math.max(0, Math.min(1, p));
    return x === 0 ? 0 : x === 1 ? 1 : x < 0.5 ? Math.pow(2, 20 * x - 10) / 2 : (2 - Math.pow(2, -20 * x + 10)) / 2;
  };

  // Card strip geometry
  const cardCount = 4;
  const cardW = Math.round(isPortrait ? width * 0.21 : width * 0.125);
  const cardH = Math.round(cardW * 1.44);
  const cardGap = Math.round(cardW * 0.14);
  const stripW = cardCount * cardW + (cardCount - 1) * cardGap;
  const stripLeft = (width - stripW) / 2;
  const stripTop = isPortrait ? height * 0.56 : height * 0.52;

  const cardAssets = [assets.card1, assets.card2, assets.card3, assets.card4];
  const cardFallbackBgs = [
    `linear-gradient(160deg, #1b1716, ${C.accent})`,
    `linear-gradient(160deg, #161420, color-mix(in srgb, ${C.accent} 65%, #f5f5f5))`,
    `linear-gradient(160deg, #111622, color-mix(in srgb, ${C.accent} 48%, #2563eb))`,
    `linear-gradient(160deg, #211a12, color-mix(in srgb, ${C.accent} 42%, #e5c384))`,
  ];

  // Zoom progress (only when showCards is true)
  const inZoom = C.showCards && t >= C.zoomStart && t <= C.zoomEnd + 0.05;

  const renderFrame = (st) => {
    const zP = C.showCards
      ? easeInOutExpo((st - C.zoomStart) / Math.max(0.15, C.zoomEnd - C.zoomStart))
      : 0;
    const titleFade = C.showCards ? 1 - Math.min(1, Math.max(0, (st - (C.clickAt - 0.15)) / 0.45)) : 1;
    // Slight upward lift of title when cards appear
    const cardsUpP = C.showCards ? Math.min(1, Math.max(0, (st - C.cardsAt) / 0.35)) : 0;
    const cardsEase = 1 - Math.pow(1 - cardsUpP, 3);
    const titleCenterY = C.showCards
      ? (isPortrait ? height * 0.42 - height * 0.08 * cardsEase : height * 0.44 - height * 0.14 * cardsEase)
      : height * 0.50;

    // Cursor glide across cards 0 -> pickIndex
    const cursorShow = C.showCards && st >= C.cardsAt + 0.38 && zP < 0.25;
    const cursorTravel = Math.min(1, Math.max(0, (st - (C.cardsAt + 0.42)) / Math.max(0.25, C.clickAt - (C.cardsAt + 0.55))));
    const cEase = 1 - Math.pow(1 - cursorTravel, 2.2);
    const startCardCx = stripLeft + cardW * 0.5;
    const targetCardCx = stripLeft + C.pickIndex * (cardW + cardGap) + cardW * 0.52;
    const curX = startCardCx + (targetCardCx - startCardCx) * cEase;
    const curY = stripTop + cardH * 0.62 + Math.sin(cursorTravel * Math.PI * 3) * cardH * 0.06;
    const clickDip = st >= C.clickAt && st <= C.clickAt + 0.16
      ? 1 - 0.18 * Math.sin(((st - C.clickAt) / 0.16) * Math.PI)
      : 1;

    // Build flat letter index counter
    let letterCounter = 0;

    return (
      <div
        style={{
          ...A,
          inset: 0,
          width,
          height,
          overflow: "hidden",
          background: `radial-gradient(ellipse at 50% 45%, ${C.bg} 0%, color-mix(in srgb, ${C.bg} 94%, #d6d3cd) 100%)`,
        }}
      >
        {/* Ransom Title Block */}
        <div
          style={{
            ...A,
            left: 0,
            right: 0,
            top: titleCenterY,
            transform: "translateY(-50%)",
            display: "flex",
            flexDirection: "column",
            alignItems: "center",
            gap: Math.round(tileSize * 0.12),
            opacity: titleFade,
            zIndex: 10,
          }}
        >
          {cleanLines.map((line, li) => (
            <div
              key={`rl-${li}`}
              style={{
                display: "flex",
                justifyContent: "center",
                alignItems: "center",
                gap: Math.round(tileSize * 0.06),
              }}
            >
              {line.split("").map((ch, ci) => {
                const idx = letterCounter++;
                if (ch === " ") {
                  return <span key={`rsp-${li}-${ci}`} style={{ width: tileSize * 0.36, display: "inline-block" }} />;
                }
                const appearAt = C.startAt + idx * C.letterStep;
                const localP = (st - appearAt) / 0.22;
                if (localP <= 0) {
                  return <span key={`rhide-${li}-${ci}`} style={{ width: tileSize * 0.84, height: tileSize, display: "inline-block" }} />;
                }
                const popScale = backOut(localP);
                const theme = blockThemes[(idx * 3 + li * 2) % blockThemes.length];
                const rot = (((idx * 7 + li * 5) % 15) - 7) * 1.35;
                const jitterY = (((idx * 11 + li * 3) % 7) - 3) * (tileSize * 0.025);
                const padX = Math.round(tileSize * (0.14 + ((idx * 5) % 3) * 0.04));
                const padY = Math.round(tileSize * (0.06 + ((idx * 3) % 3) * 0.03));

                return (
                  <div
                    key={`rlet-${li}-${ci}`}
                    style={{
                      display: "inline-flex",
                      alignItems: "center",
                      justifyContent: "center",
                      minWidth: Math.round(tileSize * 0.72),
                      height: Math.round(tileSize * (0.94 + ((idx * 3) % 3) * 0.06)),
                      padding: `${padY}px ${padX}px`,
                      boxSizing: "border-box",
                      background: theme.bg,
                      color: theme.fg,
                      fontFamily: `"${theme.font}", Inter, sans-serif`,
                      fontWeight: theme.weight,
                      fontStyle: theme.italic ? "italic" : "normal",
                      fontSize: Math.round(tileSize * 0.72),
                      lineHeight: 0.9,
                      borderRadius: 2,
                      boxShadow: "0 6px 14px rgba(0,0,0,0.18), 0 1px 2px rgba(0,0,0,0.12)",
                      transform: `translateY(${jitterY}px) rotate(${rot}deg) scale(${popScale})`,
                    }}
                  >
                    {ch}
                  </div>
                );
              })}
            </div>
          ))}
        </div>

        {/* Optional 4-Card Performer Stage Picker */}
        {C.showCards && st >= C.cardsAt ? (
          <>
            {[0, 1, 2, 3].map((ci) => {
              const isPicked = ci === C.pickIndex;
              const cAt = C.cardsAt + ci * 0.11;
              const cPop = (st - cAt) / 0.28;
              if (cPop <= 0) return null;
              const rise = backOut(cPop);

              // Hover bump as cursor passes over card
              const hoverCenter = C.cardsAt + 0.42 + (ci / Math.max(1, C.pickIndex)) * (C.clickAt - (C.cardsAt + 0.55));
              const hoverDist = Math.abs(st - hoverCenter);
              const hoverLift = !isPicked && hoverDist < 0.22 ? (1 - hoverDist / 0.22) * 14 : 0;

              const baseLeft = stripLeft + ci * (cardW + cardGap);
              const baseTop = stripTop + (1 - Math.min(1, rise)) * (height * 0.18) - hoverLift;

              // If picked, interpolate smoothly from card rect to full-frame rect!
              const x = isPicked ? baseLeft + (0 - baseLeft) * zP : baseLeft;
              const y = isPicked ? baseTop + (0 - baseTop) * zP : baseTop;
              const w = isPicked ? cardW + (width - cardW) * zP : cardW;
              const h = isPicked ? cardH + (height - cardH) * zP : cardH;
              const rad = isPicked ? Math.round(14 * (1 - zP)) : 14;
              const othersOpacity = isPicked ? 1 : Math.max(0, 1 - zP * 2.4);
              const cardScale = isPicked ? (zP > 0 ? 1 : clickDip) : 1;
              const asset = cardAssets[ci];

              return (
                <div
                  key={`card-${ci}`}
                  style={{
                    ...A,
                    left: x,
                    top: y,
                    width: w,
                    height: h,
                    borderRadius: rad,
                    overflow: "hidden",
                    background: cardFallbackBgs[ci],
                    boxShadow: isPicked && zP > 0.6
                      ? "none"
                      : "0 14px 32px rgba(0,0,0,0.22), 0 0 0 2px rgba(0,0,0,0.06)",
                    opacity: othersOpacity,
                    transform: `scale(${cardScale})`,
                    zIndex: isPicked ? 30 : 20,
                  }}
                >
                  {asset ? (
                    <img
                      src={asset.url}
                      style={{
                        width: "100%",
                        height: "100%",
                        objectFit: "cover",
                        objectPosition: "50% 28%",
                      }}
                    />
                  ) : (() => {
                    const cardLabel = C.cardLabels[ci] || `0${ci + 1}`;
                    const cardLabelFs = Math.max(
                      10,
                      Math.min(Math.round(w * 0.2), Math.floor((w * 0.86) / Math.max(2, cardLabel.length * 0.56))),
                    );
                    return (
                      <div
                        style={{
                          width: "100%",
                          height: "100%",
                          display: "flex",
                          alignItems: "flex-end",
                          justifyContent: "center",
                          paddingBottom: Math.round(h * 0.1),
                          color: "#FFFFFF",
                          fontFamily: `"Oswald", Inter, sans-serif`,
                          fontWeight: 700,
                          fontSize: cardLabelFs,
                          letterSpacing: "0.06em",
                          whiteSpace: "nowrap",
                        }}
                      >
                        {cardLabel}
                      </div>
                    );
                  })()}
                </div>
              );
            })}

            {/* Crisp vector pointer cursor */}
            {cursorShow ? (
              <svg
                width={Math.round(unit * 0.055)}
                height={Math.round(unit * 0.055)}
                viewBox="0 0 32 32"
                style={{
                  ...A,
                  left: curX - unit * 0.015,
                  top: curY - unit * 0.01,
                  zIndex: 40,
                  opacity: Math.max(0, 1 - zP * 5),
                  transform: `scale(${clickDip})`,
                  filter: "drop-shadow(0 4px 8px rgba(0,0,0,0.32))",
                }}
              >
                <path
                  d="M8 4 L8 25 L13.5 19.8 L17.4 27.5 L20.8 25.8 L17 18.2 L24.5 18.2 Z"
                  fill="#FFFFFF"
                  stroke="#18181B"
                  style={{ strokeWidth: 2.2, strokeLinejoin: "round" }}
                />
              </svg>
            ) : null}
          </>
        ) : null}
      </div>
    );
  };

  return (
    <div style={{ ...A, inset: 0, width, height, overflow: "hidden", background: C.bg }}>
      <MotionBlur time={t} fps={fps} shutter={inZoom ? 180 : 0} samples={inZoom ? 22 : 1} render={renderFrame} />
    </div>
  );
}
