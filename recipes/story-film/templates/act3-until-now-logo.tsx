// size: 1920x1080 (adapts to 1080x1920)
// Story Launch Film — Act 2->3 Pivot: Silence, "Until now.", Words -> Neutral Mark (Rule 7), Bright Warm World & App Open:
// 1) Silence on pure black (Rule 9)
// 2) "Until now." holds (Rule 13), then the "o" of "now" grows & squares off into the rounded frame,
//    the "l" stem glides in to cut the bar, and the "." full stop stretches into the play cutout (MotionBlur),
//    locking into the flat single-colour mark in CONFIG.logoPath.
// 3) Warm white bloom erupts into the peach bright world (#fdb064) as a macOS app window opens, workspace chrome
//    settles on a spoken word, the bold wordmark locks beside the mark, and the real product screenshot takes over.
// Edit CONFIG only. Times are seconds from the start of THIS clip.
// Assets (optional): appScreen = real screenshot of the product UI.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, width, height, assets }) {
  const CONFIG = {
    font: 'Plus Jakarta Sans',
    brandName: 'YourApp',
    tagline: 'A new generation of your daily workspace',
    pivotWord1: 'Until',
    pivotWord2: 'now.',
    sidebarItems: ['Home', 'Projects', 'Agent Queue', 'Templates'],
    workspacePrompt: 'Ask the agent to cut dead air, sync captions, and match the grade...',
    promptButton: 'Run',
    // Single flat-colour geometric mark (100x100 viewBox, fill-rule="evenodd"). Replace with your own SVG path.
    logoPath: 'M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z',
    logoColorLight: '#f5f5f7',
    logoColorDark: '#141416',
    accent: '#fdb064',
    windowCream: '#faf6ef',
    // Exact local times inside this 9.65s clip (clip starts at 40.75s global):
    untilAt: 0.95,      // 41.70s global ("Until") — after 0.95s pure silence!
    nowAt: 1.38,        // 42.13s global ("now.")
    isolateAt: 2.15,    // 42.90s global — "o", "l" stem, and "." build the neutral mark
    assembleEnd: 3.95,  // 44.70s global — flat mark locks cleanly at dead center
    bloomAt: 4.75,      // 45.50s global — warm bloom erupts from center
    windowAt: 5.15,     // 45.90s global — bright accent desktop + macOS window opens cleanly
    chromeAt: 5.75,     // 46.50s global — workspace chrome settles on "evolution" (6.54s)
    wordmarkAt: 7.75,   // 48.50s global — mark + bold wordmark land on product name (8.29s)
    screenAt: 8.85,     // 49.60s global — crisp transition into real product UI
    // Exact ink metrics (in em units relative to textAnchor="middle" x=0, baseline y=baseY)
    // measured directly from Chromium's rendered "Until now." in Plus Jakarta Sans 600 (-0.03em tracking).
    glyphMetrics: {
      baseY: 0.35,
      l: { xMin: -0.3426, xMax: -0.2130, yMin: -0.7667, yMax: 0.0019 },
      o: { xMin: 0.5556, xMax: 1.1296, yMin: -0.5630, yMax: 0.0204, sw: 0.1296 },
      dot: { xMin: 2.0185, xMax: 2.1481, yMin: -0.1370, yMax: 0.0019, isSquare: true },
    },
  };

  const C = CONFIG;
  const A = { position: 'absolute' };
  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const lerp = (a, b, u) => a + (b - a) * u;
  const easeOut = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const easeInOut = (x) => {
    const t = clamp(x);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };
  const expoOut = (x) => (clamp(x) >= 1 ? 1 : 1 - Math.pow(2, -10 * clamp(x)));
  const backOut = (x) => {
    const t = clamp(x);
    const c1 = 1.45;
    const c3 = c1 + 1;
    return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2);
  };
  const s = Math.min(width / 1920, height / 1080);
  const isTall = height > width;
  const appScreen = assets && assets.appScreen;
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
  const accentSoft = mixHex(C.accent, '#ffffff', 0.32);
  const bloomTint = mixHex(C.accent, '#ffffff', 0.80);
  const bloomGlow = withAlpha(mixHex(C.accent, '#ffffff', 0.45), 0.95);
  const windowShadowCol = withAlpha(mixHex(C.accent, '#000000', 0.56), 0.28);

  // Flat single-colour mark rendered directly from CONFIG.logoPath (100x100 viewBox)
  const renderMark = (size, color) => (
    <svg width={size} height={size} viewBox="0 0 100 100" style={{ display: 'block', overflow: 'visible' }}>
      <path fill={color} fillRule="evenodd" d={C.logoPath} />
    </svg>
  );

  // Morph the measured '.' ink box (circle or square) smoothly into the exact play cutout of CONFIG.logoPath
  const buildPlayMorphPath = (u, scale100, dotCx, dotCy, dotW, dotH, dotIsSquare) => {
    const hw = dotW * 0.5;
    const hh = dotH * 0.5;
    const p1x = (44.5 - 50) * scale100;
    const p1y = (28.5 - 50) * scale100;
    const p2x = (44.5 - 50) * scale100;
    const p2y = (71.5 - 50) * scale100;
    const p3x = (76.7 - 50) * scale100;
    const p3y = 0;

    // 4 vertices: at u=0 exact bounding box of the real '.' glyph; at u=1 BR & TR converge to play tip p3
    const pts = [
      [lerp(dotCx - hw, p1x, u), lerp(dotCy - hh, p1y, u)], // TL
      [lerp(dotCx - hw, p2x, u), lerp(dotCy + hh, p2y, u)], // BL
      [lerp(dotCx + hw, p3x, u), lerp(dotCy + hh, p3y + 0.02, u)], // BR
      [lerp(dotCx + hw, p3x, u), lerp(dotCy - hh, p3y - 0.02, u)], // TR
    ];

    // At u=0: circle (f=0.5, k=0.55228) or square (f=0.04); at u=1: crisp rounded play corners (f=0.14)
    const f = dotIsSquare ? lerp(0.04, 0.14, u) : lerp(0.5, 0.14, u);
    const k = 0.5522847;
    const n = pts.length;
    const cmds = [];
    for (let i = 0; i < n; i++) {
      const prev = pts[(i + n - 1) % n];
      const curr = pts[i];
      const next = pts[(i + 1) % n];
      const inX = curr[0] + (prev[0] - curr[0]) * f;
      const inY = curr[1] + (prev[1] - curr[1]) * f;
      const outX = curr[0] + (next[0] - curr[0]) * f;
      const outY = curr[1] + (next[1] - curr[1]) * f;
      const c1x = inX + (curr[0] - inX) * k;
      const c1y = inY + (curr[1] - inY) * k;
      const c2x = outX + (curr[0] - outX) * k;
      const c2y = outY + (curr[1] - outY) * k;
      if (i === 0) cmds.push(`M ${inX.toFixed(2)} ${inY.toFixed(2)}`);
      else cmds.push(`L ${inX.toFixed(2)} ${inY.toFixed(2)}`);
      cmds.push(`C ${c1x.toFixed(2)} ${c1y.toFixed(2)} ${c2x.toFixed(2)} ${c2y.toFixed(2)} ${outX.toFixed(2)} ${outY.toFixed(2)}`);
    }
    cmds.push('Z');
    return cmds.join(' ');
  };

  // Phase 1: Pure silence on black (0 -> untilAt)
  if (time < C.untilAt) {
    return <div style={{ ...A, inset: 0, width, height, background: '#000001' }} />;
  }

  // Phase 2: Real "Until now." typography -> on the first frame of the morph (isolateAt), swap seamlessly
  // to measured glyph shapes ("o" -> rounded frame, "l" -> bar cutout, "." -> play cutout) -> warm bloom
  if (time < C.windowAt) {
    const renderPivot = (t) => {
      const untilU = easeOut((t - C.untilAt) / 0.16);
      const nowU = easeOut((t - C.nowAt) / 0.16);
      const isMorphing = t >= C.isolateAt;
      const mt = Math.max(0, t - C.isolateAt);
      const isoU = easeInOut(mt / 0.60);
      const frameU = expoOut(mt / 1.05);
      const barU = expoOut((mt - 0.18) / 1.05);
      const playU = expoOut((mt - 0.34) / 1.10);
      const fillU = easeInOut((mt - 0.68) / 0.65);
      const lockU = easeInOut((t - (C.assembleEnd - 0.35)) / 0.35);
      const bloomU = easeInOut((t - C.bloomAt) / (C.windowAt - C.bloomAt));

      const fontSize = Math.round(108 * s);
      const gm = C.glyphMetrics;
      const baseY = gm.baseY * fontSize;
      const boxFromEm = (g) => {
        const xMin = g.xMin * fontSize;
        const xMax = g.xMax * fontSize;
        const yMin = g.yMin * fontSize;
        const yMax = g.yMax * fontSize;
        return {
          xMin,
          xMax,
          yMin,
          yMax,
          cx: (xMin + xMax) * 0.5,
          cy: (yMin + yMax) * 0.5,
          w: xMax - xMin,
          h: yMax - yMin,
        };
      };
      const lBox = boxFromEm(gm.l);
      const oBox = { ...boxFromEm(gm.o), sw: gm.o.sw * fontSize };
      const dotBox = { ...boxFromEm(gm.dot), isSquare: !!gm.dot.isSquare };
      const fgCol = C.logoColorLight;
      const textStyle = {
        fontFamily: `"${C.font}", Inter, sans-serif`,
        fontSize,
        fontWeight: 600,
        letterSpacing: '-0.03em',
        userSelect: 'none',
      };

      // Exact ink centers of 'l', 'o', and '.' inside the centered SVG coordinate system
      const l0x = lBox.cx;
      const l0y = baseY + lBox.cy;
      const o0x = oBox.cx;
      const o0y = baseY + oBox.cy;
      const d0x = dotBox.cx;
      const d0y = baseY + dotBox.cy;

      const otherOpacity = 1 - easeOut(isoU * 1.65);
      const markPx = Math.round(310 * s);
      const scale100 = 3.1 * s; // 100x100 viewBox -> 310*s px in centered 1:1 pixel SVG coords

      // 1) 'o' -> outer rounded frame [10..90] (80*scale100 square, rx = 22*scale100)
      const oOuterW = lerp(oBox.w, 80 * scale100, frameU);
      const oOuterH = lerp(oBox.h, 80 * scale100, frameU);
      const oCx = lerp(o0x, 0, frameU);
      const oCy = lerp(o0y, 0, frameU);
      const fStrokeW = lerp(oBox.sw, 16 * s, frameU) * (1 - fillU);
      const fStrokeRectW = Math.max(1, oOuterW - fStrokeW);
      const fStrokeRectH = Math.max(1, oOuterH - fStrokeW);
      const fStrokeRx = lerp((oBox.w - oBox.sw) * 0.5, 22 * scale100 - fStrokeW * 0.5, frameU);
      const fStrokeRy = lerp((oBox.h - oBox.sw) * 0.5, 22 * scale100 - fStrokeW * 0.5, frameU);
      const fFillRx = lerp(oBox.w * 0.5, 22 * scale100, frameU);
      const fFillRy = lerp(oBox.h * 0.5, 22 * scale100, frameU);

      // 2) 'l' stem -> vertical bar cutout [29..39]x[28..72]
      const bCx = lerp(l0x, -16 * scale100, barU);
      const bCy = lerp(l0y, 0, barU);
      const bW = lerp(lBox.w, 10 * scale100, barU);
      const bH = lerp(lBox.h, 44 * scale100, barU);
      const bRx = lerp(0, 5 * scale100, barU);

      // 3) '.' full stop -> play shape cutout
      const playD = buildPlayMorphPath(playU, scale100, d0x, d0y, dotBox.w, dotBox.h, dotBox.isSquare);

      // Subtle scale settle once assembled
      const settlePulse = lockU > 0 ? 1 + 0.025 * Math.sin(clamp((t - (C.assembleEnd - 0.35)) / 0.55) * Math.PI) : 1;
      const finalScale = settlePulse * (1 - bloomU * 0.08);
      const halfW = width * 0.5;
      const halfH = height * 0.5;
      const padMask = 0.4;

      return (
        <div style={{ ...A, inset: 0, width, height, background: '#030306', overflow: 'hidden' }}>
          <svg
            width={width}
            height={height}
            viewBox={`${-halfW} ${-halfH} ${width} ${height}`}
            style={{ ...A, inset: 0, display: 'block', overflow: 'visible' }}
          >
            {!isMorphing ? (
              // Real single-element typography until the exact first frame of the morph
              <text x={0} y={baseY} textAnchor="middle" fill={fgCol} style={textStyle}>
                <tspan opacity={untilU}>{C.pivotWord1}</tspan>
                <tspan opacity={nowU}> {C.pivotWord2}</tspan>
              </text>
            ) : (
              <g>
                <defs>
                  {/* Hide only the 3 measured morphing glyphs from the real text so non-morphing letters never jump */}
                  <mask id="until-non-morph-mask">
                    <rect x={-halfW} y={-halfH} width={width} height={height} fill="#ffffff" />
                    <rect x={lBox.xMin - padMask} y={baseY + lBox.yMin - padMask} width={lBox.w + padMask * 2} height={lBox.h + padMask * 2} fill="#000000" />
                    <rect x={oBox.xMin - padMask} y={baseY + oBox.yMin - padMask} width={oBox.w + padMask * 2} height={oBox.h + padMask * 2} fill="#000000" />
                    <rect x={dotBox.xMin - padMask} y={baseY + dotBox.yMin - padMask} width={dotBox.w + padMask * 2} height={dotBox.h + padMask * 2} fill="#000000" />
                  </mask>
                  {/* Cutout mask punches the bar & play shape cleanly through the solid rounded frame as fillU -> 1 */}
                  <mask id="mark-cutout-mask">
                    <rect x={-halfW} y={-halfH} width={width} height={height} fill="#ffffff" />
                    {fillU > 0.01 ? (
                      <g opacity={fillU}>
                        <rect x={bCx - bW / 2} y={bCy - bH / 2} width={bW} height={bH} rx={bRx} fill="#000000" />
                        <path d={playD} fill="#000000" />
                      </g>
                    ) : null}
                  </mask>
                </defs>

                {/* Non-surviving letters ("Unti", "n", "w") receding smoothly from their exact real positions */}
                {otherOpacity > 0.005 ? (
                  <g
                    opacity={otherOpacity}
                    transform={`translate(${o0x.toFixed(2)}, ${o0y.toFixed(2)}) scale(${(1 - isoU * 0.18).toFixed(4)}) translate(${(-o0x).toFixed(2)}, ${(-o0y).toFixed(2)})`}
                  >
                    <text x={0} y={baseY} textAnchor="middle" fill={fgCol} style={textStyle} mask="url(#until-non-morph-mask)">
                      {C.pivotWord1} {C.pivotWord2}
                    </text>
                  </g>
                ) : null}

                {/* Unified vector morph: 'o' -> rounded frame, 'l' stem -> bar cutout, '.' -> play shape cutout */}
                {lockU < 0.995 ? (
                  <g transform={`scale(${finalScale.toFixed(4)})`} opacity={1 - lockU}>
                    {fillU > 0.01 ? (
                      <rect
                        x={oCx - oOuterW / 2}
                        y={oCy - oOuterH / 2}
                        width={oOuterW}
                        height={oOuterH}
                        rx={fFillRx}
                        ry={fFillRy}
                        fill={fgCol}
                        opacity={fillU}
                        mask="url(#mark-cutout-mask)"
                      />
                    ) : null}

                    {fStrokeW > 0.2 ? (
                      <rect
                        x={oCx - fStrokeRectW / 2}
                        y={oCy - fStrokeRectH / 2}
                        width={fStrokeRectW}
                        height={fStrokeRectH}
                        rx={Math.max(0, fStrokeRx)}
                        ry={Math.max(0, fStrokeRy)}
                        fill="none"
                        stroke={fgCol}
                        strokeWidth={fStrokeW}
                      />
                    ) : null}

                    <rect
                      x={bCx - bW / 2}
                      y={bCy - bH / 2}
                      width={bW}
                      height={bH}
                      rx={bRx}
                      fill={fgCol}
                      opacity={1 - fillU}
                    />

                    <path
                      d={playD}
                      fill={fgCol}
                      opacity={1 - fillU}
                    />
                  </g>
                ) : null}
              </g>
            )}
          </svg>

          {/* Exact CONFIG.logoPath flat mark once assembled */}
          {lockU > 0.005 ? (
            <div style={{
              ...A,
              left: '50%',
              top: '50%',
              transform: `translate(-50%, -50%) scale(${finalScale})`,
              opacity: lockU,
            }}>
              {renderMark(markPx, fgCol)}
            </div>
          ) : null}

          {/* Blazing solid-white radial bloom erupting cleanly into the bright warm world */}
          {bloomU > 0.01 ? (
            <div style={{
              ...A,
              left: '50%',
              top: '50%',
              width: Math.max(width, height) * (0.08 + 2.15 * bloomU),
              height: Math.max(width, height) * (0.08 + 2.15 * bloomU),
              transform: 'translate(-50%, -50%)',
              borderRadius: '50%',
              background: `radial-gradient(circle, #ffffff 0%, #ffffff 52%, ${bloomTint} 72%, ${C.accent} 88%, ${withAlpha(C.accent, 0)} 100%)`,
              boxShadow: `0 0 ${120 * s}px ${bloomGlow}`,
              opacity: 1,
              pointerEvents: 'none',
            }} />
          ) : null}

          {/* Crisp flat dark mark pinned on top of the white bloom so it stays locked across the cut */}
          {bloomU > 0.12 ? (
            <div style={{
              ...A,
              left: '50%',
              top: '50%',
              transform: `translate(-50%, -50%) scale(${0.88 + 0.12 * bloomU})`,
              opacity: clamp((bloomU - 0.12) / 0.18),
            }}>
              {renderMark(Math.round(280 * s), C.logoColorDark)}
            </div>
          ) : null}
        </div>
      );
    };

    const inMorph = time >= C.isolateAt + 0.03 && time <= C.isolateAt + 1.30;
    return (
      <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: '#030306' }}>
        {inMorph ? <MotionBlur time={time} fps={60} samples={10} render={renderPivot} /> : renderPivot(time)}
      </div>
    );
  }

  // Phase 3: Warm bright world (#fdb064) -> macOS app window opens, workspace chrome lands on "evolution",
  //          mark + bold wordmark land on product name, then cross-zooms into real product screenshot
  const wt = time - C.windowAt;
  const winU = backOut(wt / 0.55);
  const chromeU = easeInOut((time - C.chromeAt) / 0.78); // lands cleanly at 6.53s ("evolution")
  const wmU = expoOut((time - C.wordmarkAt) / 0.54);     // lands squarely at 8.29s ("Plastic.")
  const scrU = easeInOut((time - C.screenAt) / 0.65);

  const winW = width * (isTall ? 0.90 : 0.84);
  const winH = height * (isTall ? 0.78 : 0.84);
  const camScale = (0.84 + 0.16 * winU) * (1 + 0.06 * chromeU + 0.05 * scrU);

  return (
    <div style={{
      ...A,
      inset: 0,
      width,
      height,
      background: `linear-gradient(135deg, ${C.accent} 0%, ${accentSoft} 100%)`,
      display: 'flex',
      alignItems: 'center',
      justifyContent: 'center',
      overflow: 'hidden',
    }}>
      {/* macOS App Window */}
      <div style={{
        width: winW,
        height: winH,
        borderRadius: 26 * s,
        background: C.windowCream,
        boxShadow: `0 ${36 * s}px ${100 * s}px ${windowShadowCol}, 0 0 0 ${1.5 * s}px rgba(255,255,255,0.7)`,
        transform: `scale(${camScale})`,
        overflow: 'hidden',
        position: 'relative',
      }}>
        {/* macOS traffic-light bar */}
        <div style={{
          ...A,
          top: 0,
          left: 0,
          right: 0,
          height: 64 * s,
          display: 'flex',
          alignItems: 'center',
          gap: `${15 * s}px`,
          padding: `0 ${32 * s}px`,
          zIndex: 5,
        }}>
          {['#ff5f56', '#ffbd2e', '#27c93f'].map((col, i) => (
            <div key={i} style={{ width: 22 * s, height: 22 * s, borderRadius: '50%', background: col }} />
          ))}
        </div>

        {/* Light workspace chrome (sidebar + Home + live chat bar) glides cleanly into view during 5.75->6.53s */}
        {chromeU > 0.01 ? (
          <div style={{
            ...A,
            inset: 0,
            top: 64 * s,
            opacity: chromeU * (1 - scrU),
            transform: `translateY(${(1 - chromeU) * 38 * s}px)`,
            display: 'flex',
            fontFamily: 'Inter, sans-serif',
            pointerEvents: 'none',
          }}>
            {!isTall ? (
              <div style={{
                width: 260 * s,
                borderRight: `${1.5 * s}px solid rgba(20,20,22,0.08)`,
                padding: `${34 * s}px ${28 * s}px`,
                display: 'flex',
                flexDirection: 'column',
                gap: `${18 * s}px`,
                color: '#52525b',
                fontSize: 21 * s,
                fontWeight: 500,
              }}>
                {C.sidebarItems.map((item, idx) => (
                  <div
                    key={idx}
                    style={idx === 0
                      ? { color: '#141416', fontWeight: 700, background: 'rgba(20,20,22,0.06)', padding: `${12 * s}px ${16 * s}px`, borderRadius: 12 * s }
                      : { padding: `${8 * s}px ${16 * s}px` }}
                  >
                    {item}
                  </div>
                ))}
              </div>
            ) : null}
            <div style={{ flex: 1, position: 'relative' }}>
              {/* Bottom workspace prompt bar grounding the bright UI */}
              <div style={{
                ...A,
                left: '50%',
                bottom: 58 * s,
                transform: 'translateX(-50%)',
                width: '78%',
                padding: `${18 * s}px ${24 * s}px`,
                borderRadius: 16 * s,
                background: '#ffffff',
                border: `${1.5 * s}px solid rgba(20,20,22,0.10)`,
                boxShadow: `0 ${12 * s}px ${32 * s}px rgba(20,20,22,0.06)`,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                fontSize: 19 * s,
                color: '#52525b',
              }}>
                <span style={{ whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>{C.workspacePrompt}</span>
                <span style={{
                  padding: `${8 * s}px ${18 * s}px`,
                  borderRadius: 999,
                  background: C.logoColorDark,
                  color: '#ffffff',
                  fontSize: 15 * s,
                  fontWeight: 600,
                  marginLeft: 16 * s,
                  whiteSpace: 'nowrap',
                }}>{C.promptButton}</span>
              </div>
            </div>
          </div>
        ) : null}

        {/* Center Flat Mark + Wordmark reveal */}
        <div style={{
          ...A,
          inset: 0,
          left: !isTall ? 260 * s * chromeU : 0,
          bottom: 90 * s * chromeU,
          display: 'flex',
          flexDirection: 'column',
          alignItems: 'center',
          justifyContent: 'center',
          opacity: 1 - scrU,
          transform: `scale(${1 - scrU * 0.08})`,
        }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: `${28 * s * wmU}px` }}>
            <div>
              {renderMark(Math.round(lerp(270, 196, Math.max(chromeU * 0.55, wmU)) * s), C.logoColorDark)}
            </div>
            {wmU > 0.02 ? (
              <div style={{
                overflow: 'hidden',
                maxWidth: `${(isTall ? 720 : 1080) * s * wmU}px`,
                opacity: wmU,
                fontFamily: `${C.font}, Inter, sans-serif`,
                fontSize: Math.round(Math.min(138, (isTall ? 660 : 940) / Math.max(4, C.brandName.length * 0.62)) * s),
                fontWeight: 800,
                letterSpacing: '-0.045em',
                color: C.logoColorDark,
                whiteSpace: 'nowrap',
              }}>
                {C.brandName}
              </div>
            ) : null}
          </div>
          {wmU > 0.30 ? (
            <div style={{
              marginTop: 20 * s,
              opacity: clamp((wmU - 0.30) / 0.50),
              fontFamily: 'Inter, sans-serif',
              fontSize: Math.round(25 * s),
              fontWeight: 500,
              color: '#52525b',
              letterSpacing: '-0.01em',
            }}>
              {C.tagline}
            </div>
          ) : null}
        </div>

        {/* Smooth cross-in to real product app screenshot */}
        {scrU > 0.01 ? (
          <div style={{
            ...A,
            inset: 0,
            opacity: scrU,
            transform: `scale(${1.05 - 0.05 * scrU})`,
            background: '#0d0d10',
          }}>
            {appScreen ? (
              <img src={appScreen.url} style={{ width: '100%', height: '100%', objectFit: 'cover' }} />
            ) : null}
          </div>
        ) : null}
      </div>
    </div>
  );
}
