// size: 1920x1080 (adapts to 1080x1920)
// App journey: dark "Most Visited places" sidebar slides over the calendar photo, whip-pans to reveal
// a big coastal preview, swaps as the highlight moves to the hero Place Card (Saved, Directions, Things to do),
// centers the card (~25% larger hero framing), cuts to daylight travel friends talking clip inside,
// sweeps a yellow marker highlight on the place name, and shrinks into a single square tile.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
// Assets (optional): dayPhoto, thumb0, thumb1 (hero photo), thumb2 (big preview), thumb3, avatar, talkingClip.
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, width, height, assets }) {
  const CONFIG = {
    paperBg: "#f3f3f3",
    darkBg: "#1d1d1d",
    darkHighlight: "#363636",
    accent: "#f5e358",
    sidebarTitle: "Most Visited places",
    saveLabel: "Save",
    savedLabel: "Saved",
    directionsLabel: "Directions",
    thingsToDoLabel: "Things to do",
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
    ],
    targetCol: 4,
    places: [
      { name: "Cala Verde, View Deck", dist: "31.4 km", asset: "thumb0" },
      { name: "Lighthouse Ridge", dist: "42.4 km", asset: "thumb1" },
      { name: "Harbour Point", dist: "61.3 km", asset: "thumb2" },
      { name: "Cedar Cove", dist: "37.9 km", asset: "thumb3" },
    ],
    previewIndex: 2, // initially highlighted row (big coastal preview)
    heroIndex: 1, // destination row highlighted second (full place card)
    heroTitle: "Lighthouse Ridge",
    heroSubtitle: "Coastal Cliff Road, Bay District",
    heroDist: "42.4 km",
    // Key timings (seconds from start of clip; clip runs ~9.87s, global 4.87s - 14.73s)
    sidebarInStart: 0.0,
    sidebarInEnd: 0.62,
    whipStart: 1.55,
    whipEnd: 2.15,
    swapStart: 2.92,
    swapEnd: 3.30,
    sidebarOutStart: 3.82,
    sidebarOutEnd: 4.28,
    talkingCutAt: 4.98,
    markerStart: 7.88,
    markerEnd: 8.42,
    shrinkStart: 9.52,
    shrinkEnd: 9.87,
    blurSamples: 8,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const clamp = (x, a, b) => Math.max(a, Math.min(b, x));
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x, 0, 1), 3);
  const easeInCubic = (x) => Math.pow(clamp(x, 0, 1), 3);
  const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -10 * clamp(x, 0, 1)));
  const easeInOutCubic = (x) => {
    const t = clamp(x, 0, 1);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };
  const easeOutBack = (x) => {
    const t = clamp(x, 0, 1);
    const c1 = 1.35;
    const c3 = c1 + 1;
    return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2);
  };

  const portrait = height > width;
  const W = portrait ? 1080 : 1920;
  const H = portrait ? 1920 : 1080;
  const fitScale = Math.min(width / W, height / H);

  const getImg = (key) => assets && assets[key];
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
  const bookmarkAccent = mixHex(C.accent, "#000000", 0.04);
  const avatarFrameAccent = mixHex(C.accent, "#000000", 0.06);

  // Exact calendar geometry matching calendar-lens.tsx end frame
  const cellW = portrait ? 245 : 300;
  const cellH = portrait ? 235 : 272;
  const gridLeft = portrait ? 60 : 620;
  const gridTop = portrait ? 540 : 340;
  const colCenter = (c) => gridLeft + (c + 0.5) * cellW;
  const rowCenter = (r) => gridTop + (r + 0.5) * cellH;
  const calCamScale = portrait ? 1.00 : 1.06;
  const calCamX = colCenter(C.targetCol);
  const calCamY = rowCenter(0) + (portrait ? 38 : 26);

  const calWeekdays = C.weekdays;
  const calRows = C.rows;

  const renderFrame = (t) => {
    // 1. Sidebar slides in from right over calendar (0.0 -> 0.62s)
    const sbIn = easeOutExpo((t - C.sidebarInStart) / (C.sidebarInEnd - C.sidebarInStart));
    // 2. Whip-pan moves whole workspace left so sidebar goes right->left and right pane reveals preview (1.55 -> 2.15s)
    const whipP = easeInOutCubic((t - C.whipStart) / (C.whipEnd - C.whipStart));
    // 3. Highlight moves from previewIndex (2) to heroIndex (1) and right pane swaps from preview to Place Card (2.92 -> 3.30s)
    const swapP = easeInOutCubic((t - C.swapStart) / (C.swapEnd - C.swapStart));
    // 4. Sidebar slides off left and Place Card glides to exact center (3.82 -> 4.28s)
    const sbOut = easeInOutCubic((t - C.sidebarOutStart) / (C.sidebarOutEnd - C.sidebarOutStart));

    // 5. Card hero push-in during talking clip (4.98 -> 7.88s) and bold punch-in on yellow marker (7.88 -> 8.42s)
    const pushSlow = easeInOutCubic(clamp((t - C.talkingCutAt) / 2.8, 0, 1));
    const markerP = easeOutCubic((t - C.markerStart) / (C.markerEnd - C.markerStart));
    const punchIn = easeOutBack((t - C.markerStart) / 0.50);
    const punchEaseBack = easeInOutCubic((t - (C.markerEnd + 0.35)) / 0.85);
    // 6. Shrink rapidly into center tile (9.52 -> 9.87s)
    const shrinkP = easeInCubic((t - C.shrinkStart) / (C.shrinkEnd - C.shrinkStart));

    // Layout geometry
    const sbW = portrait ? 460 : 720;
    const sbStartRight = W - sbW;
    let sbX = W + (sbStartRight - W) * sbIn;
    sbX = sbX + (0 - sbStartRight) * whipP;
    sbX = sbX + (-sbW - 80) * sbOut;

    // Calendar backdrop on left: starts pixel-matched to calendar-lens end, shifts gently left as sidebar enters
    const calX = -sbIn * (portrait ? 140 : 210) - whipP * (W * 0.85);
    const calVisible = whipP < 0.99;

    // Place Card ~25% larger in the frame than round 1 (1060x875 base, scaling up to ~1340px wide during talking + marker)
    const cardW = portrait ? 940 : 1060;
    const cardH = portrait ? 850 : 875;
    const rightPaneCenterX = sbW + (W - sbW) / 2;
    const finalCenterX = W / 2;
    const paneX =
      rightPaneCenterX +
      (1 - whipP) * (W * 0.82) +
      (finalCenterX - rightPaneCenterX) * sbOut;

    // Card sits slightly smaller beside sidebar (0.92), expands cleanly when centered (1.02),
    // pushes in boldly during talking clip (+0.16) and punches close on yellow marker (+0.20)
    const sideFit = portrait ? 0.58 + 0.42 * sbOut : 0.90 + 0.12 * sbOut;
    let cardScale = sideFit + pushSlow * 0.16 + punchIn * 0.20 - punchEaseBack * 0.06;
    if (shrinkP > 0) {
      cardScale = cardScale * (1 - shrinkP) + 0.36 * shrinkP;
    }
    const cardYOffset = -pushSlow * 18 - punchIn * 96 + punchEaseBack * 24;

    // Highlighted row Y in sidebar
    const rowStartTop = portrait ? 300 : 126;
    const rowH = portrait ? 240 : 220;
    const hlRow = 3 + (C.previewIndex - 3) * whipP + (C.heroIndex - C.previewIndex) * swapP;

    const dayPhoto = getImg("dayPhoto");
    const previewImg = getImg(C.places[C.previewIndex].asset);
    const heroPhoto = getImg(C.places[C.heroIndex].asset);
    const talkingClip = getImg("talkingClip");
    const avatar = getImg("avatar");
    const showTalking = t >= C.talkingCutAt;

    const mediaHeight = portrait ? 600 : 620;
    const uiFadeOnShrink = 1 - clamp(shrinkP * 1.8, 0, 1);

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
        {/* Continuity calendar backdrop on the left (flat geometry; top-track lens-warp.glsl bends it seamlessly!) */}
        {calVisible ? (
          <div
            style={{
              ...A,
              left: calX,
              top: 0,
              width: W,
              height: H,
              overflow: "hidden",
            }}
          >
            <div
              style={{
                ...A,
                left: 0,
                top: 0,
                width: W,
                height: H,
                transformOrigin: "0 0",
                transform: `translate(${W / 2}px, ${H / 2}px) scale(${calCamScale}) translate(${-calCamX}px, ${-calCamY}px)`,
              }}
            >
              <svg
                width={cellW * 10}
                height={cellH * 5}
                viewBox={`${gridLeft - cellW * 1.5} ${gridTop - cellH * 1.0} ${cellW * 10} ${cellH * 5}`}
                style={{ ...A, left: gridLeft - cellW * 1.5, top: gridTop - cellH * 1.0, overflow: "visible" }}
              >
                {[0, 1, 2, 3].map((r) => (
                  <line
                    key={`chl-${r}`}
                    x1={gridLeft - cellW * 1.5}
                    y1={gridTop + r * cellH}
                    x2={gridLeft + cellW * 8.5}
                    y2={gridTop + r * cellH}
                    stroke="#dcdcdc"
                    strokeWidth={2.0}
                  />
                ))}
                {[0, 1, 2, 3, 4, 5, 6, 7].map((c) => (
                  <line
                    key={`cvl-${c}`}
                    x1={gridLeft + c * cellW}
                    y1={gridTop - cellH * 0.7}
                    x2={gridLeft + c * cellW}
                    y2={gridTop + cellH * 3.8}
                    stroke="#dcdcdc"
                    strokeWidth={2.0}
                  />
                ))}
              </svg>

              {calWeekdays.map((wd, ci) => (
                <div
                  key={`cwd-${ci}`}
                  style={{
                    ...A,
                    left: colCenter(ci),
                    top: gridTop - 72,
                    transform: "translate(-50%, -50%)",
                    fontSize: 60,
                    fontWeight: 500,
                    color: ci === C.targetCol ? "#6e6e6e" : "#949494",
                  }}
                >
                  {wd}
                </div>
              ))}

              {calRows.map((row, ri) =>
                row.map((cell, ci) => {
                  if (ri === 0 && ci === C.targetCol) return null;
                  const fadePast = ri === 0 && ci < C.targetCol ? 0.22 : 1;
                  return (
                    <div
                      key={`cc-${ri}-${ci}`}
                      style={{
                        ...A,
                        left: colCenter(ci),
                        top: rowCenter(ri),
                        transform: "translate(-50%, -50%)",
                        display: "flex",
                        flexDirection: "column",
                        alignItems: "center",
                        justifyContent: "center",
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
                            color: "#1a1a1a",
                          }}
                        >
                          {cell.d}
                        </div>
                      ) : (
                        <div style={{ fontSize: 72, fontWeight: 500, color: "#1a1a1a", opacity: fadePast }}>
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

              {/* Chosen day square tilted photo matching calendar-lens end */}
              <div
                style={{
                  ...A,
                  left: colCenter(C.targetCol),
                  top: rowCenter(0),
                  width: portrait ? 256 : 292,
                  height: portrait ? 256 : 292,
                  transform: "translate(-50%, -50%) rotate(-1.4deg)",
                  borderRadius: 6,
                  overflow: "hidden",
                  boxShadow: "0 14px 32px rgba(0,0,0,0.28)",
                  background: "#2a2a2e",
                }}
              >
                {dayPhoto ? (
                  <img src={dayPhoto.url} style={{ width: "100%", height: "100%", objectFit: "cover" }} />
                ) : null}
              </div>
            </div>
          </div>
        ) : null}

        {/* Right Pane: Big Coastal Preview -> Swaps into Place Card */}
        {whipP > 0.02 ? (
          <div
            style={{
              ...A,
              left: paneX,
              top: H / 2 + cardYOffset,
              width: cardW,
              height: cardH,
              transform: `translate(-50%, -50%) scale(${cardScale})`,
            }}
          >
            {/* Big Preview Card */}
            {swapP < 0.99 ? (
              <div
                style={{
                  ...A,
                  left: 0,
                  top: -swapP * 110,
                  width: cardW,
                  height: cardH + 40,
                  borderRadius: 28,
                  overflow: "hidden",
                  opacity: 1 - swapP,
                  boxShadow: "0 22px 54px rgba(0,0,0,0.16)",
                  background: "#1c242b",
                }}
              >
                {previewImg ? (
                  <img
                    src={previewImg.url}
                    style={{
                      width: "100%",
                      height: "100%",
                      objectFit: "cover",
                      transform: `scale(${1.02 + clamp(t - C.whipEnd, 0, 1.2) * 0.04})`,
                    }}
                  />
                ) : (
                  <div
                    style={{
                      width: "100%",
                      height: "100%",
                      background: "linear-gradient(155deg, #0ea5e9 0%, #2dd4bf 55%, #15803d 100%)",
                    }}
                  />
                )}
                <div
                  style={{
                    ...A,
                    right: 28,
                    top: 28,
                    background: "rgba(22,22,22,0.78)",
                    color: "#f5f5f5",
                    borderRadius: 999,
                    padding: "12px 26px",
                    fontSize: 24,
                    fontWeight: 600,
                    display: "flex",
                    alignItems: "center",
                    gap: 10,
                  }}
                >
                  <svg width={20} height={20} viewBox="0 0 24 24" fill="none" stroke="#ffffff" strokeWidth={2.2}>
                    <path d="M19 21l-7-5-7 5V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2z" />
                  </svg>
                  <span>{C.saveLabel}</span>
                </div>
              </div>
            ) : null}

            {/* Hero Place Card */}
            {swapP > 0.01 ? (
              <div
                style={{
                  ...A,
                  left: 0,
                  top: (1 - swapP) * 110,
                  width: cardW,
                  height: cardH,
                  opacity: swapP,
                }}
              >
                {/* Media container (Sunset Photo -> hard cuts to Daylight Friends Talking Clip) */}
                <div
                  style={{
                    ...A,
                    left: 0,
                    top: 0,
                    width: cardW,
                    height: mediaHeight,
                    borderRadius: 26,
                    overflow: "hidden",
                    boxShadow: "0 20px 50px rgba(0,0,0,0.18)",
                    background: "#1c242b",
                  }}
                >
                  {showTalking ? (
                    talkingClip ? (
                      <img
                        src={talkingClip.url}
                        style={{
                          width: "100%",
                          height: "100%",
                          objectFit: "cover",
                          filter: "contrast(1.04) saturate(1.08)",
                        }}
                      />
                    ) : (
                      <div
                        style={{
                          width: "100%",
                          height: "100%",
                          background: "linear-gradient(135deg, #38bdf8 0%, #60a5fa 55%, #f59e0b 100%)",
                        }}
                      />
                    )
                  ) : heroPhoto ? (
                    <img
                      src={heroPhoto.url}
                      style={{
                        width: "100%",
                        height: "100%",
                        objectFit: "cover",
                        transform: `scale(${1.0 + clamp(t - C.swapEnd, 0, 2) * 0.03})`,
                      }}
                    />
                  ) : (
                    <div
                      style={{
                        width: "100%",
                        height: "100%",
                        background: "linear-gradient(180deg, #f59e0b 0%, #64748b 50%, #1e293b 100%)",
                      }}
                    />
                  )}

                  {/* Top-right "Saved" pill */}
                  <div
                    style={{
                      ...A,
                      right: 26,
                      top: 24,
                      opacity: uiFadeOnShrink,
                      background: "rgba(22,22,22,0.76)",
                      color: "#f5f5f5",
                      borderRadius: 999,
                      padding: "11px 24px",
                      fontSize: 24,
                      fontWeight: 600,
                      display: "flex",
                      alignItems: "center",
                      gap: 10,
                    }}
                  >
                    <svg width={20} height={20} viewBox="0 0 24 24" fill={bookmarkAccent} stroke={bookmarkAccent} strokeWidth={2}>
                      <path d="M19 21l-7-5-7 5V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2z" />
                    </svg>
                    <span>{C.savedLabel}</span>
                  </div>
                </div>

                {/* Place metadata & action buttons below photo (scaled up to match reference hero card) */}
                <div
                  style={{
                    ...A,
                    left: 8,
                    top: mediaHeight + 30,
                    width: cardW - 16,
                    opacity: uiFadeOnShrink,
                  }}
                >
                  <div
                    style={{
                      display: "flex",
                      justifyContent: "space-between",
                      alignItems: "baseline",
                      gap: 16,
                    }}
                  >
                    <div style={{ position: "relative", display: "inline-block", minWidth: 0 }}>
                      {markerP > 0.005 ? (
                        <div
                          style={{
                            ...A,
                            left: -10,
                            top: 2,
                            bottom: 2,
                            width: `calc(${(markerP * 100).toFixed(2)}% + 20px)`,
                            background: C.accent,
                            borderRadius: 6,
                            zIndex: 0,
                          }}
                        />
                      ) : null}
                      <span
                        style={{
                          position: "relative",
                          zIndex: 1,
                          fontSize: Math.min(52, Math.round(880 / Math.max(16, C.heroTitle.length))),
                          fontWeight: 600,
                          color: "#1a1a1a",
                          letterSpacing: -0.9,
                          whiteSpace: "nowrap",
                        }}
                      >
                        {C.heroTitle}
                      </span>
                    </div>
                    <span style={{ fontSize: 28, fontWeight: 500, color: "#9c9c9c", flexShrink: 0 }}>
                      {C.heroDist}
                    </span>
                  </div>

                  <div
                    style={{
                      marginTop: 6,
                      fontSize: 28,
                      fontWeight: 500,
                      color: "#8a8a8a",
                    }}
                  >
                    {C.heroSubtitle}
                  </div>

                  {/* Action row: Directions + Things to do + map pin + rounded-square avatar */}
                  <div
                    style={{
                      marginTop: 28,
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "space-between",
                    }}
                  >
                    <div style={{ display: "flex", alignItems: "center", gap: 18 }}>
                      <div
                        style={{
                          background: "#1d1d1d",
                          color: "#ffffff",
                          borderRadius: 999,
                          padding: "16px 32px",
                          fontSize: 26,
                          fontWeight: 500,
                          display: "flex",
                          alignItems: "center",
                          gap: 11,
                        }}
                      >
                        <svg width={22} height={22} viewBox="0 0 24 24" fill="none" stroke="#ffffff" strokeWidth={2.2}>
                          <path d="M12 2L2 12l10 10 10-10L12 2z" />
                          <path d="M12 8v8M8 12h8" />
                        </svg>
                        <span>{C.directionsLabel}</span>
                      </div>

                      <div
                        style={{
                          background: "#1d1d1d",
                          color: "#ffffff",
                          borderRadius: 999,
                          padding: "16px 32px",
                          fontSize: 26,
                          fontWeight: 500,
                          display: "flex",
                          alignItems: "center",
                          gap: 11,
                        }}
                      >
                        <svg width={22} height={22} viewBox="0 0 24 24" fill="none" stroke="#ffffff" strokeWidth={2.2}>
                          <circle cx={12} cy={12} r={9} />
                          <path d="M12 8v4l2.5 2.5" />
                        </svg>
                        <span>{C.thingsToDoLabel}</span>
                      </div>

                      <div
                        style={{
                          width: 52,
                          height: 52,
                          borderRadius: "50%",
                          border: "2.4px solid #666666",
                          display: "flex",
                          alignItems: "center",
                          justifyContent: "center",
                        }}
                      >
                        <svg width={24} height={24} viewBox="0 0 24 24" fill="none" stroke="#222222" strokeWidth={2.2}>
                          <path d="M21 10c0 7-9 13-9 13s-9-6-9-13a9 9 0 0 1 18 0z" />
                          <circle cx={12} cy={10} r={3} />
                        </svg>
                      </div>
                    </div>

                    {/* Traveller accent-framed rounded-square avatar badge */}
                    <div
                      style={{
                        width: 72,
                        height: 72,
                        borderRadius: 18,
                        border: `4px solid ${avatarFrameAccent}`,
                        overflow: "hidden",
                        background: avatarFrameAccent,
                        boxShadow: "0 6px 16px rgba(0,0,0,0.16)",
                      }}
                    >
                      {avatar ? (
                        <img
                          src={avatar.url}
                          style={{ width: "100%", height: "100%", objectFit: "cover" }}
                        />
                      ) : null}
                    </div>
                  </div>
                </div>
              </div>
            ) : null}
          </div>
        ) : null}

        {/* Dark Mac "Most Visited places" Sidebar */}
        {sbOut < 0.995 ? (
          <div
            style={{
              ...A,
              left: sbX,
              top: 0,
              width: sbW,
              height: H,
              background: C.darkBg,
              boxShadow: "0 0 60px rgba(0,0,0,0.45)",
              padding: portrait ? "80px 36px" : "48px 46px",
              boxSizing: "border-box",
            }}
          >
            <div
              style={{
                fontSize: 28,
                fontWeight: 500,
                color: "#7e7e7e",
                marginBottom: 24,
                letterSpacing: -0.2,
              }}
            >
              {C.sidebarTitle}
            </div>

            {/* Sliding active row highlight backdrop */}
            <div
              style={{
                ...A,
                left: 24,
                top: rowStartTop + hlRow * rowH - 12,
                width: sbW - 48,
                height: rowH - 22,
                borderRadius: 22,
                background: C.darkHighlight,
              }}
            />

            {/* 4 Place rows */}
            {C.places.map((pl, idx) => {
              const thumb = getImg(pl.asset);
              const isSelected = Math.abs(hlRow - idx) < 0.5;
              return (
                <div
                  key={`pl-${idx}`}
                  style={{
                    ...A,
                    left: 44,
                    top: rowStartTop + idx * rowH,
                    width: sbW - 88,
                    height: rowH - 44,
                    display: "flex",
                    alignItems: "center",
                    gap: 26,
                  }}
                >
                  <div
                    style={{
                      width: 118,
                      height: 118,
                      borderRadius: 18,
                      overflow: "hidden",
                      flexShrink: 0,
                      background: "#323232",
                      boxShadow: "0 6px 16px rgba(0,0,0,0.35)",
                    }}
                  >
                    {thumb ? (
                      <img
                        src={thumb.url}
                        style={{ width: "100%", height: "100%", objectFit: "cover" }}
                      />
                    ) : (
                      <div
                        style={{
                          width: "100%",
                          height: "100%",
                          background: `hsl(${190 + idx * 24}, 55%, 45%)`,
                        }}
                      />
                    )}
                  </div>
                  <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                    <div
                      style={{
                        fontSize: portrait ? 24 : 31,
                        fontWeight: isSelected ? 600 : 500,
                        color: isSelected ? "#ffffff" : "#d4d4d4",
                        letterSpacing: -0.4,
                      }}
                    >
                      {pl.name}
                    </div>
                    <div style={{ fontSize: 22, fontWeight: 500, color: "#767676" }}>
                      {pl.dist}
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        ) : null}
      </div>
    );
  };

  // Real MotionBlur only during the fast horizontal whip-pan, sidebar exit, and card shrink
  const fastMove =
    (time >= C.whipStart && time <= C.whipEnd) ||
    (time >= C.sidebarOutStart && time <= C.sidebarOutEnd) ||
    time >= C.shrinkStart;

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
