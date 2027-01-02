export default function Graphic({ time, frame, fps, width, height }) {
  // === CONFIG (edit only this block to reuse for another topic) ===
  const CONFIG = {
    fontFamily: "Inter",
    orientation: "auto", // "auto" | "horizontal" | "vertical"
    duration: 4.2,
    cardWidth: 360,
    cardHeight: 92,
    borderRadius: 24,
    sides: [
      {
        theme: "light", // "light" | "dark"
        accent: "#D8A673",
        draft: "I wanted to say", // up to about 40 characters fit on the card
        final: "See you soon",
        typeStart: 0.25,
        typeEnd: 1.15,
        pauseEnd: 1.65,
        deleteEnd: 2.25,
        finalStart: 2.45,
        finalEnd: 3.15,
        sendAt: 3.45,
        sendDuration: 0.35,
        // Four corner points [x, y] as fractions of (width, height), keyframed by time (s)
        // Leave empty to auto-place inside the safe zone of half A.
        corners: [],
      },
      {
        theme: "dark",
        accent: "#6F97B8",
        draft: "Never mind then",
        final: "I am here",
        typeStart: 0.55,
        typeEnd: 1.45,
        pauseEnd: 1.95,
        deleteEnd: 2.55,
        finalStart: 2.75,
        finalEnd: 3.35,
        sendAt: 3.65,
        sendDuration: 0.35,
        corners: [],
      },
    ],
  };
  // ================================================================

  const isVertical =
    CONFIG.orientation === "vertical" ||
    (CONFIG.orientation === "auto" && height > width);
  const tSafe = Math.max(0, Math.min(CONFIG.duration, time));
  const safeFps = fps > 0 ? fps : 25;
  const cw = CONFIG.cardWidth;
  const ch = CONFIG.cardHeight;

  const clamp01 = (v) => Math.max(0, Math.min(1, v));
  const easeOutCubic = (x) => 1 - Math.pow(1 - x, 3);

  // Solve 8x8 linear system purely (no array index mutation) for exact quad homography
  const solve8 = (A, b) => {
    let M = A.map((row, i) => row.concat([b[i]]));
    for (let col = 0; col < 8; col++) {
      let piv = col;
      for (let r = col + 1; r < 8; r++) {
        if (Math.abs(M[r][col]) > Math.abs(M[piv][col])) piv = r;
      }
      const swapped = M.map((row, i) => (i === col ? M[piv] : i === piv ? M[col] : row));
      const div = Math.abs(swapped[col][col]) < 1e-10 ? 1e-10 : swapped[col][col];
      const pivRow = swapped[col].map((v) => v / div);
      M = swapped.map((row, r) => {
        if (r === col) return pivRow;
        const factor = row[col];
        return row.map((v, j) => v - factor * pivRow[j]);
      });
    }
    return M.map((row) => row[8]);
  };

  const quadToMatrix3d = (srcW, srcH, dst) => {
    const s = [
      [0, 0],
      [srcW, 0],
      [srcW, srcH],
      [0, srcH],
    ];
    const d = [dst.tl, dst.tr, dst.br, dst.bl];
    const A = [];
    const b = [];
    for (let i = 0; i < 4; i++) {
      const [sx, sy] = s[i];
      const [dx, dy] = d[i];
      A.push([sx, sy, 1, 0, 0, 0, -dx * sx, -dx * sy]);
      b.push(dx);
      A.push([0, 0, 0, sx, sy, 1, -dy * sx, -dy * sy]);
      b.push(dy);
    }
    const h = solve8(A, b);
    // Column-major CSS matrix3d for 2D projective transform
    return `matrix3d(${[
      h[0], h[3], 0, h[6],
      h[1], h[4], 0, h[7],
      0,    0,    1, 0,
      h[2], h[5], 0, 1,
    ]
      .map((n) => n.toFixed(6))
      .join(",")})`;
  };

  const defaultQuad = (index) => {
    const unit = Math.min(width, height);
    const qw = unit * (isVertical ? 0.74 : 0.36);
    const qh = qw * (ch / cw);
    // Respect 9:16 safe area (8%..86% width, 12%..78% height)
    const cx = isVertical
      ? width * 0.47
      : index === 0
        ? width * 0.27
        : width * 0.73;
    const cy = isVertical
      ? index === 0
        ? height * 0.33
        : height * 0.63
      : height * 0.56;
    const x0 = cx - qw / 2;
    const x1 = cx + qw / 2;
    const y0 = cy - qh / 2;
    const y1 = cy + qh / 2;
    return {
      tl: [x0, y0],
      tr: [x1, y0],
      br: [x1, y1],
      bl: [x0, y1],
    };
  };

  const interpQuad = (kfs, t, index) => {
    if (!kfs || kfs.length === 0) return defaultQuad(index);
    const toPx = (pt) => [pt[0] * width, pt[1] * height];
    if (kfs.length === 1 || t <= kfs[0].at) {
      const k = kfs[0];
      return { tl: toPx(k.tl), tr: toPx(k.tr), br: toPx(k.br), bl: toPx(k.bl) };
    }
    const last = kfs[kfs.length - 1];
    if (t >= last.at) {
      return { tl: toPx(last.tl), tr: toPx(last.tr), br: toPx(last.br), bl: toPx(last.bl) };
    }
    for (let i = 0; i < kfs.length - 1; i++) {
      const a = kfs[i];
      const b = kfs[i + 1];
      if (t >= a.at && t <= b.at) {
        const u = clamp01((t - a.at) / Math.max(0.001, b.at - a.at));
        const lerp = (pa, pb) => [
          (pa[0] + (pb[0] - pa[0]) * u) * width,
          (pa[1] + (pb[1] - pa[1]) * u) * height,
        ];
        return {
          tl: lerp(a.tl, b.tl),
          tr: lerp(a.tr, b.tr),
          br: lerp(a.br, b.br),
          bl: lerp(a.bl, b.bl),
        };
      }
    }
    return defaultQuad(index);
  };

  // Monotonic gentle cadence for human-feeling typing (slightly uneven, brief word-gap feel)
  const humanTypeCount = (text, p) => {
    if (p <= 0) return 0;
    if (p >= 1) return text.length;
    const warped = clamp01(p + 0.04 * Math.sin(p * Math.PI * 3));
    return Math.max(1, Math.min(text.length, Math.round(warped * text.length)));
  };

  // Human backspace: 1-2 slow taps, tiny hold latency, then accelerating sweep to empty
  const humanDeleteKeep = (len, p) => {
    if (p <= 0) return len;
    if (p >= 1) return 0;
    if (len <= 2) return p < 0.5 ? len : 0;
    if (p < 0.16) return Math.max(0, len - 1);
    if (p < 0.28) return Math.max(0, len - 2);
    const sweep = clamp01((p - 0.28) / 0.72);
    const removed = 2 + Math.round(Math.pow(sweep, 1.45) * (len - 2));
    return Math.max(0, len - removed);
  };

  const typingState = (side, t) => {
    const draft = String(side.draft || "");
    const fin = String(side.final || "");
    let text = "";
    let showCaret = false;
    let isSending = false;
    let sendP = 0;

    if (t < side.typeStart) {
      text = "";
      showCaret = true;
    } else if (t <= side.typeEnd) {
      const p = clamp01((t - side.typeStart) / Math.max(0.05, side.typeEnd - side.typeStart));
      text = draft.slice(0, humanTypeCount(draft, p));
      showCaret = true;
    } else if (t <= side.pauseEnd) {
      text = draft;
      showCaret = Math.floor((t - side.typeEnd) * 2.2) % 2 === 0;
    } else if (t <= side.deleteEnd) {
      const p = clamp01((t - side.pauseEnd) / Math.max(0.05, side.deleteEnd - side.pauseEnd));
      text = draft.slice(0, humanDeleteKeep(draft.length, p));
      showCaret = true;
    } else if (t < side.finalStart) {
      text = "";
      showCaret = true;
    } else if (t <= side.finalEnd) {
      const p = clamp01((t - side.finalStart) / Math.max(0.05, side.finalEnd - side.finalStart));
      text = fin.slice(0, humanTypeCount(fin, p));
      showCaret = true;
    } else if (t < side.sendAt) {
      text = fin;
      showCaret = Math.floor((t - side.finalEnd) * 2.2) % 2 === 0;
    } else {
      text = fin;
      isSending = true;
      sendP = easeOutCubic(clamp01((t - side.sendAt) / Math.max(0.08, side.sendDuration)));
      showCaret = false;
    }
    return { text, showCaret, isSending, sendP };
  };

  return (
    <div
      style={{
        position: "relative",
        width,
        height,
        overflow: "hidden",
        background: "transparent",
        fontFamily: `"${CONFIG.fontFamily}", "Inter", sans-serif`,
      }}
    >
      {CONFIG.sides.map((side, idx) => {
        const quad = interpQuad(side.corners, tSafe, idx);
        const mtx = quadToMatrix3d(cw, ch, quad);
        const st = typingState(side, tSafe);
        const isDark = side.theme === "dark";
        const bg = isDark ? "rgba(18, 20, 24, 0.88)" : "rgba(248, 247, 244, 0.92)";
        const ink = isDark ? "#F4F2EE" : "#15171C";
        const borderCol = isDark ? "rgba(255,255,255,0.16)" : "rgba(0,0,0,0.12)";
        const caretCol = side.accent || "#6F97B8";
        const sendBg = st.isSending
          ? side.accent
          : isDark
            ? "rgba(255,255,255,0.14)"
            : "rgba(0,0,0,0.08)";
        const sentFade = st.isSending ? Math.max(0, 1 - Math.max(0, (tSafe - (side.sendAt + 0.45)) / 0.3)) : 1;
        const enterP = easeOutCubic(clamp01((tSafe - Math.max(0, side.typeStart - 0.18)) / 0.24));
        const longest = Math.max(String(side.draft || "").length, String(side.final || "").length, 10);
        const availW = cw - 90;
        const fontSize = Math.round(Math.min(cw * 0.082, Math.max(12, availW / (longest * 0.52))));
        const sendShiftY = st.isSending ? -14 * st.sendP : 0;

        return (
          <div
            key={`half-${idx}`}
            style={{
              position: "absolute",
              left: 0,
              top: 0,
              width: cw,
              height: ch,
              transformOrigin: "0 0",
              transform: mtx,
              opacity: enterP * sentFade,
            }}
          >
            <div
              style={{
                position: "relative",
                width: "100%",
                height: "100%",
                borderRadius: CONFIG.borderRadius,
                background: bg,
                border: `1px solid ${borderCol}`,
                boxShadow: "0 12px 32px rgba(0,0,0,0.28)",
                display: "flex",
                alignItems: "center",
                justifyContent: "space-between",
                padding: "0 14px 0 20px",
                boxSizing: "border-box",
                transform: `translateY(${sendShiftY}px)`,
              }}
            >
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  flex: 1,
                  minWidth: 0,
                  color: ink,
                  fontSize,
                  fontWeight: 500,
                  letterSpacing: "-0.01em",
                  whiteSpace: "nowrap",
                  overflow: "hidden",
                }}
              >
                <span>{st.text}</span>
                {st.showCaret && (
                  <span
                    style={{
                      display: "inline-block",
                      width: 2.5,
                      height: fontSize * 1.12,
                      marginLeft: 2,
                      borderRadius: 2,
                      background: caretCol,
                    }}
                  />
                )}
              </div>

              {/* Neutral circular send button pulsing with accent color on send */}
              <div
                style={{
                  width: 40,
                  height: 40,
                  borderRadius: "50%",
                  background: sendBg,
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "center",
                  marginLeft: 12,
                  flexShrink: 0,
                  transform: `scale(${st.isSending ? 1 + 0.14 * Math.sin(st.sendP * Math.PI) : 1})`,
                }}
              >
                <svg width={18} height={18} viewBox="0 0 24 24" fill="none">
                  <path
                    d="M5 12h14M13 6l6 6-6 6"
                    stroke={st.isSending ? "#FFFFFF" : ink}
                    style={{ strokeWidth: 2.4, strokeLinecap: "round", strokeLinejoin: "round" }}
                  />
                </svg>
              </div>
            </div>
          </div>
        );
      })}
    </div>
  );
}
