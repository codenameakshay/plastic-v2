// size: 1920x1080 or 1080x1920
// Archive Launch Film — THE TURN: Clean Neon Wireframe Line-Art Machine in One Connected Space.
// Camera glides continuously across a glowing perspective grid floor linked by one travelling dotted beam:
//   1) Studio Microphone + Spoken Sentence -> Live Voice Waveform -> Dotted Beam
//   2) Long Shelves of 35mm Film Strips -> Frames Light Up Sequentially -> Found Moment Stops & Glows
//   3) Razor Blade Drops -> Found Clip Lifts & Snaps into Multi-Track Timeline -> Neighbours Close Up -> Captions & Color Strips Land
//   4) Camera Pulls Back -> Timeline Becomes Film Strip Feeding Dual-Reel Cinema Projector -> Projection Beam Leads to Next Scene
// Edit CONFIG only. All glows and shades derive from CONFIG.accent and CONFIG.beamColor.

export default function Graphic({ time, fps, width, height }) {
  const CONFIG = {
    bg: '#010101',
    accent: '#5BE0D4', // wireframe phosphor glow (try '#E4572E' for any brand!)
    beamColor: '#FF5C39', // travelling dotted beam (set '' to auto-derive complementary glow from accent)
    wireCore: '', // leave '' to derive crisp near-white core from accent automatically
    font: 'JetBrains Mono',
    // All visible words come from CONFIG; labels render at >= 2.1% of frame height
    promptText: '"Find the moment they cut the reel"',
    stage1Label: '01  VOICE INPUT',
    stage2Label: '02  FOOTAGE ARCHIVE',
    stage3Label: '03  TIMELINE CUT',
    stage4Label: '04  PROJECTOR OUTPUT',
    track1Label: 'VIDEO',
    track2Label: 'CAPTIONS',
    track3Label: 'COLOR',
    track2Badge: 'CC',
    // Timings (seconds from start of this 16s scene)
    tScanStart: 4.25,
    tCutStart: 8.40,
    tPullbackStart: 12.20,
    duration: 16.0,
  };

  const C = CONFIG;
  const A = { position: 'absolute' };
  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const lerp = (a, b, t) => a + (b - a) * t;
  const easeInOut = (x) => {
    const t = clamp(x);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };
  const expoOut = (x) => {
    const t = clamp(x);
    return t >= 1 ? 1 : 1 - Math.pow(2, -10 * t);
  };
  const backOut = (x) => {
    const t = clamp(x);
    const c1 = 1.45;
    const c3 = c1 + 1;
    return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2);
  };

  const hexToRgb = (hex) => {
    const h = String(hex || '#5BE0D4').replace('#', '');
    const f = h.length === 3 ? h.split('').map((c) => c + c).join('') : h.slice(0, 6);
    const n = parseInt(f, 16) || 0;
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  const mixHex = (a, b, w) => {
    const [r1, g1, b1] = hexToRgb(a);
    const [r2, g2, b2] = hexToRgb(b);
    const k = clamp(w);
    const c = (u, v) => Math.round(u * k + v * (1 - k)).toString(16).padStart(2, '0');
    return `#${c(r1, r2)}${c(g1, g2)}${c(b1, b2)}`;
  };
  const rgba = (hex, alpha) => {
    const [r, g, b] = hexToRgb(hex);
    return `rgba(${r},${g},${b},${alpha})`;
  };

  const isTall = height > width;
  const unit = Math.min(width, height);
  const s = unit / 1080;

  // Derived phosphor palette from CONFIG.accent & CONFIG.beamColor
  const [ar, , ab] = hexToRgb(C.accent);
  const accentIsWarm = ar > ab + 50 && ar > 150;
  const gridColor = mixHex(C.accent, '#FFFFFF', 0.78);
  const wireTint = mixHex(C.accent, '#FFFFFF', 0.50);
  const wireCore = C.wireCore || mixHex(C.accent, '#FFFFFF', 0.14);
  const autoBeam = accentIsWarm ? mixHex('#66E8FF', C.accent, 0.86) : mixHex('#FF5C39', C.accent, 0.88);
  const beamGlow = C.beamColor || autoBeam;
  const beamCore = mixHex(beamGlow, '#FFFFFF', 0.48);

  // Stage clocks
  const t1 = C.tScanStart || 3.85;
  const t2 = C.tCutStart || 8.35;
  const t3 = C.tPullbackStart || 12.60;
  const tEnd = C.duration || 16.0;

  // Continuous virtual camera moving through ONE connected world (worldX: 0..4800, worldY: 0..1080)
  // Camera smoothly pans & zooms from Station 1 -> Station 2 -> Station 3 -> pulls back to reveal Timeline + Projector!
  const kfs = [
    { t: 0.0,         x: 790,  y: 530, z: isTall ? 0.82 : 1.12 },
    { t: t1 - 0.30,   x: 880,  y: 525, z: isTall ? 0.86 : 1.16 },
    { t: t1 + 0.65,   x: 1920, y: 525, z: isTall ? 0.72 : 1.02 },
    { t: t2 - 0.35,   x: 2040, y: 520, z: isTall ? 0.76 : 1.08 },
    { t: t2 + 0.65,   x: 3150, y: 535, z: isTall ? 0.76 : 1.06 },
    { t: t3 - 0.25,   x: 3190, y: 540, z: isTall ? 0.80 : 1.10 },
    { t: t3 + 1.45,   x: 3740, y: 545, z: isTall ? 0.52 : 0.66 },
    { t: tEnd,        x: 3920, y: 545, z: isTall ? 0.56 : 0.72 },
  ];

  let camX = kfs[0].x;
  let camY = kfs[0].y;
  let camZ = kfs[0].z;
  for (let i = 0; i < kfs.length - 1; i++) {
    if (time >= kfs[i].t && time <= kfs[i + 1].t) {
      const segU = easeInOut((time - kfs[i].t) / Math.max(0.01, kfs[i + 1].t - kfs[i].t));
      camX = lerp(kfs[i].x, kfs[i + 1].x, segU);
      camY = lerp(kfs[i].y, kfs[i + 1].y, segU);
      camZ = lerp(kfs[i].z, kfs[i + 1].z, segU);
      break;
    } else if (time > kfs[kfs.length - 1].t) {
      camX = kfs[kfs.length - 1].x;
      camY = kfs[kfs.length - 1].y;
      camZ = kfs[kfs.length - 1].z;
    }
  }

  // World-to-screen scaling (world reference height = 1080)
  const worldScale = (unit / 1080) * camZ;
  const screenCenterX = width * 0.50;
  const screenCenterY = height * (isTall ? 0.47 : 0.49);
  const floorY = 820; // shared world ground plane for all 4 stations!

  // Deterministic faint stars in the upper black sky
  const stars = [
    [0.07, 0.11, 2.0], [0.15, 0.24, 1.5], [0.23, 0.09, 2.3], [0.34, 0.18, 1.6],
    [0.46, 0.12, 1.9], [0.58, 0.21, 1.5], [0.69, 0.10, 2.4], [0.79, 0.19, 1.7],
    [0.89, 0.13, 2.1], [0.93, 0.29, 1.5], [0.11, 0.34, 1.4], [0.63, 0.31, 1.8],
    [0.40, 0.29, 1.4], [0.84, 0.35, 1.6],
  ];

  // Continuous perspective grid floor synced to live camera parallax (fixed DOM count for 100% deterministic rendering!)
  const renderConnectedGrid = () => {
    const horizonScreenY = screenCenterY + (floorY - 82 - camY) * worldScale;
    const clampedHorizonY = clamp(horizonScreenY, height * 0.56, height * 0.78);
    const lines = [];
    const worldSpanX = 240;

    for (let i = -10; i <= 30; i++) {
      const wx = i * worldSpanX;
      const topX = screenCenterX + (wx - camX) * worldScale * 0.58;
      const botX = screenCenterX + (wx - camX) * worldScale * 1.95;
      lines.push(
        <line
          key={`vg-${i}`}
          x1={topX.toFixed(1)} y1={clampedHorizonY.toFixed(1)}
          x2={botX.toFixed(1)} y2={(height + 24).toFixed(1)}
          stroke={gridColor}
          style={{ strokeWidth: 1.9 * s, opacity: 0.64 }}
        />
      );
    }
    const rows = 9;
    for (let r = 0; r <= rows; r++) {
      const p = Math.pow(r / rows, 1.85);
      const y = clampedHorizonY + p * (height - clampedHorizonY + 12);
      lines.push(
        <line
          key={`hg-${r}`}
          x1={-20} y1={y.toFixed(1)}
          x2={width + 20} y2={y.toFixed(1)}
          stroke={gridColor}
          style={{ strokeWidth: (1.4 + p * 1.6) * s, opacity: 0.30 + p * 0.52 }}
        />
      );
    }
    return (
      <g>
        {/* Phosphor horizon glow band */}
        <rect
          x={0} y={(clampedHorizonY - 14 * s).toFixed(1)}
          width={width} height={(36 * s).toFixed(1)}
          fill={C.accent} style={{ opacity: 0.08 }}
        />
        {lines}
        <line
          x1={0} y1={clampedHorizonY.toFixed(1)}
          x2={width} y2={clampedHorizonY.toFixed(1)}
          stroke={C.accent}
          style={{ strokeWidth: 8 * s, opacity: 0.24 }}
        />
        <line
          x1={0} y1={clampedHorizonY.toFixed(1)}
          x2={width} y2={clampedHorizonY.toFixed(1)}
          stroke={wireTint}
          style={{ strokeWidth: 2.2 * s, opacity: 0.82 }}
        />
      </g>
    );
  };

  // Continuous travelling dotted beam helper in WORLD coordinates
  const renderWorldBeam = (dPath, speed = 260, dashW = 16, gapW = 24, thick = 4.2, keyId = 'bm', opacity = 1.0) => {
    const cycle = dashW + gapW;
    const offset = -((time * speed) % cycle);
    return (
      <g key={keyId} style={{ opacity }}>
        <path
          d={dPath}
          fill="none"
          stroke={beamGlow}
          style={{
            strokeWidth: thick * 4.2,
            strokeLinecap: 'round',
            strokeLinejoin: 'round',
            strokeDasharray: `${dashW} ${gapW}`,
            strokeDashoffset: String(offset.toFixed(2)),
            opacity: 0.24,
          }}
        />
        <path
          d={dPath}
          fill="none"
          stroke={beamGlow}
          style={{
            strokeWidth: thick * 2.2,
            strokeLinecap: 'round',
            strokeLinejoin: 'round',
            strokeDasharray: `${dashW} ${gapW}`,
            strokeDashoffset: String(offset.toFixed(2)),
            opacity: 0.80,
          }}
        />
        <path
          d={dPath}
          fill="none"
          stroke={beamCore}
          style={{
            strokeWidth: thick,
            strokeLinecap: 'round',
            strokeLinejoin: 'round',
            strokeDasharray: `${dashW * 0.76} ${gapW + dashW * 0.24}`,
            strokeDashoffset: String(offset.toFixed(2)),
          }}
        />
      </g>
    );
  };

  // Helper: Draw a 35mm sprocketed film strip box with optional inner geometric thumbnail
  const renderFilmFrame = (x, y, w, h, thumbKind, isLit, isFound, keyId) => {
    const strokeCol = isFound ? beamCore : isLit ? wireCore : wireTint;
    const strokeW = isFound ? 3.8 : isLit ? 2.8 : 1.7;
    const fillCol = isFound ? rgba(beamGlow, 0.24) : isLit ? rgba(C.accent, 0.14) : C.bg;
    const spH = 9;
    const spW = 12;
    const innerY = y + 18;
    const innerH = h - 36;
    const innerX = x + 6;
    const innerW = w - 12;

    return (
      <g key={keyId}>
        {/* Outer soft phosphor halo for lit/found frames without dynamic SVG filter toggling */}
        {isFound ? (
          <rect x={x - 3} y={y - 3} width={w + 6} height={h + 6} rx={3} fill="none" stroke={beamGlow} style={{ strokeWidth: 9, opacity: 0.36 }} />
        ) : isLit ? (
          <rect x={x - 2} y={y - 2} width={w + 4} height={h + 4} rx={2} fill="none" stroke={C.accent} style={{ strokeWidth: 7, opacity: 0.32 }} />
        ) : null}
        {/* Film base */}
        <rect x={x} y={y} width={w} height={h} fill={fillCol} stroke={strokeCol} style={{ strokeWidth: strokeW }} />
        {/* Top & bottom 35mm sprocket perforations (instantly recognizable film!) */}
        {[0.14, 0.38, 0.62, 0.86].map((f, idx) => (
          <g key={`${keyId}-sp-${idx}`}>
            <rect
              x={x + w * f - spW * 0.5} y={y + 4.5} width={spW} height={spH} rx={2}
              fill={C.bg} stroke={strokeCol} style={{ strokeWidth: 1.4 }}
            />
            <rect
              x={x + w * f - spW * 0.5} y={y + h - 4.5 - spH} width={spW} height={spH} rx={2}
              fill={C.bg} stroke={strokeCol} style={{ strokeWidth: 1.4 }}
            />
          </g>
        ))}
        {/* Inner image window */}
        <rect
          x={innerX} y={innerY} width={innerW} height={innerH}
          fill={C.bg} stroke={strokeCol} style={{ strokeWidth: 1.6, opacity: 0.92 }}
        />
        {/* Crisp miniature wireframe scene thumbnail inside each frame */}
        <g style={{ opacity: isFound ? 1.0 : isLit ? 0.92 : 0.55 }}>
          {thumbKind === 0 ? (
            /* Mountains + sun */
            <g>
              <path d={`M ${innerX + 6} ${innerY + innerH - 8} L ${innerX + innerW * 0.34} ${innerY + 20} L ${innerX + innerW * 0.56} ${innerY + innerH - 18} L ${innerX + innerW * 0.76} ${innerY + 14} L ${innerX + innerW - 6} ${innerY + innerH - 8}`} fill="none" stroke={strokeCol} style={{ strokeWidth: 1.8 }} />
              <circle cx={innerX + innerW * 0.24} cy={innerY + 18} r={7} fill="none" stroke={strokeCol} style={{ strokeWidth: 1.6 }} />
            </g>
          ) : thumbKind === 1 ? (
            /* Person bust / interview silhouette */
            <g>
              <circle cx={innerX + innerW * 0.5} cy={innerY + innerH * 0.34} r={11} fill="none" stroke={strokeCol} style={{ strokeWidth: 1.8 }} />
              <path d={`M ${innerX + innerW * 0.24} ${innerY + innerH - 6} Q ${innerX + innerW * 0.5} ${innerY + innerH * 0.54}, ${innerX + innerW * 0.76} ${innerY + innerH - 6}`} fill="none" stroke={strokeCol} style={{ strokeWidth: 1.8 }} />
            </g>
          ) : thumbKind === 2 ? (
            /* Harbor waves + horizon */
            <g>
              <line x1={innerX + 6} y1={innerY + innerH * 0.42} x2={innerX + innerW - 6} y2={innerY + innerH * 0.42} stroke={strokeCol} style={{ strokeWidth: 1.5 }} />
              <path d={`M ${innerX + 8} ${innerY + innerH * 0.66} Q ${innerX + innerW * 0.30} ${innerY + innerH * 0.52}, ${innerX + innerW * 0.50} ${innerY + innerH * 0.66} T ${innerX + innerW - 8} ${innerY + innerH * 0.66}`} fill="none" stroke={strokeCol} style={{ strokeWidth: 1.8 }} />
              <circle cx={innerX + innerW * 0.72} cy={innerY + innerH * 0.26} r={7} fill="none" stroke={strokeCol} style={{ strokeWidth: 1.6 }} />
            </g>
          ) : thumbKind === 3 ? (
            /* Clapperboard / film reel */
            <g>
              <circle cx={innerX + innerW * 0.35} cy={innerY + innerH * 0.52} r={14} fill="none" stroke={strokeCol} style={{ strokeWidth: 1.8 }} />
              <circle cx={innerX + innerW * 0.68} cy={innerY + innerH * 0.52} r={14} fill="none" stroke={strokeCol} style={{ strokeWidth: 1.8 }} />
              <line x1={innerX + innerW * 0.35} y1={innerY + innerH * 0.38} x2={innerX + innerW * 0.68} y2={innerY + innerH * 0.38} stroke={strokeCol} style={{ strokeWidth: 1.5 }} />
            </g>
          ) : (
            /* City skyline */
            <g>
              <rect x={innerX + 12} y={innerY + 24} width={14} height={innerH - 30} fill="none" stroke={strokeCol} style={{ strokeWidth: 1.6 }} />
              <rect x={innerX + 32} y={innerY + 12} width={18} height={innerH - 18} fill="none" stroke={strokeCol} style={{ strokeWidth: 1.8 }} />
              <rect x={innerX + 56} y={innerY + 20} width={16} height={innerH - 26} fill="none" stroke={strokeCol} style={{ strokeWidth: 1.6 }} />
              <rect x={innerX + 78} y={innerY + 28} width={14} height={innerH - 34} fill="none" stroke={strokeCol} style={{ strokeWidth: 1.6 }} />
            </g>
          )}
        </g>
      </g>
    );
  };

  // =========================================================================
  // STATION 1: Studio Microphone + Spoken Sentence -> Live Wave -> Dotted Beam
  // =========================================================================
  const renderStation1 = () => {
    const mx = 535;
    const myBase = floorY;
    const capX = mx;
    const capY = 485;
    const capW = 116;
    const capH = 190;

    // Animated oscilloscope waveform path from mic (x=680) tapering into beam launcher (x=1140)
    const wavePts = [];
    const wStart = 685;
    const wEnd = 1095;
    const wSteps = 44;
    for (let i = 0; i <= wSteps; i++) {
      const p = i / wSteps;
      const wx = lerp(wStart, wEnd, p);
      // Taper cleanly at start & converge smoothly into dotted beam at end!
      const env = Math.sin(p * Math.PI) * (1 - p * 0.45);
      const yOff = (
        Math.sin(p * 19 - time * 9.5) * 44 +
        Math.sin(p * 33 - time * 14.0) * 18
      ) * env;
      wavePts.push(`${i === 0 ? 'M' : 'L'} ${wx.toFixed(1)} ${(500 + yOff).toFixed(1)}`);
    }
    const waveD = wavePts.join(' ');

    // Reveal spoken prompt text cleanly during Stage 1
    const promptU = clamp((time - 0.25) / 1.4);
    const beamStartU = clamp((time - 0.55) / 1.2);

    return (
      <g>
        {/* Classic Vintage Studio Condenser Microphone resting on the grid floor */}
        <g>
          {/* Weighted circular desk base + stem */}
          <ellipse cx={mx} cy={myBase} rx={116} ry={24} fill={C.bg} stroke={wireCore} style={{ strokeWidth: 3.6 }} />
          <ellipse cx={mx} cy={myBase - 8} rx={92} ry={16} fill={C.bg} stroke={wireTint} style={{ strokeWidth: 2.2 }} />
          <rect x={mx - 12} y={662} width={24} height={myBase - 670} fill={C.bg} stroke={wireCore} style={{ strokeWidth: 3.2 }} />
          {/* U-shaped cradle yoke + thumbscrews */}
          <path
            d={`M ${mx - 86} ${capY + 12} L ${mx - 86} ${capY + 108} Q ${mx - 86} ${capY + 178}, ${mx} ${capY + 178} Q ${mx + 86} ${capY + 178}, ${mx + 86} ${capY + 108} L ${mx + 86} ${capY + 12}`}
            fill="none" stroke={wireCore} style={{ strokeWidth: 4.0, strokeLinecap: 'round' }}
          />
          <circle cx={mx - 86} cy={capY + 12} r={14} fill={C.bg} stroke={wireCore} style={{ strokeWidth: 3.2 }} />
          <circle cx={mx + 86} cy={capY + 12} r={14} fill={C.bg} stroke={wireCore} style={{ strokeWidth: 3.2 }} />
          <line x1={mx - 72} y1={capY + 12} x2={mx - capW * 0.5} y2={capY + 12} stroke={wireCore} style={{ strokeWidth: 3.0 }} />
          <line x1={mx + 72} y1={capY + 12} x2={mx + capW * 0.5} y2={capY + 12} stroke={wireCore} style={{ strokeWidth: 3.0 }} />
          {/* Rounded microphone capsule head + horizontal grille mesh ribs */}
          <rect
            x={capX - capW * 0.5} y={capY - capH * 0.5}
            width={capW} height={capH} rx={capW * 0.5}
            fill={C.bg} stroke={wireCore} style={{ strokeWidth: 4.0 }}
          />
          {/* Horizontal acoustic mesh lines */}
          {[-64, -44, -24, -4, 16, 36, 56].map((dy, idx) => {
            const halfSpan = Math.sqrt(Math.max(0, 1 - Math.pow(dy / (capH * 0.5), 2))) * (capW * 0.46);
            return (
              <line
                key={`mg-${idx}`}
                x1={(capX - halfSpan).toFixed(1)} y1={capY + dy}
                x2={(capX + halfSpan).toFixed(1)} y2={capY + dy}
                stroke={idx === 3 ? wireCore : wireTint}
                style={{ strokeWidth: idx === 3 ? 3.2 : 2.1, opacity: idx === 3 ? 1 : 0.85 }}
              />
            );
          })}
          {/* Vertical center spine of mic grille */}
          <line x1={capX} y1={capY - capH * 0.44} x2={capX} y2={capY + capH * 0.44} stroke={wireTint} style={{ strokeWidth: 1.8, opacity: 0.7 }} />
        </g>

        {/* Concentric sound arcs radiating from the mic grille */}
        <g>
          {[0, 1, 2].map((ring) => {
            const pulse = ((time * 1.4 + ring * 0.33) % 1);
            const r = 24 + pulse * 58;
            const op = (1 - pulse) * 0.92;
            return (
              <path
                key={`sa-${ring}`}
                d={`M ${(mx + 76 + r * 0.45).toFixed(1)} ${(capY - r * 0.72).toFixed(1)} A ${r.toFixed(1)} ${r.toFixed(1)} 0 0 1 ${(mx + 76 + r * 0.45).toFixed(1)} ${(capY + r * 0.72).toFixed(1)}`}
                fill="none" stroke={wireCore}
                style={{ strokeWidth: 2.8, strokeLinecap: 'round', opacity: op }}
              />
            );
          })}
        </g>

        {/* Spoken Sentence floating above the waveform (readable >= 2.2% height!) */}
        <g style={{ opacity: expoOut(promptU) }}>
          <rect
            x={676} y={316} width={552} height={70} rx={8}
            fill={rgba(C.accent, 0.07)} stroke={wireTint} style={{ strokeWidth: 2.0, strokeDasharray: '10 6' }}
          />
          <text
            x={952} y={360}
            fill={wireCore}
            style={{
              fontFamily: `${C.font}, monospace`,
              fontSize: String(C.promptText || '').length > 35
                ? Math.max(12, Math.floor(520 / (String(C.promptText).length * 0.62)))
                : 25,
              fontWeight: 600,
              letterSpacing: '0.02em',
              textAnchor: 'middle',
            }}
          >
            {C.promptText}
          </text>
          {/* Connector ticks from sentence down into waveform */}
          <line x1={952} y1={386} x2={952} y2={430} stroke={wireTint} style={{ strokeWidth: 1.8, strokeDasharray: '5 5' }} />
        </g>

        {/* Live Voice Oscilloscope Waveform turning into the Dotted Beam */}
        <g>
          <line x1={685} y1={500} x2={1115} y2={500} stroke={gridColor} style={{ strokeWidth: 1.4, opacity: 0.4 }} />
          <path d={waveD} fill="none" stroke={wireCore} style={{ strokeWidth: 3.4, strokeLinecap: 'round' }} />
          {/* Signal convergence funnel node */}
          <polygon
            points="1095,468 1152,500 1095,532"
            fill={C.bg} stroke={beamCore} style={{ strokeWidth: 3.0 }}
          />
          <circle cx={1152} cy={500} r={8} fill={beamCore} />
        </g>

        {/* Outgoing travelling dotted beam from mic wave straight to Archive Shelves */}
        {beamStartU > 0.01 ? renderWorldBeam('M 1152 500 L 1365 500', 250, 15, 22, 4.0, 'bm-s1-s2', expoOut(beamStartU)) : null}
      </g>
    );
  };

  // =========================================================================
  // STATION 2: Long Shelves of 35mm Film Strips (beam scans -> one frame glows!)
  // =========================================================================
  const renderStation2 = () => {
    const shelfX = 1365;
    const shelfW = 1140;
    const frameCount = 8;
    const frameGap = 12;
    const frameW = Math.floor((shelfW - frameGap * (frameCount - 1)) / frameCount); // 132
    const frameH = 122;
    const shelfYs = [255, 439, 623]; // 3 stacked long film shelves
    const foundCol = 5; // 6th frame on middle shelf stops and glows!
    const foundX = shelfX + foundCol * (frameW + frameGap);
    const foundY = shelfYs[1];

    // Scan head glides across middle shelf frames 0 -> 5 during first 58% of Stage 2, then locks on!
    const stage2Dur = Math.max(1.5, t2 - t1);
    const scanDur = stage2Dur * 0.54;
    const scanU = clamp((time - (t1 + 0.12)) / scanDur);
    const scanProgress = easeInOut(scanU); // 0 -> 1 locks onto foundCol!
    const currentScanCol = scanProgress * foundCol;
    const lockAt = t1 + 0.12 + scanDur;
    const isLocked = time >= lockAt;
    const lockAge = clamp((time - lockAt) / 0.35);
    const scanHeadX = shelfX + currentScanCol * (frameW + frameGap) + frameW * 0.5;

    return (
      <g>
        {/* Library Archive Rack Uprights & Shelf Rails resting on the grid floor */}
        <g>
          {[shelfX - 18, shelfX + shelfW * 0.5, shelfX + shelfW + 18].map((rx, idx) => (
            <line key={`rk-${idx}`} x1={rx} y1={225} x2={rx} y2={floorY} stroke={wireTint} style={{ strokeWidth: 3.0, opacity: 0.72 }} />
          ))}
          {shelfYs.map((sy, idx) => (
            <g key={`sr-${idx}`}>
              <line x1={shelfX - 24} y1={sy + frameH + 10} x2={shelfX + shelfW + 24} y2={sy + frameH + 10} stroke={wireCore} style={{ strokeWidth: 3.4 }} />
              <line x1={shelfX - 24} y1={sy + frameH + 18} x2={shelfX + shelfW + 24} y2={sy + frameH + 18} stroke={gridColor} style={{ strokeWidth: 1.5, opacity: 0.55 }} />
            </g>
          ))}
          {/* Base feet on grid floor */}
          <line x1={shelfX - 42} y1={floorY} x2={shelfX + shelfW + 42} y2={floorY} stroke={wireCore} style={{ strokeWidth: 3.6 }} />
        </g>

        {/* Three Long Shelves of 35mm Film Strips (24 frames total!) */}
        {shelfYs.map((sy, rowIdx) =>
          Array.from({ length: frameCount }).map((_, colIdx) => {
            const fx = shelfX + colIdx * (frameW + frameGap);
            const thumb = (rowIdx * 3 + colIdx) % 5;
            // Sequential light-up on middle shelf as beam passes; subtle sympathetic scan on upper/lower shelves!
            let isLit = false;
            let isFound = false;
            if (rowIdx === 1) {
              isLit = scanU > 0.01 && colIdx <= currentScanCol + 0.25 && colIdx >= currentScanCol - 1.4;
              if (colIdx === foundCol && isLocked) {
                isFound = true;
                isLit = true;
              }
            } else {
              // Subtle secondary scan glimmer on upper/lower rows
              isLit = scanU > 0.05 && Math.abs(colIdx - currentScanCol * 0.9) < 0.75 && !isLocked;
            }
            return renderFilmFrame(fx, sy, frameW, frameH, thumb, isLit, isFound, `sh-${rowIdx}-${colIdx}`);
          })
        )}

        {/* Active Dotted Beam Running Along Middle Shelf to Scan Head / Found Frame */}
        {scanU > 0.01 ? renderWorldBeam(`M 1365 500 L ${Math.min(scanHeadX, foundX + frameW * 0.5).toFixed(1)} 500`, 270, 14, 22, 4.2, 'bm-s2-scan', 1.0) : null}

        {/* Vertical Scanner Cursor while searching */}
        {scanU > 0.01 && !isLocked ? (
          <line
            x1={scanHeadX.toFixed(1)} y1={shelfYs[1] - 26}
            x2={scanHeadX.toFixed(1)} y2={shelfYs[1] + frameH + 26}
            stroke={beamCore}
            style={{ strokeWidth: 3.2 }}
          />
        ) : null}

        {/* Target Lock Brackets Snapping Around the Found Frame! */}
        {isLocked ? (() => {
          const pad = lerp(34, 10, backOut(lockAge));
          const bLen = 22;
          const x0 = foundX - pad;
          const y0 = foundY - pad;
          const x1 = foundX + frameW + pad;
          const y1 = foundY + frameH + pad;
          return (
            <g>
              <path d={`M ${x0} ${y0 + bLen} L ${x0} ${y0} L ${x0 + bLen} ${y0}`} fill="none" stroke={beamCore} style={{ strokeWidth: 4.0 }} />
              <path d={`M ${x1 - bLen} ${y0} L ${x1} ${y0} L ${x1} ${y0 + bLen}`} fill="none" stroke={beamCore} style={{ strokeWidth: 4.0 }} />
              <path d={`M ${x0} ${y1 - bLen} L ${x0} ${y1} L ${x0 + bLen} ${y1}`} fill="none" stroke={beamCore} style={{ strokeWidth: 4.0 }} />
              <path d={`M ${x1 - bLen} ${y1} L ${x1} ${y1} L ${x1} ${y1 - bLen}`} fill="none" stroke={beamCore} style={{ strokeWidth: 4.0 }} />
            </g>
          );
        })() : null}

        {/* Outgoing Dotted Beam from Found Frame -> Station 3 Blade & Timeline */}
        {isLocked ? renderWorldBeam(
          `M ${(foundX + frameW).toFixed(1)} 500 L 2575 500 L 2575 310 L 2730 310`,
          260, 15, 22, 4.0, 'bm-s2-s3', expoOut(lockAge)
        ) : null}
      </g>
    );
  };

  // =========================================================================
  // STATION 3: Blade Line Drops, Found Piece Lifts & Drops into Timeline,
  // Neighbours Close Up, Caption & Color Strips Land on Their Tracks!
  // =========================================================================
  const renderStation3 = () => {
    const stage3Dur = Math.max(2.0, t3 - t2);
    const cutU = (time - t2) / stage3Dur; // 0..1 across Stage 3
    // Choreographed beats proportional to Stage 3 duration:
    // 0.08 -> 0.25: Blade line comes down sharply onto the found clip
    // 0.24 -> 0.50: Found piece lifts out & drops into Track 1 (VIDEO) with a click!
    // 0.28 -> 0.54: Left & right neighbours slide inward to close up the gap!
    // 0.52 -> 0.70: Caption strip lands on Track 2!
    // 0.68 -> 0.86: Color strip lands on Track 3!

    const bladeU = clamp((cutU - 0.08) / 0.16);
    const bladeFade = 1 - clamp((cutU - 0.30) / 0.10);
    const bladeDrop = expoOut(bladeU);

    const dropU = clamp((cutU - 0.24) / 0.26);
    const closeU = easeInOut(clamp((cutU - 0.28) / 0.26));
    const clickAge = clamp((cutU - 0.49) / 0.14);
    const capU = clamp((cutU - 0.52) / 0.18);
    const colU = clamp((cutU - 0.68) / 0.18);

    const railY = 248;
    const clipW = 224;
    const clipH = 116;
    const centerClipX = 3040;
    const leftNbrX = centerClipX - clipW - 14 + closeU * (clipW * 0.5 + 7);
    const rightNbrX = centerClipX + clipW + 14 - closeU * (clipW * 0.5 + 7);

    // Found piece trajectory: sits on rail -> lifts slightly (-24px) -> drops cleanly into Track 1 (y=516)!
    const targetTrack1Y = 516;
    let foundY = railY;
    if (dropU > 0) {
      if (dropU < 0.22) {
        foundY = railY - 26 * easeInOut(dropU / 0.22);
      } else {
        const d = (dropU - 0.22) / 0.78;
        foundY = lerp(railY - 26, targetTrack1Y, backOut(d));
      }
    }
    const foundH = lerp(clipH, 86, clamp((dropU - 0.22) / 0.78));

    // Timeline console dimensions
    const tlX = 2685;
    const tlW = 925;
    const tlTop = 466;
    const tlBot = 786;

    return (
      <g>
        {/* Upper source film strip staging rail */}
        <g>
          <line x1={2710} y1={railY + clipH + 14} x2={3580} y2={railY + clipH + 14} stroke={gridColor} style={{ strokeWidth: 2.0, opacity: 0.55 }} />
          {/* Left Neighbour clip closing up */}
          {renderFilmFrame(leftNbrX, railY, clipW, clipH, 0, false, false, 's3-ln')}
          {/* Right Neighbour clip closing up */}
          {renderFilmFrame(rightNbrX, railY, clipW, clipH, 2, false, false, 's3-rn')}
        </g>

        {/* Multi-Track Wireframe Timeline Workbench seated on the grid floor */}
        <g>
          {/* Outer timeline chassis & legs to grid floor */}
          <rect x={tlX} y={tlTop} width={tlW} height={tlBot - tlTop} rx={8} fill={C.bg} stroke={wireCore} style={{ strokeWidth: 3.4 }} />
          <line x1={tlX + 54} y1={tlBot} x2={tlX + 36} y2={floorY} stroke={wireCore} style={{ strokeWidth: 3.4 }} />
          <line x1={tlX + tlW - 54} y1={tlBot} x2={tlX + tlW - 36} y2={floorY} stroke={wireCore} style={{ strokeWidth: 3.4 }} />
          {/* Timecode ruler bar at top of timeline */}
          <line x1={tlX} y1={tlTop + 36} x2={tlX + tlW} y2={tlTop + 36} stroke={wireTint} style={{ strokeWidth: 2.0 }} />
          {Array.from({ length: 19 }).map((_, tk) => {
            const tx = tlX + 168 + tk * 40;
            const tall = tk % 4 === 0;
            return (
              <line
                key={`tk-${tk}`}
                x1={tx} y1={tlTop + (tall ? 12 : 22)} x2={tx} y2={tlTop + 36}
                stroke={tall ? wireCore : wireTint}
                style={{ strokeWidth: tall ? 2.2 : 1.4, opacity: 0.85 }}
              />
            );
          })}
          {/* Track header column divider */}
          <line x1={tlX + 158} y1={tlTop + 36} x2={tlX + 158} y2={tlBot} stroke={wireTint} style={{ strokeWidth: 2.0 }} />
          {/* Horizontal lane dividers for Track 1 (Video), Track 2 (Captions), Track 3 (Color) */}
          <line x1={tlX} y1={614} x2={tlX + tlW} y2={614} stroke={gridColor} style={{ strokeWidth: 1.6, opacity: 0.6 }} />
          <line x1={tlX} y1={698} x2={tlX + tlW} y2={698} stroke={gridColor} style={{ strokeWidth: 1.6, opacity: 0.6 }} />

          {/* Track Labels (auto-scales smoothly when label > 8 chars so text never crosses header divider!) */}
          <text x={tlX + 20} y={568} fill={wireCore} style={{ fontFamily: `${C.font}, monospace`, fontSize: String(C.track1Label || '').length > 8 ? Math.max(12, Math.floor(128 / (String(C.track1Label).length * 0.66))) : 25, fontWeight: 700, letterSpacing: '0.06em' }}>{C.track1Label}</text>
          <text x={tlX + 20} y={666} fill={wireTint} style={{ fontFamily: `${C.font}, monospace`, fontSize: String(C.track2Label || '').length > 8 ? Math.max(12, Math.floor(128 / (String(C.track2Label).length * 0.66))) : 25, fontWeight: 700, letterSpacing: '0.06em' }}>{C.track2Label}</text>
          <text x={tlX + 20} y={750} fill={wireTint} style={{ fontFamily: `${C.font}, monospace`, fontSize: String(C.track3Label || '').length > 8 ? Math.max(12, Math.floor(128 / (String(C.track3Label).length * 0.66))) : 25, fontWeight: 700, letterSpacing: '0.06em' }}>{C.track3Label}</text>

          {/* Existing Left & Right Video Clips on Track 1 framing the empty drop slot */}
          <rect x={tlX + 174} y={516} width={174} height={86} rx={4} fill={rgba(C.accent, 0.08)} stroke={wireTint} style={{ strokeWidth: 2.4 }} />
          <line x1={tlX + 174} y1={532} x2={tlX + 348} y2={532} stroke={wireTint} style={{ strokeWidth: 1.4, strokeDasharray: '8 8' }} />
          <line x1={tlX + 174} y1={586} x2={tlX + 348} y2={586} stroke={wireTint} style={{ strokeWidth: 1.4, strokeDasharray: '8 8' }} />

          <rect x={centerClipX + clipW + 8} y={516} width={316} height={86} rx={4} fill={rgba(C.accent, 0.08)} stroke={wireTint} style={{ strokeWidth: 2.4 }} />
          <line x1={centerClipX + clipW + 8} y1={532} x2={tlX + tlW - 22} y2={532} stroke={wireTint} style={{ strokeWidth: 1.4, strokeDasharray: '8 8' }} />
          <line x1={centerClipX + clipW + 8} y1={586} x2={tlX + tlW - 22} y2={586} stroke={wireTint} style={{ strokeWidth: 1.4, strokeDasharray: '8 8' }} />

          {/* Dashed drop target outline on Track 1 before clip lands */}
          {dropU < 0.92 ? (
            <rect
              x={centerClipX} y={516} width={clipW} height={86} rx={4}
              fill="none" stroke={beamGlow}
              style={{ strokeWidth: 2.2, strokeDasharray: '10 8', opacity: 0.72 }}
            />
          ) : null}
        </g>

        {/* Found Piece lifting out of upper strip and dropping straight into Track 1! */}
        {renderFilmFrame(centerClipX, foundY, clipW, foundH, 3, true, true, 's3-found')}

        {/* Click impact ring when Found Piece locks into Timeline Track 1 */}
        {clickAge > 0 && clickAge < 1 ? (
          <g>
            <rect
              x={centerClipX - clickAge * 26} y={516 - clickAge * 16}
              width={clipW + clickAge * 52} height={86 + clickAge * 32}
              rx={8} fill="none" stroke={beamCore}
              style={{ strokeWidth: 3.6 * (1 - clickAge), opacity: 1 - clickAge }}
            />
          </g>
        ) : null}

        {/* Track 2: Caption Strip landing beneath the cut clip */}
        {capU > 0.01 ? (() => {
          const cy = lerp(590, 628, backOut(capU));
          return (
            <g style={{ opacity: expoOut(capU * 2.5) }}>
              <rect x={centerClipX} y={cy} width={clipW + 140} height={54} rx={5} fill={rgba(C.accent, 0.16)} stroke={wireCore} style={{ strokeWidth: 2.8 }} />
              {/* Stylized caption text bars + CC glyph inside strip */}
              <rect x={centerClipX + 16} y={cy + 14} width={44} height={26} rx={3} fill="none" stroke={wireCore} style={{ strokeWidth: 2.0 }} />
              <text x={centerClipX + 38} y={cy + 34} fill={wireCore} style={{ fontFamily: `${C.font}, monospace`, fontSize: 18, fontWeight: 700, textAnchor: 'middle' }}>{C.track2Badge != null ? C.track2Badge : 'CC'}</text>
              <line x1={centerClipX + 78} y1={cy + 20} x2={centerClipX + clipW + 114} y2={cy + 20} stroke={wireCore} style={{ strokeWidth: 3.4, strokeLinecap: 'round' }} />
              <line x1={centerClipX + 78} y1={cy + 36} x2={centerClipX + clipW + 52} y2={cy + 36} stroke={wireTint} style={{ strokeWidth: 3.0, strokeLinecap: 'round' }} />
            </g>
          );
        })() : null}

        {/* Track 3: Color Grade Strip landing beneath captions */}
        {colU > 0.01 ? (() => {
          const cy = lerp(676, 712, backOut(colU));
          return (
            <g style={{ opacity: expoOut(colU * 2.5) }}>
              <rect x={centerClipX} y={cy} width={clipW + 140} height={54} rx={5} fill={rgba(beamGlow, 0.14)} stroke={beamCore} style={{ strokeWidth: 2.8 }} />
              {/* Color wheels + grading S-curve inside color strip */}
              <circle cx={centerClipX + 28} cy={cy + 27} r={12} fill="none" stroke={beamCore} style={{ strokeWidth: 2.0 }} />
              <circle cx={centerClipX + 54} cy={cy + 27} r={12} fill="none" stroke={wireCore} style={{ strokeWidth: 2.0 }} />
              <path
                d={`M ${centerClipX + 82} ${cy + 42} C ${centerClipX + 140} ${cy + 42}, ${centerClipX + 190} ${cy + 12}, ${centerClipX + 260} ${cy + 24} T ${centerClipX + clipW + 116} ${cy + 14}`}
                fill="none" stroke={beamCore} style={{ strokeWidth: 3.2, strokeLinecap: 'round' }}
              />
              {/* Segmented color swatch ticks */}
              {[0, 1, 2, 3, 4].map((sw) => (
                <rect key={`sw-${sw}`} x={centerClipX + 86 + sw * 52} y={cy + 38} width={36} height={7} rx={2} fill={sw % 2 === 0 ? beamCore : wireCore} style={{ opacity: 0.78 }} />
              ))}
            </g>
          );
        })() : null}

        {/* Vertical Razor Blade Lines coming down sharply to slice the found piece */}
        {bladeU > 0.01 && bladeFade > 0.01 ? (() => {
          const bladeYTop = lerp(110, 212, bladeDrop);
          const bladeYBot = lerp(180, 405, bladeDrop);
          const spark = bladeU > 0.72 && bladeFade > 0.5 ? 1 : 0;
          return (
            <g style={{ opacity: bladeFade }}>
              {[centerClipX - 4, centerClipX + clipW + 4].map((bx, idx) => (
                <g key={`bl-${idx}`}>
                  {/* Razor handle notch at top */}
                  <polygon
                    points={`${bx - 16},${bladeYTop - 22} ${bx + 16},${bladeYTop - 22} ${bx},${bladeYTop + 6}`}
                    fill={beamCore}
                  />
                  {/* Glowing vertical blade cut line */}
                  <line x1={bx} y1={bladeYTop} x2={bx} y2={bladeYBot} stroke={beamCore} style={{ strokeWidth: 4.0 }} />
                  {spark ? (
                    <g>
                      <line x1={bx - 16} y1={railY + 58} x2={bx + 16} y2={railY + 58} stroke="#FFFFFF" style={{ strokeWidth: 3.2 }} />
                      <circle cx={bx} cy={railY + 58} r={10} fill="none" stroke={beamCore} style={{ strokeWidth: 2.6 }} />
                    </g>
                  ) : null}
                </g>
              ))}
            </g>
          );
        })() : null}

        {/* Playhead needle running across timeline */}
        <g>
          <line
            x1={(centerClipX + clipW * 0.5 + Math.sin(time * 1.2) * 18).toFixed(1)} y1={tlTop + 36}
            x2={(centerClipX + clipW * 0.5 + Math.sin(time * 1.2) * 18).toFixed(1)} y2={tlBot}
            stroke={beamCore} style={{ strokeWidth: 2.6, opacity: 0.85 }}
          />
        </g>
      </g>
    );
  };

  // =========================================================================
  // STATION 4: Timeline Becomes Film Strip Feeding Dual-Reel Cinema Projector
  // Whose Light Cone Carries Into the Next Scene!
  // =========================================================================
  const renderStation4 = () => {
    const px = 4140;
    const reel1X = px - 92;
    const reel1Y = 348;
    const reel1R = 104;
    const reel2X = px + 96;
    const reel2Y = 372;
    const reel2R = 88;
    const rotDeg = time * 42;

    // Swell projector beam brightly at end of Stage 4 so its light leads straight to Scene 7!
    const pullU = clamp((time - t3) / Math.max(0.5, tEnd - t3));
    const beamSwell = 0.55 + 0.45 * easeInOut(pullU);
    const finalFlare = easeInOut(clamp((time - (tEnd - 1.15)) / 1.15));

    // Continuous curved sprocketed film strip exiting Timeline Track 1 (x=3610, y=558) -> rollers -> Projector intake!
    const stripPath = `M 3610 558 C 3730 558, 3760 445, 3860 445 C 3925 445, 3945 488, 3985 508`;

    return (
      <g>
        {/* Continuous Film Strip curving out of the Timeline straight into the Projector! */}
        <g>
          <path d={stripPath} fill="none" stroke={wireCore} style={{ strokeWidth: 34, opacity: 0.16 }} />
          <path d={stripPath} fill="none" stroke={wireCore} style={{ strokeWidth: 3.4 }} />
          <path
            d={stripPath} fill="none" stroke={wireCore}
            style={{
              strokeWidth: 20,
              strokeDasharray: '10 18',
              strokeDashoffset: String((-(time * 95) % 28).toFixed(2)),
              opacity: 0.72,
            }}
          />
          {/* Guide rollers supporting the film strip */}
          <circle cx={3735} cy={532} r={20} fill={C.bg} stroke={wireCore} style={{ strokeWidth: 3.0 }} />
          <circle cx={3735} cy={532} r={6} fill={wireCore} />
          <circle cx={3865} cy={470} r={20} fill={C.bg} stroke={wireCore} style={{ strokeWidth: 3.0 }} />
          <circle cx={3865} cy={470} r={6} fill={wireCore} />
        </g>

        {/* Travelling Dotted Beam threading along the film strip into the projector lamp */}
        {renderWorldBeam(stripPath, 240, 14, 22, 3.6, 'bm-s3-s4', 0.92)}

        {/* Volumetric Cinema Projector Light Cone shooting right to the next scene! */}
        <g style={{ opacity: beamSwell }}>
          <polygon
            points={`${px + 188},526 ${px + 1320},140 ${px + 1320},940 ${px + 188},594`}
            fill="url(#projConeGrad)"
          />
          {/* Crisp wireframe projection boundary rays + inner scan beams */}
          <g>
            <line x1={px + 188} y1={526} x2={px + 1320} y2={140} stroke={wireCore} style={{ strokeWidth: 3.2, opacity: 0.88 }} />
            <line x1={px + 188} y1={594} x2={px + 1320} y2={940} stroke={wireCore} style={{ strokeWidth: 3.2, opacity: 0.88 }} />
            <line x1={px + 188} y1={546} x2={px + 1320} y2={350} stroke={wireTint} style={{ strokeWidth: 1.6, strokeDasharray: '18 14', opacity: 0.55 }} />
            <line x1={px + 188} y1={574} x2={px + 1320} y2={730} stroke={wireTint} style={{ strokeWidth: 1.6, strokeDasharray: '18 14', opacity: 0.55 }} />
          </g>
          {/* Floating projected film frame outline riding inside the light cone! */}
          <g style={{ opacity: 0.48 + 0.42 * pullU }}>
            <rect
              x={px + 420 + pullU * 140} y={405 - pullU * 38}
              width={250 + pullU * 90} height={156 + pullU * 56}
              fill="none" stroke={wireCore} style={{ strokeWidth: 2.6 }}
            />
          </g>
        </g>

        {/* Classic Dual-Reel Cinema Projector on Tripod Stand */}
        <g>
          {/* Tripod legs firmly planted on perspective grid floor */}
          <line x1={px - 22} y1={652} x2={px - 130} y2={floorY} stroke={wireCore} style={{ strokeWidth: 4.0 }} />
          <line x1={px + 18} y1={652} x2={px + 126} y2={floorY} stroke={wireCore} style={{ strokeWidth: 4.0 }} />
          <line x1={px - 2} y1={652} x2={px - 2} y2={floorY - 6} stroke={wireTint} style={{ strokeWidth: 3.0 }} />
          <line x1={px - 86} y1={752} x2={px + 84} y2={752} stroke={wireTint} style={{ strokeWidth: 2.4 }} />

          {/* Projector main rectangular body */}
          <rect x={px - 148} y={468} width={256} height={184} rx={12} fill={C.bg} stroke={wireCore} style={{ strokeWidth: 4.2 }} />
          {/* Rear lamphouse cooling fins */}
          {[496, 518, 540, 562, 584, 606].map((ly, i) => (
            <line key={`lv-${i}`} x1={px - 128} y1={ly} x2={px - 86} y2={ly} stroke={wireTint} style={{ strokeWidth: 2.4 }} />
          ))}
          {/* Illuminated internal film gate window */}
          <rect x={px - 56} y={504} width={118} height={106} rx={6} fill={rgba(C.accent, 0.12)} stroke={wireCore} style={{ strokeWidth: 2.8 }} />
          <circle cx={px - 18} cy={556} r={22} fill="none" stroke={wireTint} style={{ strokeWidth: 2.2 }} />
          <circle cx={px + 28} cy={556} r={16} fill="none" stroke={beamCore} style={{ strokeWidth: 2.4 }} />

          {/* Stepped conical Cinema Lens Barrel on right side */}
          <rect x={px + 108} y={522} width={38} height={76} fill={C.bg} stroke={wireCore} style={{ strokeWidth: 3.8 }} />
          <polygon
            points={`${px + 146},528 ${px + 190},516 ${px + 190},604 ${px + 146},592`}
            fill={C.bg} stroke={wireCore} style={{ strokeWidth: 3.8 }}
          />
          <ellipse cx={px + 190} cy={560} rx={10} ry={44} fill={rgba(wireCore, 0.35 + finalFlare * 0.55)} stroke={wireCore} style={{ strokeWidth: 3.4 }} />

          {/* Two Large Rotating Spoked Cinema Film Reels on Top! */}
          {[
            { cx: reel1X, cy: reel1Y, r: reel1R, dir: 1 },
            { cx: reel2X, cy: reel2Y, r: reel2R, dir: 1.18 },
          ].map((rl, rIdx) => (
            <g key={`rl-${rIdx}`}>
              {/* Support arm from projector top to reel hub */}
              <line x1={rl.cx} y1={rl.cy} x2={rl.cx + (rIdx === 0 ? 18 : -18)} y2={468} stroke={wireCore} style={{ strokeWidth: 4.2 }} />
              <g transform={`translate(${rl.cx}, ${rl.cy}) rotate(${(rotDeg * rl.dir).toFixed(2)})`}>
                <circle cx={0} cy={0} r={rl.r} fill={C.bg} stroke={wireCore} style={{ strokeWidth: 4.0 }} />
                <circle cx={0} cy={0} r={rl.r * 0.72} fill="none" stroke={wireTint} style={{ strokeWidth: 2.0, opacity: 0.75 }} />
                <circle cx={0} cy={0} r={rl.r * 0.28} fill={C.bg} stroke={wireCore} style={{ strokeWidth: 3.2 }} />
                {/* 3 iconic cinema reel spoke cutouts */}
                {[0, 120, 240].map((ang) => {
                  const rad = (ang * Math.PI) / 180;
                  return (
                    <line
                      key={`sp-${rIdx}-${ang}`}
                      x1={(Math.cos(rad) * rl.r * 0.28).toFixed(1)}
                      y1={(Math.sin(rad) * rl.r * 0.28).toFixed(1)}
                      x2={(Math.cos(rad) * rl.r * 0.96).toFixed(1)}
                      y2={(Math.sin(rad) * rl.r * 0.96).toFixed(1)}
                      stroke={wireCore} style={{ strokeWidth: 3.6 }}
                    />
                  );
                })}
                <circle cx={0} cy={0} r={9} fill={wireCore} />
              </g>
            </g>
          ))}
        </g>
      </g>
    );
  };

  // Screen-space stage label (strictly >= 2.0% of frame height at ALL zooms, never clipped!)
  const activeStageLabel =
    time < t1 ? C.stage1Label :
    time < t2 ? C.stage2Label :
    time < t3 ? C.stage3Label :
    C.stage4Label;

  const baseLabelFs = Math.round(Math.max(height * 0.025, isTall ? width * 0.036 : 27));
  const labelFontSize = activeStageLabel
    ? Math.max(16, Math.min(baseLabelFs, Math.floor((width * 0.90) / (Math.max(1, String(activeStageLabel).length) * 0.86))))
    : baseLabelFs;
  const finalWhiteWash = easeInOut(clamp((time - (tEnd - 0.55)) / 0.55));

  return (
    <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: C.bg }}>
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0 }}>
        <defs>

          <linearGradient id="projConeGrad" gradientUnits="userSpaceOnUse" x1="4328" y1="560" x2="5460" y2="560">
            <stop offset="0%" stopColor={wireCore} stopOpacity="0.48" />
            <stop offset="48%" stopColor={C.accent} stopOpacity="0.22" />
            <stop offset="100%" stopColor={C.accent} stopOpacity="0.02" />
          </linearGradient>
          <radialGradient id="stationGlow" cx="50%" cy="50%" r="50%">
            <stop offset="0%" stopColor={C.accent} stopOpacity="0.20" />
            <stop offset="55%" stopColor={C.accent} stopOpacity="0.06" />
            <stop offset="100%" stopColor={C.accent} stopOpacity="0" />
          </radialGradient>
        </defs>

        {/* Sparse glowing starfield (pure vector phosphor halo, 100% deterministic) */}
        <g>
          {stars.map(([sx, sy, sr], idx) => {
            const op = 0.38 + 0.42 * Math.sin(time * 1.4 + idx * 1.7);
            return (
              <g key={`st-${idx}`}>
                <circle cx={sx * width} cy={sy * height} r={sr * 2.8 * s} fill={C.accent} style={{ opacity: op * 0.28 }} />
                <circle cx={sx * width} cy={sy * height} r={sr * s} fill={wireCore} style={{ opacity: op }} />
              </g>
            );
          })}
        </g>

        {/* Continuous perspective grid floor with live camera parallax */}
        {renderConnectedGrid()}

        {/* ONE CONNECTED WORLD holding all 4 stations (pure vector phosphor glow = 100% bit-exact deterministic!) */}
        <g transform={`translate(${screenCenterX.toFixed(1)}, ${screenCenterY.toFixed(1)}) scale(${worldScale.toFixed(5)}) translate(${(-camX).toFixed(1)}, ${(-camY).toFixed(1)})`}>
          {/* Ambient phosphor pools behind each station */}
          <ellipse cx={720} cy={520} rx={440} ry={320} fill="url(#stationGlow)" />
          <ellipse cx={1935} cy={500} rx={680} ry={340} fill="url(#stationGlow)" />
          <ellipse cx={3140} cy={560} rx={580} ry={340} fill="url(#stationGlow)" />
          <ellipse cx={4140} cy={520} rx={460} ry={320} fill="url(#stationGlow)" />
          {renderStation1()}
          {renderStation2()}
          {renderStation3()}
          {renderStation4()}
        </g>

        {/* Screen-space active stage label (>= 2.5% of frame height, pure vector phosphor glow) */}
        {activeStageLabel ? (
          <g>
            <text
              x={width * 0.5}
              y={height * (isTall ? 0.90 : 0.935)}
              fill="none"
              stroke={C.accent}
              style={{
                fontFamily: `${C.font}, monospace`,
                fontSize: labelFontSize,
                fontWeight: 600,
                letterSpacing: '0.24em',
                textAnchor: 'middle',
                strokeWidth: 6 * s,
                opacity: 0.30,
              }}
            >
              {activeStageLabel}
            </text>
            <text
              x={width * 0.5}
              y={height * (isTall ? 0.90 : 0.935)}
              fill={wireCore}
              style={{
                fontFamily: `${C.font}, monospace`,
                fontSize: labelFontSize,
                fontWeight: 600,
                letterSpacing: '0.24em',
                textAnchor: 'middle',
                opacity: 0.96,
              }}
            >
              {activeStageLabel}
            </text>
          </g>
        ) : null}
      </svg>

      {/* Luminous glow bridge on final 0.55 s as projector light carries into next scene */}
      {finalWhiteWash > 0.005 ? (
        <div style={{
          ...A, inset: 0, pointerEvents: 'none',
          background: `radial-gradient(circle at 82% 52%, ${rgba(wireCore, 0.52 * finalWhiteWash)} 0%, ${rgba(C.accent, 0.24 * finalWhiteWash)} 52%, rgba(0,0,0,0) 100%)`,
        }} />
      ) : null}
    </div>
  );
}
