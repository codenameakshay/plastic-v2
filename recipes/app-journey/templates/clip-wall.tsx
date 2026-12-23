// size: 1920x1080 (adapts to 1080x1920)
// App journey: one square clip card on pure white grows thin architectural grid lines, pops into a living wall of
// unique clips (no clip repeated, >=8 moving videos) with macOS traffic-light dots, then a blue navigation map pin
// with a directional arrow flies over the wall, lands as the "o" in "point" (filling half the frame width, pin as
// big as the letter o), pushes into the neighbouring viewpoint clip, and whip-pans onto "point".
// Pair with templates/lens-warp.glsl on top (20-23s).
// Edit CONFIG only. Times are seconds from the start of THIS clip.
// Assets (optional): centerClip, viewpointClip, clip1..clip12 (every slot unique; bind >=8 as looping videos).
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, width, height, assets }) {
  const CONFIG = {
    bg: "#ffffff",
    gridLine: "#cbcbcb",
    darkTile: "#1d1d1d",
    accent: "#0472fb",
    recLabel: "Rec",
    placePrefix: "HARBOUR",
    oWordBefore: "p",
    oWordAfter: "int",
    // Key timings (clip runs ~8.43s, global 14.73s - 23.17s)
    linesStart: 0.35,
    linesEnd: 1.65,
    wallStart: 1.72,
    wallStep: 0.14,
    pinLaunchAt: 3.42,
    pinLandAt: 5.72,
    wordRevealAt: 6.10,
    viewpointPushStart: 6.82,
    viewpointPushEnd: 7.45,
    whipRightStart: 8.12,
    whipRightEnd: 8.43,
    blurSamples: 6,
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
  const easeOutBack = (x) => {
    const t = clamp(x, 0, 1);
    const c1 = 1.6;
    const c3 = c1 + 1;
    return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2);
  };

  const portrait = height > width;
  const W = portrait ? 1080 : 1920;
  const H = portrait ? 1920 : 1080;
  const fitScale = Math.min(width / W, height / H);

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
  const ribbonColor = mixHex(C.accent, "#ffffff", 0.315);

  // 7-col x 3-row architectural wall grid (cols 0..6, rows 0..2)
  // Center starting tile: (col=2, row=1); Hero viewpoint: (col=4, row=1); Hero "point" dark tile: (col=5, row=1)
  const cellW = portrait ? 340 : 384;
  const cellH = portrait ? 340 : 360;
  const gridOriginX = W / 2 - 2.5 * cellW;
  const gridOriginY = H / 2 - 1.5 * cellH;
  const cellRect = (col, row) => ({
    x: gridOriginX + col * cellW,
    y: gridOriginY + row * cellH,
    w: cellW,
    h: cellH,
  });

  // 14 unique tiles — NO clip or photo ever repeats!
  // centerClip, viewpointClip, and clip1..clip8 are 10 distinct moving video clips; clip9..clip12 are distinct photos.
  // Empty white cells ([2,0], [3,1], [4,0], [6,1], [6,2]) let the architectural grid breathe like the reference.
  const tiles = [
    [2, 1, "centerClip", -1, true, true],
    [3, 0, "clip1", 0, false, false],
    [1, 1, "clip2", 1, false, false],
    [4, 2, "clip3", 2, false, true],
    [1, 0, "clip4", 3, false, false],
    [2, 2, "clip5", 4, false, false],
    [4, 1, "viewpointClip", 5, true, true],
    [0, 1, "clip6", 6, false, false],
    [5, 0, "clip7", 7, true, false],
    [5, 2, "clip8", 8, false, true],
    [0, 2, "clip9", 9, false, false],
    [0, 0, "clip10", 10, false, false],
    [3, 2, "clip11", 11, false, true],
    [6, 0, "clip12", 12, false, false],
  ];

  // Accent pin flight path from bottom of col=2 -> arcs up & right -> lands in (col=5, row=1) as the "o"
  const targetCell = cellRect(5, 1);
  const vpCell = cellRect(4, 1);

  // Word & pin proportions scale cleanly for any word length (3-14+ letters) while staying exact for 5-letter "point"
  const beforeLen = C.oWordBefore.length;
  const afterLen = C.oWordAfter.length;
  const totalWordChars = beforeLen + 1 + afterLen;
  const wordSizeFactor = Math.min(1, 5 / Math.max(3, totalWordChars));
  const wordFontSize = Math.round((portrait ? 112 : 126) * wordSizeFactor);
  const pinDInWord = Math.round((portrait ? 62 : 70) * wordSizeFactor);
  const tileRibbonH = portrait ? 74 : 82;
  const pinFrac =
    beforeLen === 1 && afterLen === 3
      ? 0.425
      : clamp(0.5 + ((beforeLen - afterLen) * 0.22 * wordFontSize * 0.54) / targetCell.w, 0.24, 0.76);
  const pinTargetX = targetCell.x + targetCell.w * pinFrac;
  const pinTargetY = targetCell.y + targetCell.h * 0.54;
  const prefixFontSize = Math.min(portrait ? 17 : 19, Math.round((targetCell.w * 0.72) / Math.max(7, C.placePrefix.length * 0.78)));
  const prefixLeft =
    beforeLen === 1 && afterLen === 3 && C.placePrefix.length <= 8
      ? targetCell.w * 0.19
      : Math.max(targetCell.w * 0.08, targetCell.w * pinFrac - (beforeLen * wordFontSize * 0.52 + pinDInWord * 0.5));

  const pinWaypoints = [
    { t: C.pinLaunchAt, x: gridOriginX + 2.5 * cellW, y: gridOriginY + 3.45 * cellH },
    { t: C.pinLaunchAt + 0.50, x: gridOriginX + 2.75 * cellW, y: gridOriginY + 1.55 * cellH },
    { t: C.pinLaunchAt + 1.05, x: gridOriginX + 3.45 * cellW, y: gridOriginY + 0.95 * cellH },
    { t: C.pinLaunchAt + 1.65, x: gridOriginX + 4.35 * cellW, y: gridOriginY + 0.85 * cellH },
    { t: C.pinLandAt, x: pinTargetX, y: pinTargetY },
  ];

  const evalPinPos = (t) => {
    if (t <= pinWaypoints[0].t) return { x: pinWaypoints[0].x, y: pinWaypoints[0].y };
    if (t >= pinWaypoints[pinWaypoints.length - 1].t) {
      const last = pinWaypoints[pinWaypoints.length - 1];
      return { x: last.x, y: last.y };
    }
    for (let i = 1; i < pinWaypoints.length; i++) {
      if (t <= pinWaypoints[i].t) {
        const a = pinWaypoints[i - 1];
        const b = pinWaypoints[i];
        const u = easeInOutCubic((t - a.t) / (b.t - a.t));
        const arc = Math.sin(u * Math.PI) * -45;
        return {
          x: a.x + (b.x - a.x) * u,
          y: a.y + (b.y - a.y) * u + arc,
        };
      }
    }
    return pinWaypoints[pinWaypoints.length - 1];
  };

  const renderFrame = (t) => {
    const lineP = easeOutCubic((t - C.linesStart) / (C.linesEnd - C.linesStart));

    // Camera tracking calibrated for templates/lens-warp.glsl ramping in at global 20-23s (local 5.27-8.27s):
    // At 21.5s (local 6.77s), lens strength ~0.40 (~1.20x center zoom) -> camScale 1.24 => 1.49x effective (viewpoint + point pair)
    // At 22.3s (local 7.57s), lens strength ~1.15 (~1.57x center zoom) -> camScale 1.72 => 2.70x effective (curved viewpoint closeup)
    // At 23.17s (local 8.43s), lens strength ~1.05 (~1.52x center zoom) -> camScale 1.88 => 2.86x effective (point fills ~48% width!)
    const centerStartX = gridOriginX + 2.5 * cellW;
    const centerStartY = gridOriginY + 1.5 * cellH;
    const heroPairX = gridOriginX + 4.86 * cellW;
    const heroPairY = gridOriginY + 1.5 * cellH;
    const vpFocusX = vpCell.x + vpCell.w * 0.56;
    const vpFocusY = vpCell.y + vpCell.h * 0.50;
    const pointFocusX = pinTargetX;
    const pointFocusY = pinTargetY;

    const panToPair = easeInOutCubic((t - 4.15) / 1.45);
    const pushVP = easeOutExpo((t - C.viewpointPushStart) / (C.viewpointPushEnd - C.viewpointPushStart));
    const whipToPoint = easeInOutCubic((t - C.whipRightStart) / (C.whipRightEnd - C.whipRightStart));

    let camX = centerStartX + (heroPairX - centerStartX) * panToPair;
    let camY = centerStartY + (heroPairY - centerStartY) * panToPair;
    let camScale = (portrait ? 0.92 : 1.0) + panToPair * (portrait ? 0.24 : 0.24);

    camX = camX + (vpFocusX - camX) * pushVP;
    camY = camY + (vpFocusY - camY) * pushVP;
    camScale = camScale + ((portrait ? 1.55 : 1.72) - camScale) * pushVP;

    camX = camX + (pointFocusX - camX) * whipToPoint;
    camY = camY + (pointFocusY - camY) * whipToPoint;
    camScale = camScale + ((portrait ? 2.02 : 2.26) - camScale) * whipToPoint;

    if (t > 5.6 && t < C.viewpointPushStart) {
      camScale += ((t - 5.6) / 1.2) * 0.04;
    } else if (t > C.viewpointPushEnd && t < C.whipRightStart) {
      camScale += ((t - C.viewpointPushEnd) / 0.6) * 0.04;
    }

    const pinVisible = t >= C.pinLaunchAt;
    const wordP = easeOutCubic((t - C.wordRevealAt) / 0.45);
    // Blue ribbon enters cleanly behind "point" as viewpoint pushes in and whip-pans right
    const ribbonIn = easeOutCubic((t - (C.viewpointPushStart + 0.35)) / 0.95);
    const darkTileP = easeOutCubic((t - 4.75) / 0.35);

    // Cinema letterbox bars entering at end of whip-pan (sized to match route-ribbon.tsx under lens-warp)
    const letterboxH = whipToPoint * (H * 0.245);

    const getAsset = (key) => assets && assets[key];

    return (
      <div
        style={{
          ...A,
          left: 0,
          top: 0,
          width: W,
          height: H,
          background: C.bg,
          overflow: "hidden",
          fontFamily: "Plus Jakarta Sans, Inter, sans-serif",
        }}
      >
        {/* World camera container */}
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
          {/* Thin architectural grid lines drawing outward */}
          {lineP > 0.005 ? (
            <svg
              width={cellW * 8}
              height={cellH * 4}
              style={{
                ...A,
                left: gridOriginX - cellW * 0.5,
                top: gridOriginY - cellH * 0.5,
                overflow: "visible",
              }}
            >
              {[0, 1, 2, 3].map((r) => {
                const stagger = clamp((lineP - r * 0.06) / 0.72, 0, 1);
                const y = (r + 0.5) * cellH;
                const fullW = cellW * 7.5;
                const curLen = fullW * easeOutCubic(stagger);
                return (
                  <line
                    key={`hl-${r}`}
                    x1={cellW * 3 - curLen * 0.42}
                    y1={y}
                    x2={cellW * 3 + curLen * 0.58}
                    y2={y}
                    stroke={C.gridLine}
                    strokeWidth={1.6}
                  />
                );
              })}
              {[0, 1, 2, 3, 4, 5, 6, 7].map((c) => {
                const dist = Math.abs(c - 2.5);
                const stagger = clamp((lineP - dist * 0.07) / 0.68, 0, 1);
                const x = (c + 0.5) * cellW;
                const fullH = cellH * 3.8;
                const curLen = fullH * easeOutCubic(stagger);
                return (
                  <line
                    key={`vl-${c}`}
                    x1={x}
                    y1={cellH * 2 - curLen / 2}
                    x2={x}
                    y2={cellH * 2 + curLen / 2}
                    stroke={C.gridLine}
                    strokeWidth={1.6}
                  />
                );
              })}
            </svg>
          ) : null}

          {/* Wall of unique clip tiles */}
          {tiles.map(([col, row, assetKey, order, hasDots, hasRec], idx) => {
            const popStart = order < 0 ? -1 : C.wallStart + order * C.wallStep;
            const popP = order < 0 ? 1 : easeOutBack((t - popStart) / 0.24);
            const fadeP = order < 0 ? 1 : clamp((t - popStart) / 0.14, 0, 1);
            if (fadeP <= 0.005) return null;

            const r = cellRect(col, row);
            const media = getAsset(assetKey);
            const isVP = assetKey === "viewpointClip";

            return (
              <div
                key={`tile-${idx}`}
                style={{
                  ...A,
                  left: r.x + 2,
                  top: r.y + 2,
                  width: r.w - 4,
                  height: r.h - 4,
                  overflow: "hidden",
                  opacity: fadeP,
                  transform: `scale(${0.86 + 0.14 * popP})`,
                  borderRadius: isVP && pushVP > 0.1 ? 8 : 2,
                  background: `hsl(${200 + (idx * 17) % 60}, 28%, 22%)`,
                }}
              >
                {media ? (
                  <img
                    src={media.url}
                    style={{
                      width: "100%",
                      height: "100%",
                      objectFit: "cover",
                      filter: isVP ? "contrast(1.06) saturate(1.1)" : "contrast(1.03)",
                    }}
                  />
                ) : (
                  <div
                    style={{
                      width: "100%",
                      height: "100%",
                      background: `linear-gradient(135deg, hsl(${195 + idx * 14}, 52%, 44%), hsl(${215 + idx * 14}, 45%, 24%))`,
                    }}
                  />
                )}

                {hasDots ? (
                  <div
                    style={{
                      ...A,
                      left: 14,
                      bottom: 12,
                      display: "flex",
                      gap: 6,
                      zIndex: 4,
                    }}
                  >
                    <div style={{ width: 9, height: 9, borderRadius: "50%", background: "#ff5f57" }} />
                    <div style={{ width: 9, height: 9, borderRadius: "50%", background: "#febc2e" }} />
                    <div style={{ width: 9, height: 9, borderRadius: "50%", background: "#28c840" }} />
                  </div>
                ) : null}

                {hasRec ? (
                  <div
                    style={{
                      ...A,
                      right: 12,
                      top: 10,
                      background: "rgba(18,18,18,0.68)",
                      color: "#f4f4f4",
                      fontSize: 11,
                      fontWeight: 600,
                      padding: "3px 8px",
                      borderRadius: 4,
                      display: "flex",
                      alignItems: "center",
                      gap: 5,
                    }}
                  >
                    <div style={{ width: 6, height: 6, borderRadius: "50%", background: "#ff3b30" }} />
                    <span>{C.recLabel}</span>
                  </div>
                ) : null}
              </div>
            );
          })}

          {/* Hero Dark Tile (col=5, row=1) where blue pin lands as the "o" in "point" */}
          {darkTileP > 0.005 ? (
            <div
              style={{
                ...A,
                left: targetCell.x + 2,
                top: targetCell.y + 2,
                width: targetCell.w - 4,
                height: targetCell.h - 4,
                background: C.darkTile,
                opacity: darkTileP,
                overflow: "hidden",
              }}
            >
              {/* Horizontal blue route ribbon enters cleanly across "point" */}
              {ribbonIn > 0.005 ? (
                <div
                  style={{
                    ...A,
                    left: 0,
                    top: "54%",
                    width: `${ribbonIn * 100}%`,
                    height: tileRibbonH,
                    transform: "translateY(-50%)",
                    background: ribbonColor,
                  }}
                />
              ) : null}

              {/* "HARBOUR" prefix + bold "p [pin=o] int" sized so "point" fills ~half the frame width */}
              {wordP > 0.005 ? (
                <div
                  style={{
                    ...A,
                    left: 0,
                    top: 0,
                    width: "100%",
                    height: "100%",
                    opacity: wordP,
                  }}
                >
                  <div
                    style={{
                      ...A,
                      left: prefixLeft,
                      top: targetCell.h * 0.315,
                      fontSize: prefixFontSize,
                      fontWeight: 700,
                      letterSpacing: 1.6,
                      color: "#8f8f8f",
                      transform: `translateY(${(1 - wordP) * 10}px)`,
                      whiteSpace: "nowrap",
                    }}
                  >
                    {C.placePrefix}
                  </div>
                  <div
                    style={{
                      ...A,
                      left: targetCell.w * pinFrac,
                      top: targetCell.h * 0.54,
                      fontSize: wordFontSize,
                      fontWeight: 800,
                      color: "#ffffff",
                      letterSpacing: -3.8 * wordSizeFactor,
                      lineHeight: 1,
                      whiteSpace: "nowrap",
                    }}
                  >
                    <span
                      style={{
                        ...A,
                        right: pinDInWord * 0.5 + 7 * wordSizeFactor,
                        top: 0,
                        transform: `translateY(-55%) translateX(${(1 - wordP) * -18}px)`,
                      }}
                    >
                      {C.oWordBefore}
                    </span>
                    <span
                      style={{
                        ...A,
                        left: pinDInWord * 0.5 + 7 * wordSizeFactor,
                        top: 0,
                        transform: `translateY(-55%) translateX(${(1 - wordP) * 18}px)`,
                      }}
                    >
                      {C.oWordAfter}
                    </span>
                  </div>
                </div>
              ) : null}
            </div>
          ) : null}

          {/* Blue Navigation Map Pin with blue-and-white directional pointer (exact o-size on landing!) */}
          {pinVisible ? (
            <div style={{ ...A, left: 0, top: 0, width: W, height: H, pointerEvents: "none", zIndex: 20 }}>
              <MotionBlur
                time={t}
                shutter={t >= C.pinLaunchAt && t <= C.pinLandAt + 0.05 ? 180 : 0}
                samples={6}
                render={(pt) => {
                  const pNow = evalPinPos(pt);
                  const pPrev = evalPinPos(pt - 0.04);
                  const pdx = pNow.x - pPrev.x;
                  const pdy = pNow.y - pPrev.y;
                  const pSpd = Math.hypot(pdx, pdy);
                  const pSettle = easeOutCubic((pt - C.pinLandAt) / 0.35);
                  const pAng = (pSpd > 0.5 ? (Math.atan2(pdy, pdx) * 180) / Math.PI : 0) * (1 - pSettle);
                  const pBounce =
                    pt >= C.pinLandAt
                      ? 1 + Math.sin(clamp((pt - C.pinLandAt) / 0.28, 0, 1) * Math.PI) * 0.12
                      : 1;
                  const flightScale = (1.12 - 0.12 * pSettle) * pBounce;
                  const r = pinDInWord / 2;
                  return (
                    <div
                      style={{
                        ...A,
                        left: pNow.x,
                        top: pNow.y,
                        width: pinDInWord,
                        height: pinDInWord,
                        transform: `translate(-50%, -50%) rotate(${pAng}deg) scale(${flightScale})`,
                      }}
                    >
                      <svg
                        width={pinDInWord * 1.48}
                        height={pinDInWord * 1.2}
                        viewBox="-10 -10 148 120"
                        style={{
                          ...A,
                          left: -pinDInWord * 0.1,
                          top: -pinDInWord * 0.1,
                          overflow: "visible",
                        }}
                      >
                        {/* Directional arrow: crisp accent chevron with white inner triangle */}
                        <polygon points="94,28 124,50 94,72" fill={C.accent} stroke={C.accent} strokeWidth={6} strokeLinejoin="round" />
                        <polygon points="101,41 113,50 101,59" fill="#ffffff" />
                        {/* Pin circle: thick white ring around vivid accent core */}
                        <circle cx={50} cy={50} r={43} fill={C.accent} stroke="#ffffff" strokeWidth={11} />
                      </svg>
                    </div>
                  );
                }}
              />
            </div>
          ) : null}
        </div>

        {/* Cinema letterbox bars sliding in at whip-pan to hand off into route-ribbon.tsx */}
        {letterboxH > 1 ? (
          <>
            <div style={{ ...A, left: 0, top: 0, width: W, height: letterboxH, background: "#000000" }} />
            <div style={{ ...A, left: 0, bottom: 0, width: W, height: letterboxH, background: "#000000" }} />
          </>
        ) : null}
      </div>
    );
  };

  // Full-frame MotionBlur ONLY during the crisp whip-pan right
  const fastMove = time >= C.whipRightStart - 0.04;

  return (
    <div style={{ ...A, left: 0, top: 0, width, height, background: C.bg, overflow: "hidden" }}>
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
