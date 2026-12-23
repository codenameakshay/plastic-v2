// size: 1440x1080 (4:3), 1920x1080 (16:9), or 1080x1920 (9:16)
// Chat story — Scene 1: pure white lone app icon -> spring message preview pop -> camera pull-back to neutral phone inbox -> fast dive into the thread.
// Optional assets: avatar1, avatar2 (pinned neighbor portraits), avatar3, avatar4 (inbox row portraits). Clean monogram fallbacks draw if omitted.
// Edit CONFIG only. Times are seconds from the start of THIS clip.

import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, width, height, fps = 30, assets }) {
  const CONFIG = {
    brandName: "Plastic",
    accent: "#0F52C7",
    markPath:
      "M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z",
    previewText: "your launch cut is graded and...",
    inboxTitle: "Threads",
    statusTime: "10:24",
    verified: true,
    pinnedLeft: { name: "Devon", asset: "avatar1", initials: "D", tint: "#64748B" },
    pinnedRight: { name: "Maya", asset: "avatar2", initials: "M", tint: "#8B7E74" },
    inboxRows: [
      { name: "Nadia", preview: "Ready for the launch drop?", time: "10:18", unread: true, asset: "avatar3", initials: "N", tint: "#6B7280" },
      { name: "Sam", preview: "Audio mix sounded super clean", time: "10:04", unread: true, asset: "avatar4", initials: "S", tint: "#576574" },
    ],
    font: "Plus Jakarta Sans",
    // Timing (seconds inside this clip)
    previewAt: 1.25,
    pullBackStart: 3.10,
    pullBackEnd: 4.25,
    diveStart: 4.46,
    duration: 4.70,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const easeOutCubic = (u) => 1 - Math.pow(1 - clamp(u, 0, 1), 3);
  const easeInExpo = (u) => {
    const x = clamp(u, 0, 1);
    return x <= 0 ? 0 : Math.pow(2, 10 * (x - 1));
  };
  const easeInOutQuart = (u) => {
    const x = clamp(u, 0, 1);
    return x < 0.5 ? 8 * x * x * x * x : 1 - Math.pow(-2 * x + 2, 4) / 2;
  };
  // Damped spring: fast launch, soft ~6% overshoot, silky settle
  const springPop = (dt, freq = 15.5, damp = 0.64) => {
    if (dt <= 0) return 0;
    const wd = freq * Math.sqrt(1 - damp * damp);
    const env = Math.exp(-damp * freq * dt);
    const val = 1 - env * (Math.cos(wd * dt) + (damp * freq / wd) * Math.sin(wd * dt));
    return dt > 0.75 ? 1 : val;
  };

  const hexToRgb = (hex) => {
    const h = String(hex || "#0F52C7").replace("#", "");
    const f = h.length === 3 ? h.split("").map((c) => c + c).join("") : h.slice(0, 6);
    const n = parseInt(f, 16) || 0;
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  const mixHex = (hexA, hexB, weightA) => {
    const [r1, g1, b1] = hexToRgb(hexA);
    const [r2, g2, b2] = hexToRgb(hexB);
    const w = clamp(weightA, 0, 1);
    const ch = (a, b) => Math.round(a * w + b * (1 - w)).toString(16).padStart(2, "0");
    return `#${ch(r1, r2)}${ch(g1, g2)}${ch(b1, b2)}`;
  };

  const iconDeep = mixHex(C.accent, "#0A0D14", 0.54);
  const iconMid = mixHex(C.accent, "#121826", 0.78);
  const iconHighlight = mixHex(C.accent, "#FFFFFF", 0.72);
  const unreadDotColor = C.accent;

  const isPortrait = height > width;
  const unit = Math.min(width, height);
  const cx = width / 2;
  const cy = height / 2;

  // Phone layout in local "phone-space" coordinates (centered at phone center)
  // Designed so when pulled back on 4:3, phone spans ~65% of frame width (matching reference),
  // and when zoomed IN on the center pinned icon, the icon sits at ~42% of unit!
  const phoneW = isPortrait ? Math.round(width * 0.86) : Math.round(Math.min(width * 0.65, unit * 0.86));
  const phoneH = Math.round(phoneW * 1.98);
  const bezelPad = Math.round(phoneW * 0.030);
  const screenW = phoneW - bezelPad * 2;
  const screenH = phoneH - bezelPad * 2;
  const outerRadius = Math.round(phoneW * 0.125);
  const innerRadius = Math.round(outerRadius - bezelPad * 0.7);

  // Tile geometry inside the phone screen
  const tileSize = Math.round(screenW * 0.258);
  const tileGap = Math.round(screenW * 0.056);
  const pinnedRowY = Math.round(screenH * 0.205); // top of the 3 pinned tiles inside screen
  const heroCenterLocalX = phoneW / 2;
  const heroCenterLocalY = bezelPad + pinnedRowY + tileSize / 2;

  // Compute zoom scale when hero icon sits alone at ~42% of unit
  const soloIconSize = Math.round(unit * (isPortrait ? 0.39 : 0.425));
  const zoomInScale = soloIconSize / tileSize;
  const phoneRestScale = isPortrait ? 0.96 : 1.00;
  // Phone resting top sits ~8% from top of frame (matching reference f120)
  const phoneRestTop = isPortrait ? Math.round(height * 0.12) : Math.round(height * 0.075);

  const renderAvatar = (person, size, radius) => {
    const media = assets && person.asset ? assets[person.asset] : null;
    if (media && media.url) {
      return (
        <img
          src={media.url}
          style={{
            width: size,
            height: size,
            borderRadius: radius,
            objectFit: "cover",
            objectPosition: "center 22%",
            display: "block",
          }}
        />
      );
    }
    return (
      <div
        style={{
          width: size,
          height: size,
          borderRadius: radius,
          background: `linear-gradient(145deg, ${mixHex(person.tint, "#FFFFFF", 0.75)}, ${person.tint})`,
          display: "flex",
          alignItems: "center",
          justifyContent: "center",
          color: "#FFFFFF",
          fontSize: Math.round(size * 0.38),
          fontWeight: 700,
        }}
      >
        {person.initials}
      </div>
    );
  };

  // Determine whether optical MotionBlur should run on this frame
  const inPullBackFast = time >= C.pullBackStart + 0.10 && time <= C.pullBackEnd - 0.18;
  const inDiveFast = time >= C.diveStart + 0.02 && time <= C.duration;
  const blurShutter = inDiveFast ? 200 : inPullBackFast ? 180 : 0;
  const blurSamples = inDiveFast ? 14 : inPullBackFast ? 14 : 1;

  const renderFrame = (t) => {
    // 1) Opening subtle settle (0..0.18s)
    const introU = clamp(t / 0.18, 0, 1);
    const introScale = 0.965 + 0.035 * easeOutCubic(introU);

    // 2) Preview card spring pop at previewAt
    const prevDt = t - C.previewAt;
    const prevSpring = springPop(prevDt, 16.5, 0.62);
    const prevOpacity = clamp(prevDt / 0.07, 0, 1);
    // Subtle playful tilt that settles cleanly to 0 deg
    const prevTilt = prevDt > 0 ? -3.4 * Math.exp(-7.5 * prevDt) * Math.cos(10 * prevDt) : -3.4;
    // Gentle organic float while waiting before pullback
    const idleFloatY = prevDt > 0.35 && t < C.pullBackStart
      ? Math.sin((t - C.previewAt - 0.35) * 2.1) * 1.4
      : 0;
    const dotSpring = springPop(prevDt - 0.05, 19, 0.58);

    // 3) Camera pull-back (pullBackStart -> pullBackEnd)
    const pullRaw = clamp((t - C.pullBackStart) / Math.max(0.1, C.pullBackEnd - C.pullBackStart), 0, 1);
    // Snappy whip-out matching reference (full phone already sweeping in by ~3.65s, soft expo settle into hold)
    const pullEase = pullRaw < 0.24
      ? 0.16 * Math.pow(pullRaw / 0.24, 2.2)
      : 0.16 + 0.84 * (1 - Math.pow(1 - (pullRaw - 0.24) / 0.76, 3.8));

    // 4) Camera dive into the center contact (diveStart -> duration)
    const diveRaw = clamp((t - C.diveStart) / Math.max(0.08, C.duration - C.diveStart), 0, 1);
    const diveEase = Math.pow(diveRaw, 2.15);

    // Combined camera scale & translation:
    // At pullEase=0: phone is scaled by zoomInScale so heroCenterLocal maps to exact (cx, cy - unit*0.025)
    // At pullEase=1: phone sits at phoneRestScale with its top at phoneRestTop
    const startCenterY = cy - unit * 0.025;
    const restPhoneCenterX = cx;
    const restPhoneCenterY = phoneRestTop + (phoneH * phoneRestScale) / 2;
    const restHeroScreenX = restPhoneCenterX + (heroCenterLocalX - phoneW / 2) * phoneRestScale;
    const restHeroScreenY = restPhoneCenterY + (heroCenterLocalY - phoneH / 2) * phoneRestScale;

    let camScale = zoomInScale * (1 - pullEase) + phoneRestScale * pullEase;
    let heroScreenX = cx * (1 - pullEase) + restHeroScreenX * pullEase;
    let heroScreenY = startCenterY * (1 - pullEase) + restHeroScreenY * pullEase;

    if (diveRaw > 0) {
      // Punch rapidly into the center tile (and push hero center toward exact screen center)
      camScale = phoneRestScale + (zoomInScale * 2.15 - phoneRestScale) * diveEase;
      heroScreenX = restHeroScreenX + (cx - restHeroScreenX) * diveEase;
      heroScreenY = restHeroScreenY + (cy - restHeroScreenY) * diveEase;
    }

    const totalScale = camScale * introScale;
    // Fade surrounding phone chrome in cleanly ONLY as the camera begins pulling back
    // so during 0..3.18s the canvas is 100% pure white with ONLY the icon + preview!
    const chromeOpacity = clamp((pullRaw - 0.04) / 0.26, 0, 1);
    // Clean white dive handoff on the final ~0.10s so Scene 2 opens seamlessly on pure white
    const whiteExitOpacity = clamp((diveRaw - 0.56) / 0.42, 0, 1);

    // Compute phone wrapper top-left so (heroCenterLocalX, heroCenterLocalY) lands at (heroScreenX, heroScreenY)
    const phoneTx = heroScreenX - heroCenterLocalX * totalScale;
    const phoneTy = heroScreenY - heroCenterLocalY * totalScale;

    // Auto-fit product name width below the icon so 3-letter & 14-letter names never clip
    const nameLen = Math.max(1, C.brandName.length);
    const labelBaseSize = Math.round(tileSize * 0.165);
    const labelSize = nameLen > 9
      ? Math.max(11, Math.round(labelBaseSize * (9 / nameLen)))
      : labelBaseSize;

    // Preview card dimensions relative to hero tile (bold, crisp 2-line card sitting cleanly over top edge of icon)
    const previewW = Math.round(tileSize * 1.92);
    const previewLen = String(C.previewText || "").length;
    const previewFontSize = previewLen > 54
      ? Math.max(11, Math.round(tileSize * 0.156 * Math.sqrt(54 / previewLen)))
      : Math.round(tileSize * 0.156);
    const iconRadius = Math.round(tileSize * 0.24);
    const markSvgSize = Math.round(tileSize * 0.60);

    return (
      <div
        style={{
          ...A,
          inset: 0,
          width,
          height,
          overflow: "hidden",
          background: "#FFFFFF",
          fontFamily: `${C.font}, Inter, sans-serif`,
        }}
      >
        {/* Single unified world-space phone + hero icon container */}
        <div
          style={{
            ...A,
            left: 0,
            top: 0,
            width: phoneW,
            height: phoneH,
            transformOrigin: "0 0",
            transform: `translate3d(${phoneTx.toFixed(2)}px, ${phoneTy.toFixed(2)}px, 0) scale(${totalScale.toFixed(5)})`,
          }}
        >
          {/* Neutral anodized aluminum phone shell (fades in smoothly during pullback) */}
          <div
            style={{
              ...A,
              inset: 0,
              borderRadius: outerRadius,
              background: "linear-gradient(160deg, #E2E5EC 0%, #C7CCD6 48%, #B5BBC7 100%)",
              padding: Math.round(bezelPad * 0.28),
              boxSizing: "border-box",
              opacity: chromeOpacity,
              boxShadow: "0 24px 60px rgba(15, 23, 42, 0.10)",
            }}
          >
            {/* Right hardware rocker detail (neutral aluminum slab) */}
            <div
              style={{
                ...A,
                right: -Math.round(bezelPad * 0.22),
                top: Math.round(phoneH * 0.20),
                width: Math.round(bezelPad * 0.24),
                height: Math.round(phoneH * 0.085),
                borderRadius: 4,
                background: "#B8BEC9",
              }}
            />
            {/* Inner dark bezel */}
            <div
              style={{
                position: "relative",
                width: "100%",
                height: "100%",
                borderRadius: Math.round(outerRadius - bezelPad * 0.24),
                background: "#1B1D22",
                padding: Math.round(bezelPad * 0.72),
                boxSizing: "border-box",
              }}
            >
              {/* Pure white phone screen */}
              <div
                style={{
                  position: "relative",
                  width: "100%",
                  height: "100%",
                  borderRadius: innerRadius,
                  background: "#FFFFFF",
                  overflow: "hidden",
                }}
              >
                {/* Neutral status bar with tiny pinhole camera dot */}
                <div
                  style={{
                    ...A,
                    left: 0,
                    right: 0,
                    top: Math.round(screenH * 0.018),
                    height: Math.round(screenH * 0.036),
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    padding: `0 ${Math.round(screenW * 0.075)}px`,
                    boxSizing: "border-box",
                  }}
                >
                  <span style={{ fontSize: Math.round(screenW * 0.036), fontWeight: 700, color: "#14161B", letterSpacing: "-0.02em" }}>
                    {C.statusTime}
                  </span>
                  <div
                    style={{
                      width: Math.round(screenW * 0.032),
                      height: Math.round(screenW * 0.032),
                      borderRadius: "50%",
                      background: "#14161B",
                    }}
                  />
                  {/* Minimal neutral status icons (signal dots + capsule battery) */}
                  <div style={{ display: "flex", alignItems: "center", gap: Math.round(screenW * 0.014) }}>
                    <div style={{ display: "flex", alignItems: "flex-end", gap: 3 }}>
                      {[0.45, 0.65, 0.85, 1.0].map((bh, idx) => (
                        <div
                          key={idx}
                          style={{
                            width: Math.round(screenW * 0.008),
                            height: Math.round(screenW * 0.024 * bh),
                            borderRadius: 2,
                            background: "#14161B",
                          }}
                        />
                      ))}
                    </div>
                    <div
                      style={{
                        width: Math.round(screenW * 0.054),
                        height: Math.round(screenW * 0.027),
                        borderRadius: 6,
                        border: "1.8px solid #14161B",
                        padding: 2,
                        boxSizing: "border-box",
                        display: "flex",
                        alignItems: "center",
                      }}
                    >
                      <div style={{ width: "78%", height: "100%", borderRadius: 3, background: "#14161B" }} />
                    </div>
                  </div>
                </div>

                {/* Neutral Inbox Top Bar: Filter pill, centered title, Compose button */}
                <div
                  style={{
                    ...A,
                    left: 0,
                    right: 0,
                    top: Math.round(screenH * 0.082),
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    padding: `0 ${Math.round(screenW * 0.068)}px`,
                    boxSizing: "border-box",
                  }}
                >
                  <div
                    style={{
                      width: Math.round(screenW * 0.095),
                      height: Math.round(screenW * 0.095),
                      borderRadius: Math.round(screenW * 0.032),
                      background: "#F4F5F8",
                      display: "flex",
                      flexDirection: "column",
                      alignItems: "center",
                      justifyContent: "center",
                      gap: 4,
                    }}
                  >
                    <div style={{ width: "44%", height: 2.2, borderRadius: 2, background: "#14161B" }} />
                    <div style={{ width: "30%", height: 2.2, borderRadius: 2, background: "#14161B" }} />
                  </div>
                  <div style={{ fontSize: Math.round(screenW * 0.052), fontWeight: 700, color: "#14161B", letterSpacing: "-0.025em" }}>
                    {C.inboxTitle}
                  </div>
                  <div
                    style={{
                      width: Math.round(screenW * 0.095),
                      height: Math.round(screenW * 0.095),
                      borderRadius: Math.round(screenW * 0.032),
                      background: "#F4F5F8",
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "center",
                    }}
                  >
                    <svg width={Math.round(screenW * 0.044)} height={Math.round(screenW * 0.044)} viewBox="0 0 24 24">
                      <path d="M12 5V19M5 12H19" fill="none" stroke="#14161B" style={{ strokeWidth: 2.4, strokeLinecap: "round" }} />
                    </svg>
                  </div>
                </div>

                {/* Left & Right pinned neighbor contacts (rounded squares — our neutral style) */}
                {[
                  { person: C.pinnedLeft, dx: -(tileSize + tileGap) },
                  { person: C.pinnedRight, dx: tileSize + tileGap },
                ].map((slot, idx) => (
                  <div
                    key={idx}
                    style={{
                      ...A,
                      left: Math.round(screenW / 2 - tileSize / 2 + slot.dx),
                      top: pinnedRowY,
                      width: tileSize,
                      display: "flex",
                      flexDirection: "column",
                      alignItems: "center",
                    }}
                  >
                    <div
                      style={{
                        width: tileSize,
                        height: tileSize,
                        borderRadius: iconRadius,
                        overflow: "hidden",
                        boxShadow: "0 4px 16px rgba(15, 23, 42, 0.08)",
                      }}
                    >
                      {renderAvatar(slot.person, tileSize, iconRadius)}
                    </div>
                    <div
                      style={{
                        marginTop: Math.round(tileSize * 0.11),
                        fontSize: Math.round(tileSize * 0.15),
                        fontWeight: 500,
                        color: "#6B7280",
                        whiteSpace: "nowrap",
                      }}
                    >
                      {slot.person.name}
                    </div>
                  </div>
                ))}

                {/* Conversation rows below the pinned strip */}
                <div
                  style={{
                    ...A,
                    left: Math.round(screenW * 0.064),
                    right: Math.round(screenW * 0.064),
                    top: pinnedRowY + tileSize + Math.round(screenH * 0.075),
                    display: "flex",
                    flexDirection: "column",
                    gap: Math.round(screenH * 0.022),
                  }}
                >
                  {C.inboxRows.map((row, rIdx) => {
                    const rowAv = Math.round(screenW * 0.128);
                    return (
                      <div
                        key={rIdx}
                        style={{
                          display: "flex",
                          alignItems: "center",
                          gap: Math.round(screenW * 0.036),
                          paddingBottom: Math.round(screenH * 0.020),
                          borderBottom: "1px solid #EFEFF3",
                        }}
                      >
                        <div style={{ position: "relative", flexShrink: 0 }}>
                          {row.unread ? (
                            <div
                              style={{
                                ...A,
                                left: -Math.round(screenW * 0.032),
                                top: "50%",
                                marginTop: -Math.round(screenW * 0.011),
                                width: Math.round(screenW * 0.022),
                                height: Math.round(screenW * 0.022),
                                borderRadius: "50%",
                                background: unreadDotColor,
                              }}
                            />
                          ) : null}
                          {renderAvatar(row, rowAv, Math.round(rowAv * 0.28))}
                        </div>
                        <div style={{ flex: 1, minWidth: 0 }}>
                          <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline", gap: 8 }}>
                            <span style={{ fontSize: Math.round(screenW * 0.043), fontWeight: 700, color: "#14161B" }}>
                              {row.name}
                            </span>
                            <span style={{ fontSize: Math.round(screenW * 0.032), fontWeight: 500, color: "#9CA3AF" }}>
                              {row.time}
                            </span>
                          </div>
                          <div
                            style={{
                              marginTop: 3,
                              fontSize: Math.round(screenW * 0.036),
                              fontWeight: 400,
                              color: "#6B7280",
                              whiteSpace: "nowrap",
                              overflow: "hidden",
                              textOverflow: "ellipsis",
                            }}
                          >
                            {row.preview}
                          </div>
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            </div>
          </div>

          {/* HERO CENTER APP ICON + LABEL + FLOATING PREVIEW CARD (always opacity 1 on pure white!) */}
          <div
            style={{
              ...A,
              left: heroCenterLocalX - tileSize / 2,
              top: heroCenterLocalY - tileSize / 2,
              width: tileSize,
              display: "flex",
              flexDirection: "column",
              alignItems: "center",
              zIndex: 10,
            }}
          >
            {/* App icon badge */}
            <div
              style={{
                position: "relative",
                width: tileSize,
                height: tileSize,
                borderRadius: iconRadius,
                background: `linear-gradient(150deg, ${iconMid} 0%, ${iconDeep} 100%)`,
                boxShadow: `0 ${Math.round(tileSize * 0.06)}px ${Math.round(tileSize * 0.16)}px rgba(15, 23, 42, 0.16), inset 0 1px 0 rgba(255,255,255,0.22)`,
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
                overflow: "hidden",
              }}
            >
              {/* Subtle soft radial sheen inside icon */}
              <div
                style={{
                  ...A,
                  inset: 0,
                  background: `radial-gradient(circle at 26% 20%, ${iconHighlight}44 0%, transparent 62%)`,
                }}
              />
              <svg width={markSvgSize} height={markSvgSize} viewBox="0 0 100 100" style={{ display: "block", position: "relative" }}>
                <path d={C.markPath} fill="#FFFFFF" style={{ fillRule: "evenodd" }} />
              </svg>
            </div>

            {/* Product label + unread accent dot + subtle verified mark */}
            <div
              style={{
                marginTop: Math.round(tileSize * 0.11),
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
                gap: Math.round(tileSize * 0.042),
                whiteSpace: "nowrap",
              }}
            >
              {prevDt > 0.02 ? (
                <div
                  style={{
                    width: Math.round(tileSize * 0.088),
                    height: Math.round(tileSize * 0.088),
                    borderRadius: "50%",
                    background: unreadDotColor,
                    transform: `scale(${clamp(dotSpring, 0, 1.3).toFixed(4)})`,
                    flexShrink: 0,
                  }}
                />
              ) : null}
              <span
                style={{
                  fontSize: labelSize,
                  fontWeight: 600,
                  color: "#6B7280",
                  letterSpacing: "-0.015em",
                }}
              >
                {C.brandName}
              </span>
              {C.verified ? (
                <svg width={Math.round(tileSize * 0.115)} height={Math.round(tileSize * 0.115)} viewBox="0 0 24 24" style={{ display: "block", flexShrink: 0 }}>
                  <circle cx="12" cy="12" r="10" fill="#8C93A0" />
                  <path d="M8.2 12.4L10.8 15L16.2 9.4" fill="none" stroke="#FFFFFF" style={{ strokeWidth: 2.4, strokeLinecap: "round", strokeLinejoin: "round" }} />
                </svg>
              ) : null}
            </div>

            {/* Floating white message preview card popping out of the upper-right of the icon */}
            {prevDt > 0 ? (
              <div
                style={{
                  ...A,
                  left: Math.round((tileSize - previewW) / 2),
                  bottom: Math.round(tileSize * 0.94),
                  width: previewW,
                  transformOrigin: "68% 100%",
                  opacity: prevOpacity,
                  transform: `translate3d(0, ${((1 - prevSpring) * tileSize * 0.18 + idleFloatY).toFixed(2)}px, 0) scale(${Math.max(0.05, prevSpring).toFixed(4)}) rotate(${prevTilt.toFixed(2)}deg)`,
                  zIndex: 20,
                }}
              >
                <div
                  style={{
                    position: "relative",
                    background: "rgba(255, 255, 255, 0.98)",
                    borderRadius: Math.round(tileSize * 0.15),
                    padding: `${Math.round(tileSize * 0.095)}px ${Math.round(tileSize * 0.135)}px`,
                    boxShadow: "0 10px 30px rgba(15, 23, 42, 0.11), 0 1px 3px rgba(15, 23, 42, 0.06)",
                    border: "1px solid rgba(15, 23, 42, 0.045)",
                    color: "#14161B",
                    fontSize: previewFontSize,
                    fontWeight: 500,
                    lineHeight: 1.24,
                    letterSpacing: "-0.02em",
                    textAlign: "center",
                    boxSizing: "border-box",
                  }}
                >
                  {C.previewText}
                  {/* Minimal neutral speech notch */}
                  <div
                    style={{
                      ...A,
                      right: Math.round(previewW * 0.24),
                      bottom: -Math.round(tileSize * 0.048),
                      width: Math.round(tileSize * 0.11),
                      height: Math.round(tileSize * 0.11),
                      background: "rgba(255, 255, 255, 0.97)",
                      borderRadius: 3,
                      transform: "rotate(45deg)",
                      boxShadow: "3px 3px 6px rgba(15, 23, 42, 0.04)",
                    }}
                  />
                </div>
              </div>
            ) : null}
          </div>
        </div>

        {/* Clean pure-white handoff overlay on final dive frames so Scene 2 arrives seamlessly */}
        {whiteExitOpacity > 0.001 ? (
          <div style={{ ...A, inset: 0, background: "#FFFFFF", opacity: whiteExitOpacity, zIndex: 30 }} />
        ) : null}
      </div>
    );
  };

  return (
    <div style={{ ...A, inset: 0, width, height, overflow: "hidden" }}>
      <MotionBlur time={time} fps={fps} shutter={blurShutter} samples={blurSamples} render={renderFrame} />
    </div>
  );
}
