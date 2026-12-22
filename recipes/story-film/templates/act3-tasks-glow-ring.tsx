// size: 1920x1080 (adapts to 1080x1920)
// Story Launch Film — Act 3 Bright World:
// 1) Full-width Agent Task Feed (>=75% width) with camera pushing in and tracking each row as it ticks to Ready
// 2) Soft Iridescent Glow Ring on pure white (#fbf9fc) with generous margins (zero blur clipping at 16:9 & 9:16)
//    + 3 blooming real product UI cards + match-cut tagline ("All of it ready." -> "None of it locked.")
// 3) Click & Result product demo (Rule 3) with camera following cursor (Rule 4)
// Edit CONFIG only. Times are seconds from the start of THIS clip.
// Assets (optional): screen1, screen2, screen3, screen4 = real screenshots of the product interface.

export default function Graphic({ time, width, height, assets }) {
  const CONFIG = {
    font: 'Plus Jakarta Sans',
    brandName: 'YourApp',
    workspaceMeta: 'Local Mac Agent · Live Timeline',
    feedHeading: 'Recent agent edits',
    readyCountSuffix: 'ready',
    workingPill: 'Agent working...',
    applyButtonIdle: 'Apply agent edit',
    applyButtonDone: '✓ Applied to live timeline',
    accent: '#fdb064',
    // Glow ring stops (set to null to auto-derive a monochrome/harmonious ring from CONFIG.accent)
    ringColors: ['#fd709a', '#d896ff', '#7be9ff', '#a78bfa', '#ff7eb3'],
    buttonBg: '#111113',
    statusActiveColor: '#16a34a',
    statusPendingColor: '#f59e0b',
    // Section times inside this 15.40s clip (starts at 50.40s global):
    tasksEnd: 5.10,       // 50.40 -> 55.50s: full-width task list tracking each tick
    ringEnd: 12.70,       // 55.50 -> 63.10s: iridescent glow ring + 3 blooming UI cards + match-cut tagline
    // Tasks ticking to Ready on exact voice beats:
    tasks: [
      { title: 'Cut dead air & retakes', sub: '14 pauses removed · zero mid-word cuts', readyAt: 1.15, pill: 'Rough cut ready' },
      { title: 'Sync word-timed captions', sub: 'On-device whisper.cpp · word-pop preset', readyAt: 2.25, pill: 'Captions timed' },
      { title: 'Match colour & loudness', sub: 'Reference grade fitted · -14.0 LUFS mix', readyAt: 3.30, pill: 'Grade matched' },
      { title: 'Editable Metal timeline', sub: 'project.json synced · 60 fps live canvas', readyAt: 4.15, pill: 'Ready to review' },
    ],
    // 3 blooming cards inside the iridescent glow ring (exact voice onsets!):
    cards: [
      { start: 5.10, end: 6.72, label: 'The rough cut', status: 'Done', asset: 'screen1', note: 'Multi-track cut · zero mid-word joins' },
      { start: 6.72, end: 8.45, label: 'The captions', status: 'Timed', asset: 'screen4', note: 'Word-level sync · editable keyframes' },
      { start: 8.45, end: 10.55, label: 'The grade', status: 'Matched', asset: 'screen3', note: 'Reference colour + motion presets' },
    ],
    // Match-cut tagline inside glow ring (Rule 5):
    readyLineAt: 10.55,
    readyLine: 'All of it ready.',
    lockedLineAt: 11.65,
    lockedLine: 'None of it locked.',
    ringExpandAt: 12.25,
    // Click -> Result demo (Rule 3 & Rule 4 camera follows cursor):
    clickAt: 13.75,
  };

  const C = CONFIG;
  const A = { position: 'absolute' };
  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const easeOut = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const easeInOut = (x) => {
    const t = clamp(x);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };
  const backOut = (x) => {
    const t = clamp(x);
    const c1 = 1.4;
    const c3 = c1 + 1;
    return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2);
  };
  const s = Math.min(width / 1920, height / 1080);
  const isTall = height > width;
  const parseHex = (hex) => {
    const h = (hex || '#000000').replace('#', '');
    const full = h.length === 3 ? h.split('').map((c) => c + c).join('') : h;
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
  const withAlpha = (hex, a) => {
    const [r, g, b] = parseHex(hex);
    return `rgba(${r},${g},${b},${clamp(a).toFixed(3)})`;
  };
  const liveDotColor = mixHex(C.statusActiveColor, '#ffffff', 0.14);
  const pendingBorder = mixHex(C.statusPendingColor, '#ffffff', 0.55);
  const pendingPillBg = mixHex(C.statusPendingColor, '#ffffff', 0.80);
  const pendingPillInk = mixHex(C.statusPendingColor, '#000000', 0.40);
  const pendingCircleBg = withAlpha(C.statusPendingColor, 0.15);
  const ringStopsOuter = C.ringColors && C.ringColors.length >= 2
    ? [...C.ringColors, C.ringColors[2] || C.ringColors[0], C.ringColors[0]]
    : [
        C.accent,
        mixHex(C.accent, '#ffffff', 0.35),
        mixHex(C.accent, '#ffffff', 0.62),
        mixHex(C.accent, '#000000', 0.12),
        mixHex(C.accent, '#ffffff', 0.25),
        C.accent,
      ];
  const ringStopsMid = C.ringColors && C.ringColors.length >= 2
    ? [
        mixHex(C.ringColors[2] || C.ringColors[0], '#ffffff', 0.08),
        mixHex(C.ringColors[1] || C.ringColors[0], '#000000', 0.05),
        C.ringColors[0],
        C.ringColors[2] || C.ringColors[0],
        C.ringColors[3] || C.ringColors[1] || C.ringColors[0],
        mixHex(C.ringColors[2] || C.ringColors[0], '#ffffff', 0.08),
      ]
    : [
        mixHex(C.accent, '#ffffff', 0.48),
        C.accent,
        mixHex(C.accent, '#000000', 0.16),
        mixHex(C.accent, '#ffffff', 0.32),
        C.accent,
        mixHex(C.accent, '#ffffff', 0.48),
      ];

  // SECTION 1: Full-Width Bright Agent Task Feed — >=75% width, camera pushes in & follows each tick row to row
  if (time < C.tasksEnd) {
    const push = 1.05 + 0.13 * easeInOut(time / C.tasksEnd);

    // Smooth camera row-tracker: glides from row 0 -> row 1 -> row 2 -> row 3 landing right on each tick
    let focusRow = 0;
    for (let i = 1; i < C.tasks.length; i++) {
      const targetAt = C.tasks[i].readyAt;
      // Start gliding 0.52s before the next row ticks so camera arrives right as the tick lands
      focusRow += easeInOut((time - (targetAt - 0.52)) / 0.52);
    }

    const rowPitch = (isTall ? 156 : 148) * s;
    // Vertically center the active ticking row in the frame
    const trackY = (1.35 - focusRow) * rowPitch * 0.65;
    const listW = width * (isTall ? 0.86 : 0.74); // with push 1.05..1.18 -> fills ~78%..88% of screen width!
    const estListH = 660 * s;

    return (
      <div style={{
        ...A,
        inset: 0,
        width,
        height,
        background: '#fbf9fc',
        overflow: 'hidden',
        fontFamily: 'Inter, sans-serif',
      }}>
        {/* Subtle accent ambient top-right light wash */}
        <div style={{
          ...A,
          inset: 0,
          background: `radial-gradient(ellipse 70% 60% at 85% 15%, ${withAlpha(C.accent, 0.12)} 0%, transparent 65%)`,
          pointerEvents: 'none',
        }} />

        <div style={{
          ...A,
          left: (width - listW) * 0.5,
          top: (height - estListH) * 0.5 + trackY,
          width: listW,
          transform: `scale(${push})`,
          transformOrigin: 'center center',
        }}>
          {/* Clean minimal workspace header */}
          <div style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            marginBottom: 28 * s,
            padding: `0 ${6 * s}px`,
          }}>
            <div>
              <div style={{ display: 'flex', alignItems: 'center', gap: `${10 * s}px`, marginBottom: 8 * s }}>
                <div style={{ width: 11 * s, height: 11 * s, borderRadius: '50%', background: liveDotColor }} />
                <span style={{ fontSize: 17 * s, fontWeight: 600, color: '#71717a', letterSpacing: '0.02em' }}>
                  {C.brandName} · {C.workspaceMeta}
                </span>
              </div>
              <div style={{
                fontFamily: `${C.font}, Inter, sans-serif`,
                fontSize: Math.round(44 * s),
                fontWeight: 700,
                letterSpacing: '-0.03em',
                color: '#111113',
              }}>
                {C.feedHeading}
              </div>
            </div>
            <div style={{
              fontFamily: 'JetBrains Mono, Inter, sans-serif',
              fontSize: 16 * s,
              fontWeight: 600,
              color: '#52525b',
              padding: `${8 * s}px ${16 * s}px`,
              borderRadius: 999,
              background: '#f1f0f5',
              whiteSpace: 'nowrap',
            }}>
              {C.tasks.filter((tk) => time >= tk.readyAt).length} / {C.tasks.length} {C.readyCountSuffix}
            </div>
          </div>

          {/* 4 large crisp rows filling >=75% width */}
          <div style={{ display: 'flex', flexDirection: 'column', gap: `${20 * s}px` }}>
            {C.tasks.map((task, idx) => {
              const isReady = time >= task.readyAt;
              const flipU = isReady ? backOut((time - task.readyAt) / 0.28) : 0;
              const distFromFocus = Math.abs(idx - focusRow);
              const focusWeight = clamp(1 - distFromFocus * 0.65);
              const spinDeg = time * 260;

              return (
                <div
                  key={idx}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    padding: `${26 * s}px ${32 * s}px`,
                    borderRadius: 20 * s,
                    background: '#ffffff',
                    border: `${2 * s}px solid ${isReady ? (focusWeight > 0.5 ? '#18181b' : '#e4e4e7') : pendingBorder}`,
                    boxShadow: focusWeight > 0.4
                      ? `0 ${18 * s}px ${44 * s}px rgba(17,17,19,${0.06 + 0.06 * focusWeight})`
                      : `0 ${4 * s}px ${14 * s}px rgba(0,0,0,0.03)`,
                    transform: `scale(${0.985 + 0.025 * focusWeight})`,
                    opacity: 0.72 + 0.28 * focusWeight,
                  }}
                >
                  <div style={{ display: 'flex', alignItems: 'center', gap: `${22 * s}px`, minWidth: 0 }}>
                    {/* Status circle: amber spinner -> crisp dark check */}
                    <div style={{
                      width: 44 * s,
                      height: 44 * s,
                      minWidth: 44 * s,
                      borderRadius: '50%',
                      background: isReady ? C.buttonBg : pendingCircleBg,
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'center',
                      transform: isReady ? `scale(${0.82 + 0.18 * flipU})` : 'none',
                    }}>
                      {isReady ? (
                        <svg width={22 * s} height={22 * s} viewBox="0 0 20 20" fill="none" stroke="#ffffff" strokeWidth="2.8" strokeLinecap="round" strokeLinejoin="round">
                          <polyline points="4,10 8,14 16,6" />
                        </svg>
                      ) : (
                        <svg width={22 * s} height={22 * s} viewBox="0 0 20 20" style={{ transform: `rotate(${spinDeg}deg)` }}>
                          <circle cx="10" cy="10" r="7" fill="none" stroke={C.statusPendingColor} strokeWidth="2.6" strokeDasharray="24 18" strokeLinecap="round" />
                        </svg>
                      )}
                    </div>
                    <div style={{ minWidth: 0 }}>
                      <div style={{
                        fontSize: Math.round((isTall ? 26 : 30) * s),
                        fontWeight: 700,
                        color: '#111113',
                        letterSpacing: '-0.02em',
                        whiteSpace: 'nowrap',
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                      }}>
                        {task.title}
                      </div>
                      <div style={{
                        fontSize: Math.round((isTall ? 17 : 19) * s),
                        color: '#71717a',
                        marginTop: 5 * s,
                        whiteSpace: 'nowrap',
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                      }}>
                        {task.sub}
                      </div>
                    </div>
                  </div>

                  {/* Right status pill: "Working..." -> crisp dark Ready pill */}
                  <div style={{
                    padding: `${11 * s}px ${22 * s}px`,
                    borderRadius: 999,
                    background: isReady ? C.buttonBg : pendingPillBg,
                    color: isReady ? '#ffffff' : pendingPillInk,
                    fontSize: Math.round((isTall ? 16 : 18) * s),
                    fontWeight: 600,
                    whiteSpace: 'nowrap',
                    marginLeft: 20 * s,
                    transform: isReady ? `scale(${0.88 + 0.12 * flipU})` : 'none',
                  }}>
                    {isReady ? task.pill : C.workingPill}
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      </div>
    );
  }

  // SECTION 2: Soft Iridescent Glow Ring on pure white (#fbf9fc) + 3 blooming UI cards + match-cut tagline
  // Drawn on full-frame inset:0 layers with smooth Gaussian radial masks (no CSS filter:blur box),
  // so the glow fades smoothly to #fbf9fc on every side and never clips at any expansion size or aspect ratio.
  if (time < C.ringEnd) {
    const rt = time - C.tasksEnd;
    const expandU = easeInOut((time - C.ringExpandAt) / (C.ringEnd - C.ringExpandAt));
    const minDim = Math.min(width, height);
    const scaleR = 1 + 0.022 * Math.sin(rt * 2.2) + expandU * 2.05;
    // Resting radius = 32% of minDim (~346px at 1080p) so outer Gaussian halo stays well inside 540px half-frame
    const baseR = minDim * 0.32 * scaleR;
    const ringRot = rt * 22;

    const makeRingMask = (peakR, innerSpread, outerSpread) => {
      const stops = [];
      const steps = 12;
      for (let i = 0; i <= steps; i++) {
        const u = i / steps;
        const r = Math.max(0, peakR - (1 - u) * innerSpread * 2.4);
        const z = (1 - u) * 2.4;
        const a = i === 0 ? 0 : Math.exp(-0.5 * z * z);
        stops.push(`rgba(0,0,0,${a.toFixed(3)}) ${r.toFixed(1)}px`);
      }
      for (let i = 1; i <= steps; i++) {
        const u = i / steps;
        const r = peakR + u * outerSpread * 2.5;
        const z = u * 2.5;
        const a = i === steps ? 0 : Math.exp(-0.5 * z * z);
        stops.push(`rgba(0,0,0,${a.toFixed(3)}) ${r.toFixed(1)}px`);
      }
      return `radial-gradient(circle at 50% 50%, ${stops.join(', ')})`;
    };

    const outerMask = makeRingMask(baseR * 0.96, baseR * 0.145, baseR * 0.165);
    const midMask = makeRingMask(baseR * 0.90, baseR * 0.088, baseR * 0.098);
    const ringOpacity = 1 - expandU * 0.90;

    let activeCard = null;
    for (let i = 0; i < C.cards.length; i++) {
      if (time >= C.cards[i].start && time < C.cards[i].end) {
        activeCard = C.cards[i];
        break;
      }
    }

    const inTagline = time >= C.readyLineAt;
    const swapU = easeInOut((time - C.lockedLineAt) / 0.24);

    return (
      <div style={{ ...A, inset: 0, width, height, background: '#fbf9fc', overflow: 'hidden' }}>
        {/* Layered organic soft iridescent glow ring on full-frame layers — zero blur-box clipping at any scale */}
        <div style={{
          ...A,
          inset: 0,
          opacity: ringOpacity,
          pointerEvents: 'none',
        }}>
          {/* Outer halo */}
          <div style={{
            ...A,
            inset: 0,
            background: `conic-gradient(from ${ringRot.toFixed(2)}deg at 50% 50%, ${ringStopsOuter.join(', ')})`,
            WebkitMaskImage: outerMask,
            maskImage: outerMask,
            opacity: 0.62,
          }} />
          {/* Mid vivid ring */}
          <div style={{
            ...A,
            inset: 0,
            background: `conic-gradient(from ${(ringRot + 110).toFixed(2)}deg at 50% 50%, ${ringStopsMid.join(', ')})`,
            WebkitMaskImage: midMask,
            maskImage: midMask,
            opacity: 0.86,
          }} />
        </div>

        {/* Blooming real product UI cards cleanly nested inside the bright white glow ring */}
        {activeCard ? (() => {
          const cu = clamp((time - activeCard.start) / 0.34);
          const pop = backOut(cu);
          const drift = 1.0 + 0.05 * clamp((time - activeCard.start) / (activeCard.end - activeCard.start));
          const cardW = isTall ? width * 0.56 : width * 0.285;
          const cardImg = assets && assets[activeCard.asset];

          return (
            <div style={{
              ...A,
              left: '50%',
              top: '50%',
              width: cardW,
              transform: `translate(-50%, -50%) scale(${(0.76 + 0.24 * pop) * drift})`,
              opacity: easeOut(cu),
              background: '#ffffff',
              borderRadius: 18 * s,
              border: `${1.5 * s}px solid rgba(15,23,42,0.08)`,
              boxShadow: `0 ${20 * s}px ${54 * s}px rgba(15,23,42,0.12)`,
              padding: `${12 * s}px`,
              boxSizing: 'border-box',
              fontFamily: 'Inter, sans-serif',
            }}>
              <div style={{
                padding: `${6 * s}px ${10 * s}px ${12 * s}px`,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: 10 * s,
              }}>
                <div style={{ minWidth: 0, flex: 1 }}>
                  <div style={{ fontSize: 18 * s, fontWeight: 700, color: '#0f172a', letterSpacing: '-0.02em' }}>{activeCard.label}</div>
                  <div style={{ fontSize: 12 * s, color: '#64748b', marginTop: 2 * s }}>{activeCard.note}</div>
                </div>
                <div style={{
                  padding: `${5 * s}px ${12 * s}px`,
                  borderRadius: 999,
                  background: C.buttonBg,
                  color: '#ffffff',
                  fontSize: 13 * s,
                  fontWeight: 600,
                  flexShrink: 0,
                  whiteSpace: 'nowrap',
                }}>
                  {activeCard.status} ✓
                </div>
              </div>
              <div style={{ aspectRatio: '16 / 10.6', borderRadius: 10 * s, background: '#0b0b0e', overflow: 'hidden' }}>
                {cardImg ? <img src={cardImg.url} style={{ width: '100%', height: '100%', objectFit: 'cover' }} /> : null}
              </div>
            </div>
          );
        })() : null}

        {/* Match-cut vertical swap tagline: "All of it ready." -> "None of it locked." (Rule 5) */}
        {inTagline ? (
          <div style={{
            ...A,
            inset: 0,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
          }}>
            <div style={{
              position: 'relative',
              height: 84 * s,
              width: width * 0.72,
              overflow: 'hidden',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              fontFamily: `${C.font}, Inter, sans-serif`,
              fontSize: Math.round(Math.min(54, (isTall ? 740 : 1220) / Math.max(18, Math.max(C.readyLine.length, C.lockedLine.length) * 0.62)) * s),
              fontWeight: 600,
              letterSpacing: '-0.03em',
              color: '#111113',
            }}>
              <div style={{
                ...A,
                opacity: (1 - swapU) * easeOut((time - C.readyLineAt) / 0.18),
                transform: `translateY(${-swapU * 68 * s}px)`,
                whiteSpace: 'nowrap',
              }}>
                {C.readyLine}
              </div>
              {swapU > 0.01 ? (
                <div style={{
                  ...A,
                  opacity: swapU * (1 - expandU),
                  transform: `translateY(${(1 - swapU) * 68 * s}px)`,
                  whiteSpace: 'nowrap',
                }}>
                  {C.lockedLine}
                </div>
              ) : null}
            </div>
          </div>
        ) : null}
      </div>
    );
  }

  // SECTION 3: Real Product Demo — Click, then Result (Rule 3) with Camera Following Cursor (Rule 4)
  const dt = time - C.ringEnd;
  const clicked = time >= C.clickAt;
  const cursorMove = easeInOut(dt / (C.clickAt - C.ringEnd - 0.12));
  const pressAge = clicked ? time - C.clickAt : -1;
  const clickSquash = clicked && pressAge < 0.16 ? 1 - 0.14 * Math.sin((pressAge / 0.16) * Math.PI) : 1;
  const rippleU = clicked ? clamp(pressAge / 0.45) : 0;

  const curX = width * (0.68 - 0.16 * cursorMove);
  const curY = height * (0.72 - 0.18 * cursorMove);

  const camZoom = clicked
    ? 1.24 - 0.14 * easeOut(pressAge / 0.75)
    : 1.08 + 0.16 * cursorMove;
  const camX = clicked
    ? (0.5 - 0.52) * width * (1 - easeOut(pressAge / 0.75)) * 0.25
    : (width * 0.5 - curX) * 0.22 * cursorMove;
  const camY = clicked
    ? (0.5 - 0.54) * height * (1 - easeOut(pressAge / 0.75)) * 0.25
    : (height * 0.5 - curY) * 0.22 * cursorMove;

  const beforeImg = assets && assets.screen2;
  const afterImg = assets && assets.screen1;

  return (
    <div style={{ ...A, inset: 0, width, height, background: '#f5f4f8', overflow: 'hidden' }}>
      <div style={{
        ...A,
        inset: 0,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        transform: `translate(${camX}px, ${camY}px) scale(${camZoom})`,
      }}>
        <div style={{
          width: width * 0.88,
          height: height * 0.86,
          borderRadius: 20 * s,
          overflow: 'hidden',
          boxShadow: `0 ${32 * s}px ${90 * s}px rgba(0,0,0,0.22)`,
          position: 'relative',
          background: '#0d0d10',
        }}>
          {clicked && afterImg ? (
            <img src={afterImg.url} style={{ width: '100%', height: '100%', objectFit: 'cover' }} />
          ) : beforeImg ? (
            <img src={beforeImg.url} style={{ width: '100%', height: '100%', objectFit: 'cover' }} />
          ) : null}

          <div style={{
            ...A,
            left: '50%',
            top: '54%',
            transform: `translate(-50%, -50%) scale(${clickSquash})`,
            padding: `${14 * s}px ${26 * s}px`,
            borderRadius: 999,
            background: clicked ? C.statusActiveColor : C.buttonBg,
            color: '#ffffff',
            fontFamily: 'Inter, sans-serif',
            fontSize: 20 * s,
            fontWeight: 600,
            boxShadow: `0 ${14 * s}px ${36 * s}px rgba(0,0,0,0.45), 0 0 0 ${2 * s}px rgba(255,255,255,0.22)`,
            display: 'flex',
            alignItems: 'center',
            gap: `${10 * s}px`,
            whiteSpace: 'nowrap',
          }}>
            <span>{clicked ? C.applyButtonDone : C.applyButtonIdle}</span>
          </div>

          {clicked && rippleU < 1 ? (
            <div style={{
              ...A,
              left: '50%',
              top: '54%',
              width: (60 + 180 * rippleU) * s,
              height: (60 + 180 * rippleU) * s,
              transform: 'translate(-50%, -50%)',
              borderRadius: '50%',
              border: `${4 * s}px solid ${withAlpha(C.statusActiveColor, 1 - rippleU)}`,
            }} />
          ) : null}
        </div>
      </div>

      {/* Crisp macOS pointer cursor */}
      <svg
        width={42 * s}
        height={42 * s}
        viewBox="0 0 32 32"
        style={{
          ...A,
          left: curX,
          top: curY,
          transform: `scale(${clickSquash})`,
          filter: 'drop-shadow(0 4px 10px rgba(0,0,0,0.45))',
        }}
      >
        <path d="M5 3 L5 25 L11 19.5 L15.5 28.5 L19 26.8 L14.5 18 L22.5 18 Z" fill="#ffffff" stroke="#111113" strokeWidth="2.2" strokeLinejoin="round" />
      </svg>
    </div>
  );
}
