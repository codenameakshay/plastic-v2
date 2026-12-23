// size: 1440x1080 (4:3), 1920x1080 (16:9), or 1080x1920 (9:16)
// Chat story — Scene 2: dynamic chat thread driven entirely by CONFIG.messages (4 to 14 messages of any length).
// Features: bouncy typing dots that morph seamlessly into the incoming bubble, damped spring bubble pops pushing older bubbles upward with weight,
// optional picture messages (assets[msg.image]) and reaction pills, continuous camera tracking keeping the newest bubble at the reading point,
// and a closing camera pull-back revealing the neutral phone frame and quick-reply chips on the punchline.
// Edit CONFIG only. Times are seconds from the start of THIS clip.

import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, width, height, fps = 30, assets }) {
  const CONFIG = {
    brandName: "Plastic",
    accent: "#0F52C7",
    placeholderPrefix: "Reply to ",
    quickReplies: ["Ship it", "One tiny note...", "Muted already"],
    font: "Plus Jakarta Sans",
    // 4 to 14 messages. Everything (bubble sizing, vertical stack, typing dots, camera tracking, pullback timing) follows from this list.
    // Fields: side ('in'|'out'), text, pause (s after previous bubble lands), typing (s of typing dots before morphing, 'in' only),
    // optional image (asset key), optional imageCaption, optional reaction (short badge string like '✓' or '♥').
    messages: [
      { side: "in", text: "your launch cut is graded and ready to ship", pause: 0, typing: 0 },
      { side: "in", text: "trimmed 38 awkward pauses", pause: 0.72, typing: 0.42 },
      { side: "in", text: "kept the good take", pause: 0.36, typing: 0 },
      { side: "in", text: "synced the drop to frame 114", pause: 0.34, typing: 0.34 },
      { side: "out", text: "wait… it's actually done?", pause: 0.70, typing: 0, reaction: "✓" },
      { side: "in", text: "yep, exported at 60fps", pause: 0.42, typing: 0.34 },
      { side: "in", text: "just please don't invite me to the 'quick 5-min notes call'", pause: 0.44, typing: 0.60 },
    ],
    // If true and natural message schedule leaves less than endHold seconds, scales pauses slightly so the joke always has room to breathe.
    autoFitDuration: true,
    endHold: 2.35,
    duration: 7.40,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const easeOutCubic = (u) => 1 - Math.pow(1 - clamp(u, 0, 1), 3);
  const easeOutExpo = (u) => {
    const x = clamp(u, 0, 1);
    return x >= 1 ? 1 : 1 - Math.pow(2, -10 * x);
  };
  const easeInOutCubic = (u) => {
    const x = clamp(u, 0, 1);
    return x < 0.5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2;
  };
  // Damped spring: snappy launch, subtle ~5.5% overshoot, soft landing
  const spring = (dt, freq = 16.5, damp = 0.67) => {
    if (dt <= 0) return 0;
    if (dt > 0.75) return 1;
    const wd = freq * Math.sqrt(1 - damp * damp);
    const env = Math.exp(-damp * freq * dt);
    return 1 - env * (Math.cos(wd * dt) + (damp * freq / wd) * Math.sin(wd * dt));
  };
  // Tighter spring for stack push-up & camera tracking (no dizzy bounce, weighted settle)
  const weightedSlide = (dt, dur = 0.38) => {
    if (dt <= 0) return 0;
    if (dt >= dur) return 1;
    const u = dt / dur;
    return 1 - Math.pow(1 - u, 3.6);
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

  const accentDeep = mixHex(C.accent, "#0A0D14", 0.78);
  const accentSoftBg = mixHex(C.accent, "#FFFFFF", 0.12);
  const isPortrait = height > width;
  const unit = Math.min(width, height);

  // Neutral phone-column layout in "screen-space" coordinates
  // When zoomed in (initial), the thread column fills the whole width so bezels stay completely outside view.
  // On the closing punchline, the camera pulls back so clean left & right bezels frame ~85% of a 4:3 canvas (top edge stays well off-screen!).
  const threadColW = isPortrait ? Math.round(width * 0.90) : Math.round(Math.min(width * 0.96, unit * 1.28));
  const bezelThickness = Math.round(unit * 0.025);
  const outerRim = Math.round(unit * 0.012);
  const sidePad = Math.round(threadColW * 0.058);
  const innerW = threadColW - sidePad * 2;

  // Bold, intimate chat typography scaled to unit so both 4:3/16:9 and phone-sized 9:16 read effortlessly
  const fontSize = Math.round(unit * (isPortrait ? 0.048 : 0.053));
  const lineHeightPx = Math.round(fontSize * 1.25);
  const padX = Math.round(fontSize * 0.58);
  const padY = Math.round(fontSize * 0.36);
  const bubbleRadius = Math.round(fontSize * 0.70);
  const tightCorner = Math.round(fontSize * 0.18);
  const bubbleGap = Math.round(fontSize * 0.48);
  const groupGap = Math.round(fontSize * 0.78);
  const maxBubbleW = Math.round(innerW * 0.77);
  const typingW = Math.round(fontSize * 2.35);
  const typingH = Math.round(lineHeightPx + padY * 2);

  // Deterministic character advance estimator for Plus Jakarta Sans 500
  const charAdvance = (ch) => {
    if (ch === " ") return 0.29;
    if ("iljtfrI1!|.,;:'`’‘".includes(ch)) return 0.31;
    if ("mwMW@%".includes(ch)) return 0.85;
    if ("ABCDEFGHKNOPQRSTUVXYZ".includes(ch)) return 0.67;
    if ("023456789".includes(ch)) return 0.58;
    if ("…—".includes(ch)) return 0.82;
    return 0.555;
  };
  const measureTextW = (str) => {
    let sum = 0;
    for (let i = 0; i < str.length; i++) sum += charAdvance(str[i]);
    return sum * fontSize * 1.02;
  };
  const estimateBubbleBox = (msg) => {
    const hasImage = Boolean(msg.image);
    const imgW = hasImage ? Math.round(Math.min(maxBubbleW - padX * 0.6, innerW * 0.62)) : 0;
    const imgH = hasImage ? Math.round(imgW * 0.62) : 0;
    const text = String(msg.text || "");
    const maxTextW = maxBubbleW - padX * 2;
    let lines = 0;
    let widestLine = 0;
    if (text.trim().length > 0) {
      const words = text.split(/\s+/);
      let curW = 0;
      lines = 1;
      for (let i = 0; i < words.length; i++) {
        const w = words[i];
        const ww = measureTextW(w);
        const spaceW = curW > 0 ? measureTextW(" ") : 0;
        if (curW > 0 && curW + spaceW + ww > maxTextW) {
          widestLine = Math.max(widestLine, curW);
          lines += 1;
          curW = ww;
        } else {
          curW += spaceW + ww;
        }
      }
      widestLine = Math.max(widestLine, curW);
    }
    const textBlockW = text.trim().length > 0 ? Math.min(maxBubbleW, Math.ceil(widestLine + padX * 2 + 10)) : 0;
    const textBlockH = lines > 0 ? lines * lineHeightPx + padY * 2 : 0;
    const boxW = hasImage
      ? Math.max(imgW + Math.round(padX * 0.6), textBlockW)
      : Math.max(Math.round(fontSize * 2.1), textBlockW);
    const boxH = hasImage
      ? imgH + Math.round(padY * 0.8) + (lines > 0 ? textBlockH : Math.round(padY * 0.5))
      : textBlockH;
    return { w: boxW, h: boxH, imgW, imgH, lines };
  };

  // Build deterministic message schedule from CONFIG.messages
  const rawMsgs = Array.isArray(C.messages) && C.messages.length > 0 ? C.messages : [];
  let cursor = 0;
  const rawTimeline = rawMsgs.map((m, i) => {
    const pause = i === 0 ? 0 : Math.max(0.12, Number(m.pause || 0.45));
    const typing = i === 0 || m.side === "out" ? 0 : Math.max(0, Number(m.typing || 0));
    cursor += pause;
    const typingStart = cursor;
    const landAt = cursor + typing;
    cursor = landAt;
    const box = estimateBubbleBox(m);
    return {
      ...m,
      idx: i,
      typingStart,
      landAt,
      hasTyping: typing > 0.04,
      box,
    };
  });

  // Auto-scale timing gently if the user passed 10–14 messages so the final message always gets comfortable reading time
  const totalNatural = cursor;
  const maxAllowedLand = Math.max(0.8, C.duration - C.endHold);
  const timeScale = C.autoFitDuration && totalNatural > maxAllowedLand
    ? maxAllowedLand / totalNatural
    : 1;

  const schedule = rawTimeline.map((item) => ({
    ...item,
    typingStart: item.typingStart * timeScale,
    landAt: item.landAt * timeScale,
    reactionAt: item.reaction ? item.landAt * timeScale + 0.34 : null,
  }));

  const lastMsg = schedule[schedule.length - 1] || { landAt: 4.5, typingStart: 4.0 };
  // Compose bar glides in cleanly right as the 3rd message (index 2) arrives
  const composeAppearAt = schedule.length > 2 ? Math.max(0.3, schedule[2].landAt - 0.14) : 0.6;
  // Closing camera pull-back begins right as the final message lands (revealing bezels + quick replies)
  const pullBackStart = Math.max(0.4, lastMsg.landAt - 0.16);
  const pullBackEnd = Math.min(C.duration - 0.35, pullBackStart + 1.05);

  // MotionBlur active during entry dive settle, fast camera pullback, and the sharpest 0.09s of each bubble pop
  const inEntryBlur = time < 0.22;
  const inPullBackBlur = time >= pullBackStart + 0.04 && time <= pullBackEnd - 0.25;
  const inPopBurst = schedule.some((m, i) => i > 0 && time >= m.landAt && time <= m.landAt + 0.09);
  const blurShutter = inPullBackBlur ? 175 : inEntryBlur ? 160 : inPopBurst ? 110 : 0;
  const blurSamples = inPullBackBlur ? 12 : inEntryBlur ? 10 : inPopBurst ? 6 : 1;

  // Compose & quick-reply bar geometry
  const composeBarH = Math.round(unit * 0.106);
  const quickTrayH = Math.round(unit * 0.175);

  const renderFrame = (t) => {
    // Entry dive momentum carry-over (from Scene 1 dive -> crisp expo-out settle)
    const entryU = clamp(t / 0.30, 0, 1);
    const entryZoom = 1.14 - 0.14 * easeOutExpo(entryU);

    // Closing camera pull-back to reveal neutral phone bezels & quick-reply tray
    const pbRaw = clamp((t - pullBackStart) / Math.max(0.2, pullBackEnd - pullBackStart), 0, 1);
    const pbEase = easeInOutCubic(pbRaw);
    // Anchor camera scale around (50%, 94%) so the bottom compose bar NEVER gets pushed off-screen!
    const restZoom = isPortrait ? 1.04 : 1.05;
    const pulledZoom = isPortrait ? 0.90 : 0.87;
    const camScale = (restZoom * (1 - pbEase) + pulledZoom * pbEase) * entryZoom;

    // Gentle living micro-drift so the frame never feels dead-frozen during reading beats
    const liveDriftY = Math.sin(t * 1.15) * (unit * 0.004) * (1 - pbEase * 0.5);

    // Compose bar rises in smoothly right as message 3 arrives
    const composeU = clamp((t - composeAppearAt) / 0.34, 0, 1);
    const composeEase = easeOutCubic(composeU);

    // Bottom chrome height inside the phone column (always cleanly visible above bottom viewport edge!)
    const activeQuickH = quickTrayH * pbEase;
    const activeComposeH = composeBarH * composeEase;
    const bottomSafeY = height - Math.round(unit * 0.028) - activeQuickH - activeComposeH;

    // Compute exact dynamic height & Y of each message at time `t`
    // Newest active bubble sits comfortably at the reading zone anchor, pushing all previous bubbles UP with weighted ease!
    const items = [];
    let stackHeight = 0;

    for (let i = 0; i < schedule.length; i++) {
      const m = schedule[i];
      const showStart = m.hasTyping ? m.typingStart : m.landAt;
      if (t < showStart) continue;

      const isTypingPhase = m.hasTyping && t < m.landAt;
      const appearDt = t - showStart;
      const landDt = t - m.landAt;

      // Space occupied by this item (smoothly animates from 0 -> typingH -> full box.h so older bubbles slide up smoothly with weight!)
      const gapBefore = i === 0 ? 0 : (schedule[i - 1].side !== m.side ? groupGap : bubbleGap);
      let curH;
      let curW;
      let morphU = 0;

      if (i === 0) {
        curH = m.box.h;
        curW = m.box.w;
        morphU = 1;
      } else if (isTypingPhase) {
        const slideIn = weightedSlide(appearDt, 0.28);
        curH = typingH * slideIn;
        curW = typingW;
        morphU = 0;
      } else if (m.hasTyping) {
        // Fast crisp morph from typing-dots bubble to full message bubble (no text reflow mid-animation!)
        const mSlide = easeOutExpo(clamp(landDt / 0.22, 0, 1));
        curH = typingH + (m.box.h - typingH) * mSlide;
        curW = typingW + (m.box.w - typingW) * mSlide;
        morphU = clamp((landDt - 0.03) / 0.12, 0, 1);
      } else {
        const slideIn = weightedSlide(landDt, 0.34);
        curH = m.box.h * slideIn;
        curW = m.box.w;
        morphU = 1;
      }

      const prevGap = i === 0 ? 0 : gapBefore * weightedSlide(appearDt, 0.28);
      stackHeight += prevGap + curH;
      items.push({
        m,
        isTypingPhase,
        appearDt,
        landDt,
        curH,
        curW,
        morphU,
        gapBefore: prevGap,
      });
    }

    // Position the bottom of the bubble stack:
    // - For Message 1 alone: vertically centered right at the golden reading point (~51%H)!
    // - As bubbles accumulate, the stack bottom settles gracefully just above the compose bar!
    const msg1TargetBottom = Math.round(height * 0.50 + (schedule[0] ? schedule[0].box.h / 2 : 40));
    const threadTargetBottom = Math.round(bottomSafeY - unit * 0.036);
    const secondEnterU = schedule.length > 1
      ? weightedSlide(t - (schedule[1].hasTyping ? schedule[1].typingStart : schedule[1].landAt), 0.45)
      : 0;
    const thirdEnterU = schedule.length > 2
      ? weightedSlide(t - (schedule[2].hasTyping ? schedule[2].typingStart : schedule[2].landAt), 0.45)
      : 0;

    // Smooth progression from centered M1 -> comfortable lower-middle reading zone -> framed above compose bar
    let stackBottomY = msg1TargetBottom
      + (Math.round(height * 0.62) - msg1TargetBottom) * secondEnterU
      + (threadTargetBottom - Math.round(height * 0.62)) * thirdEnterU;

    // Ensure bottom never collides with compose bar once compose bar is visible
    if (composeEase > 0.05) {
      stackBottomY = Math.min(stackBottomY, threadTargetBottom);
    }

    // Assign top Y to each visible item walking downward from (stackBottomY - stackHeight)
    let yCursor = stackBottomY - stackHeight;
    const placed = items.map((it) => {
      yCursor += it.gapBefore;
      const topY = yCursor;
      yCursor += it.curH;
      return { ...it, topY };
    });

    // Phone bezel frame sits around threadColW; top & bottom extend well past viewport so ONLY clean vertical bezels frame the chat!
    const bezelAlpha = clamp(pbRaw * 2.2, 0, 1);
    const phoneOuterW = threadColW + (bezelThickness + outerRim) * 2;
    const phoneLeft = (width - phoneOuterW) / 2;
    const verticalBleed = Math.round(height * 0.45);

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
        {/* Camera group anchored near bottom-center (50%, 98%) so the bottom compose bar stays 100% framed at all zooms */}
        <div
          style={{
            ...A,
            inset: 0,
            transformOrigin: "50% 98%",
            transform: `translate3d(0, ${liveDriftY.toFixed(2)}px, 0) scale(${camScale.toFixed(5)})`,
          }}
        >
          {/* Neutral phone frame left/right edges (revealed smoothly during final pullback) */}
          <div
            style={{
              ...A,
              left: phoneLeft,
              top: -verticalBleed,
              width: phoneOuterW,
              height: height + verticalBleed * 2,
              borderRadius: Math.round(unit * 0.11),
              background: bezelAlpha > 0.01 ? "linear-gradient(90deg, #C7CCD6 0%, #E3E6EC 50%, #C7CCD6 100%)" : "transparent",
              padding: outerRim,
              boxSizing: "border-box",
              boxShadow: bezelAlpha > 0.01 ? `0 20px 60px rgba(15, 23, 42, ${(0.12 * bezelAlpha).toFixed(3)})` : "none",
            }}
          >
            {/* Inner dark bezel */}
            <div
              style={{
                position: "relative",
                width: "100%",
                height: "100%",
                borderRadius: Math.round(unit * 0.10),
                background: bezelAlpha > 0.01 ? `rgba(27, 29, 34, ${bezelAlpha.toFixed(3)})` : "transparent",
                padding: bezelThickness,
                boxSizing: "border-box",
              }}
            >
              {/* Pure white inner chat viewport */}
              <div
                style={{
                  position: "relative",
                  width: "100%",
                  height: "100%",
                  borderRadius: Math.round(unit * 0.082),
                  background: "#FFFFFF",
                  overflow: "hidden",
                }}
              >
                {/* Exact coordinate alignment: compensate for outerRim + bezelThickness padding so top=0 matches canvas y=0 */}
                <div style={{ ...A, left: 0, right: 0, top: verticalBleed - outerRim - bezelThickness, height }}>
                  {/* Messages stack */}
                  {placed.map((it) => {
                    const { m, isTypingPhase, appearDt, landDt, curW, morphU, topY } = it;
                    const isOut = m.side === "out";
                    const popS = m.idx === 0
                      ? 1
                      : (m.hasTyping && !isTypingPhase
                        ? 0.96 + 0.04 * spring(landDt, 18, 0.64)
                        : spring(appearDt, 16.5, 0.66));
                    const popScale = Math.max(0.05, popS);
                    const popOpacity = m.idx === 0 ? 1 : clamp(appearDt / 0.08, 0, 1);

                    const bg = isOut ? C.accent : "#F1F2F6";
                    const fg = isOut ? "#FFFFFF" : "#14161B";
                    // Soft asymmetric rounded bubble corners (clean neutral modern look)
                    const br = isOut
                      ? `${bubbleRadius}px ${bubbleRadius}px ${tightCorner}px ${bubbleRadius}px`
                      : `${bubbleRadius}px ${bubbleRadius}px ${bubbleRadius}px ${tightCorner}px`;

                    // Reaction pill animation
                    const reactDt = m.reactionAt !== null ? t - m.reactionAt : -1;
                    const reactSpring = reactDt > 0 ? spring(reactDt, 20, 0.56) : 0;

                    // Optional picture message asset
                    const picAsset = m.image && assets ? assets[m.image] : null;

                    return (
                      <div
                        key={m.idx}
                        style={{
                          ...A,
                          left: sidePad,
                          right: sidePad,
                          top: Math.round(topY),
                          display: "flex",
                          justifyContent: isOut ? "flex-end" : "flex-start",
                        }}
                      >
                        <div
                          style={{
                            position: "relative",
                            maxWidth: maxBubbleW,
                            width: m.hasTyping ? Math.round(curW) : "auto",
                            minWidth: isTypingPhase ? typingW : Math.round(fontSize * 2.0),
                            borderRadius: br,
                            background: bg,
                            color: fg,
                            padding: m.image ? Math.round(padY * 0.45) : `${padY}px ${padX}px`,
                            boxSizing: "border-box",
                            overflow: m.hasTyping && morphU < 0.99 ? "hidden" : "visible",
                            opacity: popOpacity,
                            transformOrigin: isOut ? "100% 85%" : "0% 85%",
                            transform: `scale(${popScale.toFixed(4)})`,
                            boxShadow: isOut
                              ? `0 6px 20px ${mixHex(C.accent, "#FFFFFF", 0.35)}55`
                              : "0 2px 8px rgba(15, 23, 42, 0.035)",
                          }}
                        >
                          {isTypingPhase ? (
                            /* Lively 3-dot typing indicator */
                            <div
                              style={{
                                height: lineHeightPx,
                                display: "flex",
                                alignItems: "center",
                                justifyContent: "center",
                                gap: Math.round(fontSize * 0.22),
                              }}
                            >
                              {[0, 1, 2].map((d) => {
                                const wave = Math.sin(appearDt * 11.5 - d * 1.15);
                                const dy = -Math.max(0, wave) * Math.round(fontSize * 0.16);
                                const op = 0.35 + 0.55 * (0.5 + 0.5 * wave);
                                const dotD = Math.round(fontSize * 0.24);
                                return (
                                  <div
                                    key={d}
                                    style={{
                                      width: dotD,
                                      height: dotD,
                                      borderRadius: "50%",
                                      background: "#7B8190",
                                      opacity: op,
                                      transform: `translateY(${dy.toFixed(1)}px)`,
                                    }}
                                  />
                                );
                              })}
                            </div>
                          ) : (
                            <div style={{ opacity: morphU, width: m.hasTyping && morphU < 0.99 ? Math.max(0, m.box.w - padX * 2) : "auto" }}>
                              {/* Optional picture message media card */}
                              {m.image ? (
                                <div
                                  style={{
                                    width: "100%",
                                    minWidth: m.box.imgW,
                                    height: m.box.imgH,
                                    borderRadius: Math.round(bubbleRadius * 0.72),
                                    overflow: "hidden",
                                    marginBottom: m.text ? Math.round(padY * 0.55) : 0,
                                    background: `linear-gradient(135deg, ${accentSoftBg} 0%, ${mixHex(C.accent, "#E2E8F0", 0.35)} 100%)`,
                                    display: "flex",
                                    alignItems: "center",
                                    justifyContent: "center",
                                  }}
                                >
                                  {picAsset && picAsset.url ? (
                                    <img
                                      src={picAsset.url}
                                      style={{ width: "100%", height: "100%", objectFit: "cover", display: "block" }}
                                    />
                                  ) : (
                                    <svg width={Math.round(m.box.imgH * 0.36)} height={Math.round(m.box.imgH * 0.36)} viewBox="0 0 48 48">
                                      <rect x="6" y="10" width="36" height="28" rx="6" fill="none" stroke={accentDeep} style={{ strokeWidth: 3 }} />
                                      <circle cx="18" cy="20" r="3.5" fill={C.accent} />
                                      <path d="M10 34L20 24L27 30L33 25L38 34" fill="none" stroke={accentDeep} style={{ strokeWidth: 3, strokeLinecap: "round", strokeLinejoin: "round" }} />
                                    </svg>
                                  )}
                                </div>
                              ) : null}

                              {/* Message text */}
                              {m.text ? (
                                <div
                                  style={{
                                    padding: m.image ? `${Math.round(padY * 0.35)}px ${Math.round(padX * 0.65)}px ${Math.round(padY * 0.55)}px` : 0,
                                    fontSize,
                                    fontWeight: 500,
                                    lineHeight: `${lineHeightPx}px`,
                                    letterSpacing: "-0.015em",
                                    wordBreak: "break-word",
                                  }}
                                >
                                  {m.text}
                                </div>
                              ) : null}
                            </div>
                          )}

                          {/* Optional floating reaction pill */}
                          {m.reaction && reactDt > 0 ? (
                            <div
                              style={{
                                ...A,
                                top: -Math.round(fontSize * 0.46),
                                ...(isOut ? { left: -Math.round(fontSize * 0.30) } : { right: -Math.round(fontSize * 0.30) }),
                                minWidth: Math.round(fontSize * 0.98),
                                height: Math.round(fontSize * 0.98),
                                padding: `0 ${Math.round(fontSize * 0.22)}px`,
                                borderRadius: 999,
                                background: "#FFFFFF",
                                border: `2.5px solid ${mixHex(C.accent, "#E5E7EB", 0.45)}`,
                                boxShadow: "0 4px 14px rgba(15, 23, 42, 0.14)",
                                display: "flex",
                                alignItems: "center",
                                justifyContent: "center",
                                fontSize: Math.round(fontSize * 0.56),
                                fontWeight: 800,
                                color: C.accent,
                                transform: `scale(${Math.max(0.05, reactSpring).toFixed(4)})`,
                                boxSizing: "border-box",
                              }}
                            >
                              {m.reaction}
                            </div>
                          ) : null}
                        </div>
                      </div>
                    );
                  })}

                  {/* Bottom Compose Bar + Quick-Reply Tray (anchored cleanly at bottom=0, with solid white skirt below for zoomed-out margin) */}
                  <div
                    style={{
                      ...A,
                      left: 0,
                      right: 0,
                      bottom: -Math.round(unit * 0.06),
                      paddingBottom: Math.round(unit * 0.06),
                      background: "linear-gradient(180deg, rgba(255,255,255,0) 0%, #FFFFFF 12%, #FFFFFF 100%)",
                      paddingTop: Math.round(unit * 0.018),
                      transform: `translate3d(0, ${((1 - composeEase) * (composeBarH + 80)).toFixed(2)}px, 0)`,
                      opacity: composeEase,
                    }}
                  >
                    {/* Compose input row */}
                    <div
                      style={{
                        display: "flex",
                        alignItems: "center",
                        gap: Math.round(unit * 0.018),
                        padding: `0 ${sidePad}px ${Math.round(unit * 0.022)}px`,
                        boxSizing: "border-box",
                      }}
                    >
                      {/* Attachment button */}
                      <div
                        style={{
                          width: Math.round(composeBarH * 0.72),
                          height: Math.round(composeBarH * 0.72),
                          borderRadius: Math.round(composeBarH * 0.24),
                          background: "#F4F5F8",
                          display: "flex",
                          alignItems: "center",
                          justifyContent: "center",
                          flexShrink: 0,
                        }}
                      >
                        <svg width={Math.round(composeBarH * 0.34)} height={Math.round(composeBarH * 0.34)} viewBox="0 0 24 24">
                          <path d="M12 5V19M5 12H19" fill="none" stroke="#4B5563" style={{ strokeWidth: 2.3, strokeLinecap: "round" }} />
                        </svg>
                      </div>

                      {/* Pill compose field */}
                      <div
                        style={{
                          flex: 1,
                          minWidth: 0,
                          height: Math.round(composeBarH * 0.76),
                          borderRadius: Math.round(composeBarH * 0.38),
                          background: "#F8F9FB",
                          border: "1.5px solid #E5E7EE",
                          display: "flex",
                          alignItems: "center",
                          justifyContent: "space-between",
                          padding: `0 ${Math.round(composeBarH * 0.12)}px 0 ${Math.round(composeBarH * 0.32)}px`,
                          boxSizing: "border-box",
                        }}
                      >
                        <span
                          style={{
                            fontSize: Math.round(fontSize * 0.80),
                            fontWeight: 400,
                            color: "#9CA3AF",
                            whiteSpace: "nowrap",
                            overflow: "hidden",
                            textOverflow: "ellipsis",
                          }}
                        >
                          {C.placeholderPrefix}{C.brandName}
                        </span>
                        {/* Neutral rounded-square send button */}
                        <div
                          style={{
                            width: Math.round(composeBarH * 0.56),
                            height: Math.round(composeBarH * 0.56),
                            borderRadius: Math.round(composeBarH * 0.22),
                            background: C.accent,
                            display: "flex",
                            alignItems: "center",
                            justifyContent: "center",
                            flexShrink: 0,
                            marginLeft: 10,
                          }}
                        >
                          <svg width={Math.round(composeBarH * 0.30)} height={Math.round(composeBarH * 0.30)} viewBox="0 0 24 24">
                            <path d="M12 18V6M7 11L12 6L17 11" fill="none" stroke="#FFFFFF" style={{ strokeWidth: 2.5, strokeLinecap: "round", strokeLinejoin: "round" }} />
                          </svg>
                        </div>
                      </div>
                    </div>

                    {/* Quick-reply suggestion tray + minimal neutral keyboard hint (rises during final pullback) */}
                    {pbEase > 0.01 ? (
                      <div
                        style={{
                          height: Math.round(quickTrayH * pbEase),
                          overflow: "hidden",
                          background: "#F2F3F7",
                          borderTop: "1px solid #E5E7EE",
                          padding: `${Math.round(unit * 0.016)}px ${sidePad}px 0`,
                          boxSizing: "border-box",
                        }}
                      >
                        {/* 3 quick-reply chips (auto-shrink cleanly when longer labels exceed chip width) */}
                        {(() => {
                          const visibleReplies = (C.quickReplies || []).slice(0, 3);
                          const chipGap = Math.round(unit * 0.014);
                          const chipCount = Math.max(1, visibleReplies.length);
                          const baseChipFont = Math.round(fontSize * 0.68);
                          const availChipW = (innerW - chipGap * (chipCount - 1)) / chipCount - 20;
                          const maxChipTextW = visibleReplies.reduce(
                            (mx, lbl) => Math.max(mx, measureTextW(String(lbl || "")) * (baseChipFont / fontSize)),
                            0
                          );
                          const chipFontSize = maxChipTextW > availChipW * 0.86
                            ? Math.max(12, Math.floor(baseChipFont * ((availChipW * 0.86) / maxChipTextW)))
                            : baseChipFont;
                          const chipPadX = chipFontSize < baseChipFont ? 8 : 10;
                          return (
                            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: chipGap }}>
                              {visibleReplies.map((label, qi) => (
                                <div
                                  key={qi}
                                  style={{
                                    flex: 1,
                                    minWidth: 0,
                                    height: Math.round(unit * 0.058),
                                    borderRadius: Math.round(unit * 0.018),
                                    background: "#FFFFFF",
                                    border: "1px solid #E4E6ED",
                                    display: "flex",
                                    alignItems: "center",
                                    justifyContent: "center",
                                    padding: `0 ${chipPadX}px`,
                                    boxSizing: "border-box",
                                    fontSize: chipFontSize,
                                    fontWeight: 500,
                                    color: "#1F2937",
                                  }}
                                >
                                  <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap", maxWidth: "100%", display: "block" }}>
                                    {label}
                                  </span>
                                </div>
                              ))}
                            </div>
                          );
                        })()}
                        {/* Subtle row of neutral blank keycaps below the chips */}
                        <div style={{ display: "flex", gap: Math.round(unit * 0.010), marginTop: Math.round(unit * 0.016) }}>
                          {[0, 1, 2, 3, 4, 5, 6, 7, 8, 9].map((k) => (
                            <div
                              key={k}
                              style={{
                                flex: 1,
                                height: Math.round(unit * 0.056),
                                borderRadius: Math.round(unit * 0.011),
                                background: "#FFFFFF",
                                boxShadow: "0 1px 0 rgba(15, 23, 42, 0.14)",
                              }}
                            />
                          ))}
                        </div>
                      </div>
                    ) : null}
                  </div>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>
    );
  };

  return (
    <div style={{ ...A, inset: 0, width, height, overflow: "hidden" }}>
      <MotionBlur time={time} fps={fps} shutter={blurShutter} samples={blurSamples} render={renderFrame} />
    </div>
  );
}
