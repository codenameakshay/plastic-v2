// size: 1920x1080 (16:9) or 1080x1920 (9:16 — safe band 8%..86% width, 12%..78% height)
// Noise-to-calm — Act 2 Template with two styles:
//   act2: "auto"  -> "field" at 9:16, "card" at 16:9 (keeps wide default film unchanged!)
//   act2: "card"  -> close-up card (typed line >= 5% H) + counter; dimmed Act 1 labels knocked out one per word (auto-cascades leftovers).
//   act2: "field" -> NO card, NO counter: one large rounded input field on pure black with a soft CONFIG glow; loud labels lie scattered and dim around it,
//                    tipping over and falling off-frame as words type; on send, the sunrise light of Act 3 grows straight out of the field (no grey flash!).
// Always starts with >= 0.5 s of true black & silence after Act 1 (fadeInStart >= 0.50).
// Edit CONFIG only. Template defaults below are video-editor example content.

export default function Graphic({ time, width, height, assets }) {
  const CONFIG = {
    act2: "auto", // "auto" | "card" | "field" ("auto" uses "field" for 9:16, "card" for 16:9)
    cardMode: "drawn", // "drawn" | "screenshot" (used in "card" style)
    name: "Plastic",
    accent: "#E05A33",
    // Brand surface & font customization (all exposed in CONFIG)
    bg: "#000000",
    cardBg: "#FAF0DC",
    cardInk: "#1B1917",
    mutedInk: "#6E6860",
    fieldBg: "#111113",
    fieldInk: "#F7F7F5",
    glowColor: "", // empty derives automatically from accent
    titleFont: "Space Grotesk",
    bodyFont: "Inter",
    // Typed line (>= 5% H). Each word knocks out / tips Act 1 labels; leftovers cascade automatically!
    segments: [
      { text: "Cut ", bold: false },
      { text: "the silence", bold: true },
      { text: ", keep ", bold: false },
      { text: "the good takes", bold: true },
      { text: ", add ", bold: false },
      { text: "captions", bold: true },
    ],
    // Dimmed Act 1 labels around/behind the typing area
    knockoutLabels: [
      { label: "WRONG TAKE", color: "#C83D0A" },
      { label: "DEAD AIR", color: "#AD0635" },
      { label: "UM", color: "#5E3209" },
      { label: "NO CAPTIONS", color: "#5A5A60" },
      { label: "FINAL_v9", color: "#43284A" },
      { label: "SILENCE", color: "#705E14" },
      { label: "RETAKE #14", color: "#C2121F" },
      { label: "SYNC DRIFT", color: "#4C441B" },
      { label: "BAD AUDIO", color: "#7A1214" },
    ],
    counterPrefix: "Cleaned",
    sunriseLight: "#FAF0DC",
    sunriseWarm: "#F7CFA0",
    // Timing (seconds from start of THIS clip; keep fadeInStart >= 0.50 for 0.5 s true black & silence!)
    fadeInStart: 0.70,
    fadeInDur: 0.35,
    typeStart: 1.25,
    typeEnd: 5.75,
    // On send / final word, the card/field opens straight into Act 3 sunrise light (zero grey flash!)
    openStart: 5.95,
    openEnd: 7.20,
    duration: 7.20,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const lerp = (a, b, t) => a + (b - a) * t;
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x, 0, 1), 3);
  const easeInCubic = (x) => Math.pow(clamp(x, 0, 1), 3);
  const hexToRgb = (hex) => {
    const h = String(hex || "#E05A33").replace("#", "");
    const f = h.length === 3 ? h.split("").map((c) => c + c).join("") : h.slice(0, 6);
    const n = parseInt(f, 16) || 0;
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  // Standard lerp/GLSL order: t = 0 returns a, t = 1 returns b
  const mixHex = (a, b, t) => {
    const [r1, g1, b1] = hexToRgb(a);
    const [r2, g2, b2] = hexToRgb(b);
    const u = clamp(t, 0, 1);
    const ch = (x, y) => Math.round(x * (1 - u) + y * u).toString(16).padStart(2, "0");
    return `#${ch(r1, r2)}${ch(g1, g2)}${ch(b1, b2)}`;
  };
  const fontStack = (f) => (String(f || "Inter").includes(",") ? f : `"${f}", "Inter", sans-serif`);

  const unit = Math.min(width, height);
  const isPortrait = height > width;
  const mode = C.act2 === "auto" ? (isPortrait ? "field" : "card") : C.act2;
  const glow = mixHex(C.glowColor || C.accent, "#000000", 0); // six digits, so an alpha suffix also works with #abc

  // Deterministic word completion times + auto-cascade so ALL knockoutLabels finish even when words < labels
  const fullLine = C.segments.map((s) => s.text).join("");
  const totalChars = fullLine.length;
  const typeU = clamp((time - C.typeStart) / Math.max(0.1, C.typeEnd - C.typeStart), 0, 1);
  const visibleChars = Math.floor(totalChars * typeU + 0.001);

  const wordFinishTimes = [];
  let inWord = false;
  for (let i = 0; i < totalChars; i++) {
    const isSpace = /\s/.test(fullLine[i]);
    if (!isSpace && !inWord) inWord = true;
    if (inWord && (isSpace || i === totalChars - 1)) {
      const endIdx = isSpace ? i : i + 1;
      wordFinishTimes.push(C.typeStart + (endIdx / totalChars) * (C.typeEnd - C.typeStart));
      inWord = false;
    }
  }
  const hitTimeForLabel = (idx) => {
    if (idx < wordFinishTimes.length) return wordFinishTimes[idx];
    const extra = idx - wordFinishTimes.length + 1;
    const base = wordFinishTimes.length > 0 ? wordFinishTimes[wordFinishTimes.length - 1] : C.typeEnd;
    const remain = Math.max(0.08, C.openStart - base);
    const totalExtra = Math.max(1, C.knockoutLabels.length - wordFinishTimes.length + 1);
    return base + (extra / totalExtra) * remain * 0.92;
  };
  const knockedCount = C.knockoutLabels.filter((_, idx) => time >= hitTimeForLabel(idx)).length;

  const enterU = easeOutCubic((time - C.fadeInStart) / Math.max(0.05, C.fadeInDur));
  const openU = easeInCubic((time - C.openStart) / Math.max(0.1, C.openEnd - C.openStart));
  const lightWashU = clamp((time - C.openStart - 0.12) / Math.max(0.1, C.openEnd - C.openStart - 0.12), 0, 1);
  const contentFade = 1 - clamp((time - C.openStart) / 0.42, 0, 1);

  const renderTypedSegments = () => {
    let rem = visibleChars;
    return C.segments.map((seg, i) => {
      if (rem <= 0) return null;
      const take = seg.text.slice(0, rem);
      rem -= take.length;
      return <span key={`s-${i}`} style={{ fontWeight: seg.bold ? 700 : 400 }}>{take}</span>;
    });
  };
  const cursorOn =
    time >= C.fadeInStart + 0.15 &&
    time < C.openStart &&
    (Math.floor(time * 2.4) % 2 === 0 || (time >= C.typeStart && time <= C.typeEnd));

  // Pure true black & silence during lead-in!
  if (time < C.fadeInStart) {
    return <div style={{ width, height, background: "#000000", position: "relative" }} />;
  }

  // ---------------- STYLE: "field" (no card, no counter, scattered falling labels, sunrise grows out of field!) ----------------
  if (mode === "field") {
    const fieldW = Math.round(isPortrait ? width * 0.78 : width * 0.68);
    const fieldLeft = isPortrait ? Math.round(width * 0.08) : Math.round((width - fieldW) / 2);
    const fieldH = Math.round(isPortrait ? height * 0.16 : height * 0.24);
    const fieldTop = Math.round((height - fieldH) * 0.46);
    const fieldPad = Math.round(fieldH * 0.18);
    const fieldFontSz = Math.round(isPortrait ? width * 0.056 : height * 0.054);
    const sendSize = Math.round(fieldH * 0.34);

    // On send (openStart -> openEnd), warm sunrise light expands directly OUT of the field center (zero grey flash!)
    const bloomW = lerp(fieldW, width * 2.8, openU);
    const bloomH = lerp(fieldH, height * 2.6, openU);
    const bloomR = Math.round(lerp(fieldH * 0.24, width * 0.5, openU));
    const pressScale = time >= C.openStart && time < C.openStart + 0.12 ? 0.965 : 1;

    // Deterministic scattered spots above and below the input field
    const spots = isPortrait
      ? [
          [0.09, 0.15, -6], [0.46, 0.18, 5], [0.16, 0.27, 4], [0.50, 0.30, -5],
          [0.10, 0.60, -4], [0.48, 0.63, 6], [0.14, 0.70, 3], [0.46, 0.73, -7],
          [0.24, 0.22, -2], [0.28, 0.66, 2],
        ]
      : [
          [0.08, 0.16, -5], [0.38, 0.12, 4], [0.68, 0.17, -4],
          [0.12, 0.72, 5], [0.42, 0.75, -3], [0.70, 0.71, 6],
          [0.24, 0.24, 3], [0.56, 0.22, -6], [0.58, 0.67, 2],
        ];

    return (
      <div style={{ width, height, position: "relative", overflow: "hidden", background: C.bg }}>
        {/* Scattered dimmed loud labels around the field — tip over and fall out of frame as words type! */}
        {C.knockoutLabels.map((item, idx) => {
          const sp = spots[idx % spots.length];
          const hitT = hitTimeForLabel(idx);
          const fell = time >= hitT;
          const dt = fell ? Math.max(0, time - hitT) : 0;
          const fallY = fell ? 0.5 * (height * 2.2) * dt * dt : 0;
          const tipRot = sp[2] + (fell ? (idx % 2 === 0 ? -1 : 1) * Math.min(68, dt * 115) : 0);
          const op = fell ? Math.max(0, 0.42 * (1 - clamp(dt / 0.85, 0, 1))) : 0.36 * enterU;
          if (op <= 0.01) return null;
          return (
            <div
              key={`fl-${idx}`}
              style={{
                ...A,
                left: Math.round(width * sp[0]),
                top: Math.round(height * sp[1] + fallY),
                padding: `${Math.round(unit * 0.018)}px ${Math.round(unit * 0.032)}px`,
                borderRadius: Math.round(unit * 0.018),
                background: item.color,
                opacity: op,
                transform: `rotate(${tipRot.toFixed(1)}deg)`,
                transformOrigin: idx % 2 === 0 ? "0% 100%" : "100% 100%",
                whiteSpace: "nowrap",
              }}
            >
              <span style={{ fontFamily: fontStack(C.titleFont), fontWeight: 700, fontSize: Math.round(unit * 0.030), letterSpacing: "0.06em", color: "#FFFFFF", textTransform: "uppercase" }}>
                {item.label}
              </span>
            </div>
          );
        })}

        {/* Soft glow ring behind input field in CONFIG color */}
        <div
          style={{
            ...A,
            left: Math.round(fieldLeft - unit * 0.08),
            top: Math.round(fieldTop - unit * 0.08),
            width: Math.round(fieldW + unit * 0.16),
            height: Math.round(fieldH + unit * 0.16),
            borderRadius: Math.round(fieldH * 0.42),
            background: `radial-gradient(ellipse at 50% 50%, ${glow}44 0%, ${glow}12 52%, transparent 74%)`,
            opacity: enterU * (1 - openU * 0.6),
          }}
        />

        {/* Large rounded input field on pure black (NO card, NO counter!) */}
        <div
          style={{
            ...A,
            left: fieldLeft,
            top: fieldTop,
            width: fieldW,
            height: fieldH,
            borderRadius: Math.round(fieldH * 0.24),
            background: C.fieldBg,
            border: `2.5px solid ${mixHex("#2E2E34", glow, 0.58)}`,
            boxShadow: `0 22px 64px rgba(0,0,0,0.72), 0 0 42px ${glow}33`,
            padding: fieldPad,
            boxSizing: "border-box",
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            gap: 18,
            opacity: enterU * contentFade,
            transform: `scale(${((0.96 + 0.04 * enterU) * pressScale).toFixed(4)})`,
          }}
        >
          <div style={{ flex: 1, minWidth: 0, fontFamily: fontStack(C.bodyFont), fontSize: fieldFontSz, lineHeight: 1.25, color: C.fieldInk, letterSpacing: "-0.015em" }}>
            {renderTypedSegments()}
            {cursorOn && <span style={{ color: C.accent, fontWeight: 400 }}>|</span>}
          </div>
          {/* Crisp send button in CONFIG.accent */}
          <div
            style={{
              width: sendSize,
              height: sendSize,
              borderRadius: "50%",
              background: C.accent,
              boxShadow: `0 6px 20px ${mixHex(C.accent, "#000000", 0)}66`,
              display: "flex",
              alignItems: "center",
              justifyContent: "center",
              flexShrink: 0,
            }}
          >
            <svg width={Math.round(sendSize * 0.48)} height={Math.round(sendSize * 0.48)} viewBox="0 0 24 24" style={{ display: "block" }}>
              <path d="M5 12 H19 M13 6 L19 12 L13 18" style={{ fill: "none", stroke: "#FFFFFF", strokeWidth: 2.6, strokeLinecap: "round", strokeLinejoin: "round" }} />
            </svg>
          </div>
        </div>

        {/* Act 3 sunrise light grows straight OUT of the field on send — pure warm cream, ZERO grey flash! */}
        {openU > 0.005 && (
          <div
            style={{
              ...A,
              left: Math.round(fieldLeft + fieldW / 2 - bloomW / 2),
              top: Math.round(fieldTop + fieldH / 2 - bloomH / 2),
              width: Math.round(bloomW),
              height: Math.round(bloomH),
              borderRadius: bloomR,
              background: `linear-gradient(180deg, ${C.sunriseLight} 0%, ${C.sunriseWarm} 100%)`,
              opacity: 1,
              zIndex: 6,
            }}
          />
        )}
      </div>
    );
  }

  // ---------------- STYLE: "card" (16:9 default — close-up card + knockout counter) ----------------
  const cardW = Math.round(isPortrait ? width * 0.78 : width * 0.78);
  const cardLeft = isPortrait ? Math.round(width * 0.08) : Math.round((width - cardW) / 2);
  const cardH = Math.round(isPortrait ? height * 0.46 : height * 0.56);
  const cardRadius = Math.round(unit * 0.042);
  const cardPad = Math.round(cardH * 0.11);
  const bodySize = Math.round(isPortrait ? Math.max(height * 0.050, 96) : Math.max(height * 0.056, 60));
  const titleSize = Math.round(isPortrait ? width * 0.068 : height * 0.048);
  const countNumSize = Math.round(isPortrait ? width * 0.19 : height * 0.14);
  const countLblSize = Math.round(isPortrait ? width * 0.042 : height * 0.032);

  const bgCols = isPortrait ? 2 : 3;
  const bgW = Math.round(isPortrait ? width * 0.37 : width * 0.25);
  const bgH = Math.round(isPortrait ? height * 0.068 : height * 0.095);
  const bgGapX = Math.round(width * 0.03);
  const bgGapY = Math.round(height * 0.032);
  const gridW = bgCols * bgW + (bgCols - 1) * bgGapX;
  const bgRows = Math.ceil(C.knockoutLabels.length / bgCols);
  const gridH = bgRows * bgH + (bgRows - 1) * bgGapY;
  const gridLeft = isPortrait ? Math.round(width * 0.08) : (width - gridW) / 2;
  const gridTop = (height - gridH) / 2;

  const borderColor = mixHex("#F5B89A", C.accent, 0.72);
  const shotAsset = assets && assets.screenshot ? assets.screenshot : null;
  const lastKnockT = knockedCount > 0 ? hitTimeForLabel(knockedCount - 1) : -9;
  const knockAge = time - lastKnockT;
  const bumpScale = knockAge >= 0 && knockAge < 0.28 ? 1 + 0.18 * Math.exp(-knockAge * 14) : 1;
  const cardScale = lerp(0.95 + 0.05 * enterU, 5.2, openU);
  const cardBg = mixHex(C.cardBg, C.sunriseLight, lightWashU);

  return (
    <div style={{ width, height, position: "relative", overflow: "hidden", background: C.bg }}>
      {enterU > 0.01 && lightWashU < 0.99 && (
        <div style={{ ...A, inset: 0, opacity: 1 - lightWashU }}>
          {C.knockoutLabels.map((item, idx) => {
            const col = idx % bgCols;
            const row = Math.floor(idx / bgCols);
            const lx = gridLeft + col * (bgW + bgGapX);
            const ly = gridTop + row * (bgH + bgGapY);
            const hitT = hitTimeForLabel(idx);
            const knocked = time >= hitT;
            const dt = knocked ? clamp((time - hitT) / 0.55, 0, 1) : 0;
            const dropY = knocked ? easeOutCubic(dt) * height * 0.12 : 0;
            const rot = knocked ? (idx % 2 === 0 ? -1 : 1) * easeOutCubic(dt) * 14 : 0;
            const op = knocked ? Math.max(0, 0.34 * (1 - easeOutCubic(dt))) : 0.30 * enterU;
            const flash = knocked && dt < 0.20 ? 1 - dt / 0.20 : 0;
            return (
              <div
                key={`ko-${idx}`}
                style={{
                  ...A,
                  left: Math.round(lx),
                  top: Math.round(ly + dropY),
                  width: bgW,
                  height: bgH,
                  borderRadius: 16,
                  background: flash > 0.05 ? mixHex(item.color, C.accent, flash * 0.7) : item.color,
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "center",
                  opacity: op,
                  transform: `rotate(${rot.toFixed(1)}deg) scale(${(knocked ? 1 - 0.18 * dt : 1).toFixed(3)})`,
                  boxShadow: flash > 0.05 ? `0 0 36px ${mixHex(C.accent, "#000000", 0)}99` : "none",
                }}
              >
                <div style={{ fontFamily: fontStack(C.titleFont), fontWeight: 700, fontSize: Math.round(bgH * 0.34), letterSpacing: "0.08em", color: "#FFFFFF", textTransform: "uppercase", textDecoration: knocked ? "line-through" : "none", whiteSpace: "nowrap" }}>
                  {item.label}
                </div>
              </div>
            );
          })}
        </div>
      )}

      <div
        style={{
          ...A,
          left: cardLeft,
          top: Math.round((height - cardH) / 2),
          width: cardW,
          height: cardH,
          borderRadius: Math.round(cardRadius * (1 - openU)),
          background: cardBg,
          border: `${Math.max(4, Math.round(unit * 0.006))}px solid ${borderColor}`,
          boxShadow: `0 30px 100px rgba(0,0,0,0.65), 0 0 80px ${glow}44`,
          transform: `scale(${cardScale.toFixed(4)})`,
          transformOrigin: "50% 50%",
          opacity: enterU,
          padding: cardPad,
          boxSizing: "border-box",
          display: "flex",
          flexDirection: C.cardMode === "screenshot" && !isPortrait ? "row" : "column",
          alignItems: C.cardMode === "screenshot" && !isPortrait ? "center" : "stretch",
          justifyContent: "space-between",
          gap: Math.round(cardPad * 0.65),
          overflow: "hidden",
        }}
      >
        <div style={{ display: "flex", flexDirection: "column", justifyContent: "space-between", flex: 1, minWidth: 0, height: "100%", opacity: contentFade }}>
          <div style={{ display: "flex", alignItems: "flex-start", justifyContent: "space-between", gap: 20 }}>
            <div style={{ fontFamily: fontStack(C.titleFont), fontWeight: 700, fontSize: titleSize, color: C.cardInk, letterSpacing: "-0.02em" }}>
              {C.name}
            </div>
            <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-end", lineHeight: 0.95 }}>
              <div style={{ fontFamily: fontStack(C.titleFont), fontWeight: 700, fontSize: countNumSize, color: C.accent, transform: `scale(${bumpScale.toFixed(3)})`, transformOrigin: "100% 50%" }}>
                {String(knockedCount).padStart(2, "0")}
              </div>
              <div style={{ fontFamily: fontStack(C.bodyFont), fontWeight: 600, fontSize: countLblSize, color: C.mutedInk, textTransform: "uppercase", letterSpacing: "0.08em", marginTop: 6 }}>
                {C.counterPrefix}
              </div>
            </div>
          </div>

          <div style={{ fontFamily: fontStack(C.bodyFont), fontSize: bodySize, lineHeight: 1.24, color: C.cardInk, letterSpacing: "-0.015em" }}>
            {renderTypedSegments()}
            {cursorOn && <span style={{ color: C.accent, fontWeight: 400 }}>|</span>}
          </div>
        </div>

        {C.cardMode === "screenshot" && (
          <div style={{ height: isPortrait ? Math.round(cardH * 0.44) : "100%", aspectRatio: "1206 / 2622", borderRadius: Math.round(unit * 0.024), overflow: "hidden", border: `3px solid ${borderColor}`, boxShadow: `0 18px 46px rgba(0,0,0,0.22), 0 0 28px ${glow}33`, background: "#141417", flexShrink: 0, alignSelf: "center", opacity: contentFade }}>
            {shotAsset && shotAsset.url ? (
              <img src={shotAsset.url} style={{ width: "100%", height: "100%", objectFit: "cover", display: "block" }} />
            ) : (
              <div style={{ width: "100%", height: "100%", display: "flex", alignItems: "center", justifyContent: "center", color: "#9CA3AF", fontSize: 18, fontFamily: fontStack(C.bodyFont) }}>
                assets.screenshot
              </div>
            )}
          </div>
        )}
      </div>

      {lightWashU > 0.01 && (
        <div style={{ ...A, inset: 0, opacity: lightWashU, background: `linear-gradient(180deg, ${C.sunriseLight} 0%, ${C.sunriseWarm} 100%)` }} />
      )}
    </div>
  );
}
