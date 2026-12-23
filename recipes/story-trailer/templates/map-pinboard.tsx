// size: 1920x1080 or 1080x1920
// Story trailer — Scene 6: Old folded antique map board with taut red string tracing the book's route and stamped heavily-halftoned archival photos along the way; string pulls up as board drops into darkness.
// Edit CONFIG only. Set mapStyle: "europe-arctic" | "atlantic-island" | "grid" (or custom coastPaths). Times are seconds from the start of THIS clip (24 fps).
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, fps, width, height, assets }) {
  const CONFIG = {
    headline: "he takes everyone.",
    wordTimes: [0.04, 0.18, 0.34],
    mapStyle: "europe-arctic", // "europe-arctic" | "atlantic-island" | "grid" (neutral survey grid, no coastlines)
    coastPaths: null, // optional array of SVG path strings in 1920x1240 space (overrides mapStyle coastlines)
    seaLabels: [
      { text: "NORTH SEA", x: 1150, y: 760, size: 34, tracking: 12 },
      { text: "MARE ARCTICUM", x: 1480, y: 180, size: 32, tracking: 10 },
    ],
    placeLine: "HELVETIA · GENEVA · 46°N",
    routePath: null, // optional SVG path in canvas px; null traces stops automatically
    compassPos: null, // optional { x, y } in 1920x1240 space
    stops: [
      { label: "GENEVA", sub: "ALPS · 1818", x: 0.20, y: 0.72, tilt: -3.2, assetKey: "photo1" },
      { label: "ORKNEY", sub: "NORTH SEA", x: 0.50, y: 0.56, tilt: 2.4, assetKey: "photo2" },
      { label: "ARCTIC ICE", sub: "82° NORTH", x: 0.80, y: 0.43, tilt: -2.2, assetKey: "photo3" },
    ],
    stampTop: "1818",
    stampMid: "TAKEN",
    stampBot: "NO SURVIVORS",
    stampTimes: [0.46, 0.56, 0.66],
    pullStart: 0.90,
    pullEnd: 1.75,
    mapPaper: "#b7aa8b",
    framePaper: "#d8d1bc",
    ink: "#090f11",
    accent: "#aa1a19",
    font: "Playfair Display",
    monoFont: "Courier Prime",
    duration: 1.75,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const isPortrait = height > width;
  const clamp01 = (v) => Math.max(0, Math.min(1, v));
  const expoOut = (u) => (u >= 1 ? 1 : 1 - Math.pow(2, -10 * u));

  const words = String(C.headline || "").split(/\s+/).filter(Boolean);
  // Massive ~86% width headline across the top of the antique map
  const portraitChars = Math.max(Math.max(...words.map((w) => w.length), 6), Math.ceil(String(C.headline || "").length / 2.0));
  const headlineSize = Math.round(
    Math.min(
      isPortrait ? height * 0.098 : height * 0.205,
      (width * (isPortrait ? 0.88 : 0.88)) / Math.max(5.5, isPortrait ? portraitChars * 0.50 : String(C.headline || "").length * 0.43)
    )
  );

  // 3 pinned archival photo cards along the route
  const photoW = Math.round(isPortrait ? width * 0.34 : width * 0.195);
  const photoH = Math.round(photoW * 1.12);
  const stampW = Math.round(photoW * 1.15);
  const stampH = Math.round(stampW * 0.46);

  // Resolve stop coordinates cleanly for 16:9 and 9:16 (clamped inside frame in portrait)
  const portraitPadX = Math.max(photoW * 0.56, stampW * 0.52);
  const stopCoords = C.stops.map((s, idx) => {
    if (isPortrait) {
      const defX = idx === 0 ? 0.26 : idx === 1 ? 0.72 : 0.46;
      const defY = idx === 0 ? 0.79 : idx === 1 ? 0.60 : 0.42;
      const rawX = (s.portraitX !== undefined ? s.portraitX : defX) * width;
      const rawY = (s.portraitY !== undefined ? s.portraitY : defY) * height;
      const px = Math.max(portraitPadX, Math.min(width - portraitPadX, rawX));
      const py = Math.max(height * 0.36, Math.min(height * 0.84, rawY));
      return { ...s, px, py };
    }
    return { ...s, px: width * s.x, py: height * s.y };
  });

  // Auto-computed dashed ink route following the positions of the stops
  const buildRouteD = (pts) => {
    if (C.routePath) return C.routePath;
    if (pts.length < 2) return "";
    if (pts.length === 2) {
      return `M ${pts[0].px.toFixed(1)} ${pts[0].py.toFixed(1)} L ${pts[1].px.toFixed(1)} ${pts[1].py.toFixed(1)}`;
    }
    const m01x = (pts[0].px + pts[1].px) / 2;
    const m01y = (pts[0].py + pts[1].py) / 2 - height * 0.028;
    let d = `M ${pts[0].px.toFixed(1)} ${pts[0].py.toFixed(1)} Q ${m01x.toFixed(1)} ${m01y.toFixed(1)} ${pts[1].px.toFixed(1)} ${pts[1].py.toFixed(1)}`;
    for (let i = 2; i < pts.length; i++) {
      d += ` T ${pts[i].px.toFixed(1)} ${pts[i].py.toFixed(1)}`;
    }
    return d;
  };
  const routeD = buildRouteD(stopCoords);

  const compassX = C.compassPos ? C.compassPos.x : isPortrait ? 1080 : 1660;
  const compassY = C.compassPos ? C.compassPos.y : isPortrait ? 860 : 880;
  const seaLabels = Array.isArray(C.seaLabels) ? C.seaLabels : [];

  const isStampFast = C.stampTimes.some((st) => time >= st - 0.02 && time <= st + 0.10);
  const isPullFast = time >= C.pullStart + 0.14 && time <= C.pullEnd;
  const grainStep = Math.floor(time * 12);
  const stampDeep = `color-mix(in srgb, ${C.accent} 86%, #1f0303)`;
  const mapEdge = `color-mix(in srgb, ${C.mapPaper} 66%, #453924)`;

  // Single hoisted SVG defs outside MotionBlur so filter/pattern IDs are never duplicated across blur samples
  const svgDefs = (
    <svg width="0" height="0" style={{ position: "absolute" }}>
      <defs>
        <filter id="map-halftone" colorInterpolationFilters="sRGB">
          <feColorMatrix type="saturate" values="0" result="g" />
          <feComponentTransfer in="g">
            <feFuncR type="discrete" tableValues="0.06 0.18 0.42 0.72 0.84" />
            <feFuncG type="discrete" tableValues="0.07 0.17 0.40 0.69 0.81" />
            <feFuncB type="discrete" tableValues="0.07 0.15 0.34 0.59 0.71" />
          </feComponentTransfer>
        </filter>
        <pattern id="map-screen" width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(28)">
          <line x1="0" y1="0" x2="0" y2="5" stroke={C.ink} style={{ strokeWidth: 1.0 }} opacity="0.22" />
        </pattern>
      </defs>
    </svg>
  );

  const fitStampLine = (text, baseFs, baseLs, maxW) => {
    const n = Math.max(1, String(text || "").length);
    const est = n * (baseFs * 0.65 + baseLs) - baseLs;
    if (est <= maxW) return { fs: baseFs, ls: baseLs };
    const scale = maxW / est;
    return { fs: Math.max(10, Math.floor(baseFs * scale)), ls: Math.max(1, Math.floor(baseLs * scale)) };
  };
  const stTopFit = fitStampLine(C.stampTop, 18, 4, 208);
  const stMidFit = fitStampLine(C.stampMid, 44, 6, 208);
  const stBotFit = fitStampLine(C.stampBot, 14, 3, 208);

  const renderStampSvg = (w, h) => (
    <svg width={w} height={h} viewBox="0 0 260 120" style={{ display: "block", overflow: "visible" }}>
      <rect x="6" y="6" width="248" height="108" rx="6" fill="none" stroke={stampDeep} style={{ strokeWidth: 9 }} />
      <rect x="16" y="16" width="228" height="88" rx="3" fill="none" stroke={C.accent} style={{ strokeWidth: 3, strokeDasharray: "9 3" }} />
      <text
        x="130"
        y="38"
        fill={stampDeep}
        style={{ fontFamily: `"${C.monoFont}", monospace`, fontWeight: 700, fontSize: `${stTopFit.fs}px`, letterSpacing: `${stTopFit.ls}px`, textAnchor: "middle" }}
      >
        {C.stampTop}
      </text>
      <text
        x="130"
        y="78"
        fill={C.accent}
        style={{ fontFamily: `"${C.monoFont}", monospace`, fontWeight: 700, fontSize: `${stMidFit.fs}px`, letterSpacing: `${stMidFit.ls}px`, textAnchor: "middle" }}
      >
        {C.stampMid}
      </text>
      <text
        x="130"
        y="100"
        fill={stampDeep}
        style={{ fontFamily: `"${C.monoFont}", monospace`, fontWeight: 700, fontSize: `${stBotFit.fs}px`, letterSpacing: `${stBotFit.ls}px`, textAnchor: "middle" }}
      >
        {C.stampBot}
      </text>
    </svg>
  );

  const renderScene = (t) => {
    let shakeY = 0;
    C.stampTimes.forEach((st) => {
      const rt = t - st;
      if (rt >= 0 && rt < 0.12) {
        shakeY += Math.sin(rt * 125) * height * 0.007 * Math.pow(1 - rt / 0.12, 2);
      }
    });

    // Red string pulls sharply upward into an inverted V as the map board slides downward into darkness
    const pU = clamp01((t - C.pullStart) / Math.max(0.1, C.pullEnd - C.pullStart));
    const pullEase = Math.pow(pU, 1.38);
    const boardDropY = -height * 0.56 * pullEase;
    const pullApexX = width * 0.50;
    const pullApexY = height * 0.42 - height * 0.72 * pullEase;
    const fadeDark = clamp01((t - (C.pullEnd - 0.24)) / 0.20);

    // Build red string path through all stops (on pull, lifts middle sharply upward!)
    const pinPts = stopCoords.map((s) => ({ x: s.px, y: s.py - photoH * 0.42 }));
    const stringPath =
      pinPts.length >= 3
        ? pU < 0.01
          ? `M ${pinPts[0].x} ${pinPts[0].y} L ${pinPts[1].x} ${pinPts[1].y} L ${pinPts[2].x} ${pinPts[2].y}`
          : `M ${pinPts[0].x} ${pinPts[0].y} L ${pullApexX} ${pullApexY} L ${pinPts[2].x} ${pinPts[2].y}`
        : pinPts.length === 2
          ? `M ${pinPts[0].x} ${pinPts[0].y} L ${pinPts[1].x} ${pinPts[1].y}`
          : "";

    return (
      <div style={{ ...A, inset: 0, width, height, overflow: "hidden", background: "#050707" }}>
        <div
          style={{
            ...A,
            left: 0,
            top: 0,
            width,
            height: height * 1.50,
            transform: `translateY(${(boardDropY + shakeY).toFixed(2)}px)`,
          }}
        >
          {/* Aged folded parchment map base */}
          <div
            style={{
              ...A,
              inset: 0,
              background: `radial-gradient(ellipse at 50% 38%, ${C.mapPaper} 0%, ${mapEdge} 100%)`,
            }}
          />
          {assets && assets.paper ? (
            <img
              src={assets.paper.url}
              decoding="sync"
              style={{
                ...A,
                inset: 0,
                width: "100%",
                height: "100%",
                objectFit: "cover",
                opacity: 0.52,
                mixBlendMode: "multiply",
                filter: "sepia(0.32) contrast(1.16) brightness(0.98)",
              }}
            />
          ) : null}
          {assets && assets.paperFold ? (
            <img
              src={assets.paperFold.url}
              decoding="sync"
              style={{
                ...A,
                inset: 0,
                width: "100%",
                height: "100%",
                objectFit: "cover",
                opacity: 0.34,
                mixBlendMode: "multiply",
                filter: "grayscale(0.45) contrast(1.25)",
              }}
            />
          ) : null}

          {/* ENGRAVED ANTIQUE CARTOGRAPHY SVG (europe-arctic, atlantic-island, plain grid, or custom coastPaths) */}
          <svg
            width={width}
            height={height * 1.15}
            viewBox="0 0 1920 1240"
            preserveAspectRatio="xMidYMid slice"
            style={{ ...A, left: 0, top: 0, pointerEvents: "none", zIndex: 1 }}
          >
            {/* Outer neatline + double engraved border with degree ticks */}
            <rect x="26" y="24" width="1868" height="1060" fill="none" stroke={C.ink} style={{ strokeWidth: 3.5 }} opacity="0.52" />
            <rect x="38" y="36" width="1844" height="1036" fill="none" stroke={C.ink} style={{ strokeWidth: 1.4 }} opacity="0.45" />

            {/* Map quarter-fold creases */}
            <line x1="960" y1="0" x2="956" y2="1240" stroke="rgba(34,24,12,0.28)" style={{ strokeWidth: 4 }} />
            <line x1="964" y1="0" x2="960" y2="1240" stroke="rgba(255,248,225,0.22)" style={{ strokeWidth: 2 }} />
            <line x1="0" y1="560" x2="1920" y2="554" stroke="rgba(34,24,12,0.24)" style={{ strokeWidth: 3.5 }} />
            <line x1="0" y1="564" x2="1920" y2="558" stroke="rgba(255,248,225,0.20)" style={{ strokeWidth: 1.8 }} />

            {/* Latitude & Longitude curved graticule */}
            {[220, 420, 620, 820, 1020].map((gy, i) => (
              <path key={`lat-${i}`} d={`M 38 ${gy} Q 960 ${gy - 44} 1882 ${gy}`} fill="none" stroke={C.ink} style={{ strokeWidth: 1.0 }} opacity="0.22" />
            ))}
            {[260, 540, 820, 1100, 1380, 1660].map((gx, i) => (
              <line key={`lon-${i}`} x1={gx} y1="36" x2={gx} y2="1072" stroke={C.ink} style={{ strokeWidth: 1.0 }} opacity="0.20" />
            ))}

            {/* Coastlines / Terrain — custom coastPaths, plain grid, atlantic-island, or europe-arctic (default) */}
            {Array.isArray(C.coastPaths) ? (
              <g fill="rgba(72,58,36,0.14)" stroke={C.ink} style={{ strokeWidth: 2.2 }} opacity="0.58">
                {C.coastPaths.map((d, ci) => (
                  <path key={ci} d={d} />
                ))}
              </g>
            ) : C.mapStyle === "grid" ? (
              <g fill="none" stroke={C.ink} opacity="0.24">
                {/* Finer engraved survey grid + rhumb lines + scale bar (neutral map for any non-sea book) */}
                {[120, 320, 520, 720, 920].map((gy, i) => (
                  <line key={`sg-h-${i}`} x1="38" y1={gy} x2="1882" y2={gy} style={{ strokeWidth: 0.8, strokeDasharray: "6 6" }} />
                ))}
                {[120, 400, 680, 960, 1240, 1520, 1800].map((gx, i) => (
                  <line key={`sg-v-${i}`} x1={gx} y1="36" x2={gx} y2="1072" style={{ strokeWidth: 0.8, strokeDasharray: "6 6" }} />
                ))}
                <line x1="38" y1="36" x2="1882" y2="1072" style={{ strokeWidth: 0.8 }} opacity="0.45" />
                <line x1="1882" y1="36" x2="38" y2="1072" style={{ strokeWidth: 0.8 }} opacity="0.45" />
                {/* Survey scale bar */}
                <g opacity="1.9" transform="translate(130, 888)">
                  <rect x="0" y="0" width="240" height="12" fill="none" style={{ strokeWidth: 1.8 }} />
                  <rect x="0" y="0" width="60" height="12" fill={C.ink} />
                  <rect x="120" y="0" width="60" height="12" fill={C.ink} />
                </g>
              </g>
            ) : C.mapStyle === "atlantic-island" ? (
              <>
                <g fill="rgba(72,58,36,0.14)" stroke={C.ink} style={{ strokeWidth: 2.2 }} opacity="0.58">
                  <path d="M 1180 36 L 1880 36 L 1880 360 C 1740 340 1620 390 1510 355 C 1390 320 1250 340 1180 280 Z" />
                  <circle cx="960" cy="540" r="14" />
                  <circle cx="992" cy="566" r="8" />
                  <path d="M 40 1068 L 40 720 C 130 690 240 675 340 715 C 430 750 510 735 585 785 C 650 830 705 910 735 1068 Z" />
                  <path d="M 790 835 C 835 805 895 815 905 855 C 912 895 855 925 805 902 C 772 886 765 852 790 835 Z" />
                </g>
                <g fill="none" stroke={C.ink} style={{ strokeWidth: 1.8 }} opacity="0.50">
                  <path d="M 220 840 L 256 786 L 292 840 M 280 854 L 322 794 L 364 854 M 355 832 L 392 780 L 429 832" />
                </g>
              </>
            ) : (
              <>
                {/* Continental European coastline, Alpine range, British Isles / Orkney & Polar Ice Cap */}
                <g fill="rgba(72,58,36,0.14)" stroke={C.ink} style={{ strokeWidth: 2.2 }} opacity="0.58">
                  <path d="M 40 1068 L 40 690 C 120 675 180 650 250 670 C 340 696 410 660 490 620 C 560 585 650 595 720 640 C 790 685 880 715 950 780 L 980 1068 Z" />
                  <path d="M 760 490 C 795 450 865 445 890 485 C 912 522 888 610 842 630 C 796 648 750 595 752 548 Z" />
                  <circle cx="940" cy="436" r="14" />
                  <circle cx="964" cy="422" r="9" />
                  <path d="M 1180 410 C 1250 365 1390 345 1510 385 C 1620 420 1760 360 1880 390 L 1880 790 C 1740 770 1600 720 1480 680 C 1350 635 1230 560 1180 490 Z" />
                  <path d="M 1220 225 L 1340 245 L 1460 218 L 1590 252 L 1730 220 L 1880 240 L 1880 36 L 1220 36 Z" fill="rgba(235,230,214,0.28)" />
                </g>
                {/* Engraved Alpine mountain hachures near Geneva */}
                <g fill="none" stroke={C.ink} style={{ strokeWidth: 1.8 }} opacity="0.50">
                  <path d="M 190 820 L 220 778 L 250 820 M 240 834 L 278 784 L 316 834 M 300 814 L 336 772 L 372 814 M 360 842 L 395 796 L 430 842" />
                  <path d="M 520 756 L 552 716 L 584 756 M 574 770 L 608 726 L 642 770" />
                </g>
              </>
            )}

            {/* Ornate Antique Compass Rose */}
            <g transform={`translate(${compassX}, ${compassY})`} opacity="0.55" stroke={C.ink} fill="none">
              <circle cx="0" cy="0" r="88" style={{ strokeWidth: 2 }} />
              <circle cx="0" cy="0" r="74" style={{ strokeWidth: 1, strokeDasharray: "4 4" }} />
              <polygon points="0,-96 16,-16 0,0 -16,-16" fill={C.ink} />
              <polygon points="0,96 14,14 0,0 -14,14" fill="none" style={{ strokeWidth: 2 }} />
              <polygon points="-96,0 -14,-14 0,0 -14,14" fill="none" style={{ strokeWidth: 2 }} />
              <polygon points="96,0 14,-14 0,0 14,14" fill={C.ink} opacity="0.6" />
              <text x="0" y="-106" fill={C.ink} style={{ fontFamily: `"${C.font}", Georgia, serif`, fontWeight: 900, fontSize: "24px", textAnchor: "middle" }}>N</text>
              <text x="0" y="124" fill={C.ink} style={{ fontFamily: `"${C.font}", Georgia, serif`, fontWeight: 900, fontSize: "20px", textAnchor: "middle" }}>S</text>
            </g>

            {/* Cartographic sea & region labels (16:9 inside map SVG; 9:16 rendered in viewport overlay below so never clipped) */}
            {!isPortrait ? (
              <>
                {seaLabels.map((sl, si) => (
                  <text
                    key={`sl-${si}`}
                    x={sl.x ?? 1150}
                    y={sl.y ?? 760}
                    fill={C.ink}
                    opacity={si === 0 ? "0.40" : "0.44"}
                    style={{
                      fontFamily: `"${C.font}", Georgia, serif`,
                      fontWeight: 700,
                      fontSize: `${sl.size || 32}px`,
                      letterSpacing: `${sl.tracking ?? 10}px`,
                      fontStyle: "italic",
                    }}
                  >
                    {sl.text}
                  </text>
                ))}
                {C.placeLine ? (
                  <text x="130" y="960" fill={C.ink} opacity="0.45" style={{ fontFamily: `"${C.monoFont}", monospace`, fontWeight: 700, fontSize: "22px", letterSpacing: "6px" }}>
                    {C.placeLine}
                  </text>
                ) : null}
              </>
            ) : null}
          </svg>

          {/* Dashed ink route following the positions of the stops in canvas coordinates (works in both 16:9 and 9:16!) */}
          {routeD ? (
            <svg
              width={width}
              height={height}
              viewBox={`0 0 ${width} ${height}`}
              style={{ ...A, left: 0, top: 0, pointerEvents: "none", zIndex: 2 }}
            >
              <path
                d={routeD}
                fill="none"
                stroke={C.ink}
                style={{ strokeWidth: 2.8, strokeDasharray: "10 8" }}
                opacity="0.52"
              />
            </svg>
          ) : null}

          {/* Portrait-safe sea & region labels (always centered inside 9:16 frame, never sliced off) */}
          {isPortrait ? (
            <>
              {seaLabels.slice(0, 2).map((sl, si) => (
                <div
                  key={`psl-${si}`}
                  style={{
                    ...A,
                    left: "6%",
                    right: "6%",
                    top: si === 0 ? "27%" : "88%",
                    textAlign: "center",
                    fontFamily: `"${C.font}", Georgia, serif`,
                    fontWeight: 700,
                    fontSize: Math.round(width * 0.036),
                    letterSpacing: "0.24em",
                    color: C.ink,
                    opacity: 0.44,
                    pointerEvents: "none",
                    zIndex: 2,
                  }}
                >
                  {sl.text}
                </div>
              ))}
              {C.placeLine ? (
                <div
                  style={{
                    ...A,
                    left: "5%",
                    right: "5%",
                    top: "93.5%",
                    textAlign: "center",
                    fontFamily: `"${C.monoFont}", monospace`,
                    fontWeight: 700,
                    fontSize: Math.round(width * 0.024),
                    letterSpacing: "0.14em",
                    color: C.ink,
                    opacity: 0.50,
                    pointerEvents: "none",
                    zIndex: 2,
                  }}
                >
                  {C.placeLine}
                </div>
              ) : null}
            </>
          ) : null}

          {/* Bottom dark timber map-table ledge */}
          <div
            style={{
              ...A,
              left: 0,
              right: 0,
              top: height * 1.12,
              height: height * 0.38,
              background: "linear-gradient(180deg, #251a10 0%, #100b06 14%, #050707 100%)",
              boxShadow: "0 -10px 26px rgba(0,0,0,0.7)",
              zIndex: 2,
            }}
          />

          {/* MASSIVE BOLD LOWERCASE HEADLINE (~86% WIDTH!) ACROSS TOP OF MAP */}
          <div
            style={{
              ...A,
              left: "3%",
              top: isPortrait ? "7%" : "5%",
              width: "94%",
              textAlign: "center",
              fontFamily: `"${C.font}", Georgia, serif`,
              fontWeight: 900,
              fontSize: headlineSize,
              lineHeight: 0.88,
              letterSpacing: "-0.055em",
              color: C.ink,
              textShadow: "0 2px 16px rgba(196,184,152,0.85), 0 0 28px rgba(196,184,152,0.65)",
              zIndex: 4,
            }}
          >
            {words.map((w, wi) => {
              const wt = C.wordTimes[wi] !== undefined ? C.wordTimes[wi] : 0.04 + wi * 0.14;
              const wu = clamp01((t - wt) / 0.10);
              return (
                <span
                  key={wi}
                  style={{
                    display: "inline-block",
                    marginRight: wi < words.length - 1 ? "0.18em" : 0,
                    opacity: expoOut(wu),
                  }}
                >
                  {w}
                </span>
              );
            })}
          </div>

          {/* 3 PINNED, HEAVILY-HALFTONED ARCHIVAL PLATES ALONG THE MAP ROUTE + RED RUBBER STAMPS */}
          {stopCoords.map((stop, idx) => {
            const stAt = C.stampTimes[idx] ?? 0.46 + idx * 0.10;
            const stActive = t >= stAt;
            const stU = clamp01((t - stAt) / 0.08);
            const stScale = 2.9 - 1.9 * expoOut(stU);
            const photoAsset = assets ? assets[stop.assetKey] : null;

            return (
              <div
                key={idx}
                style={{
                  ...A,
                  left: stop.px - photoW / 2,
                  top: stop.py - photoH * 0.48,
                  width: photoW,
                  height: photoH,
                  background: C.framePaper,
                  padding: `${Math.round(photoW * 0.05)}px ${Math.round(photoW * 0.05)}px ${Math.round(photoW * 0.15)}px`,
                  boxSizing: "border-box",
                  transform: `rotate(${stop.tilt}deg)`,
                  transformOrigin: "50% 8%",
                  boxShadow: "0 16px 32px rgba(0,0,0,0.62)",
                  zIndex: 4 + idx,
                }}
              >
                <div
                  style={{
                    position: "relative",
                    width: "100%",
                    height: "100%",
                    overflow: "hidden",
                    background: "#8e8670",
                    border: `1.5px solid rgba(10,16,18,0.55)`,
                  }}
                >
                  {photoAsset ? (
                    <img
                      src={photoAsset.url}
                      decoding="sync"
                      style={{
                        width: "100%",
                        height: "100%",
                        objectFit: "cover",
                        filter: idx === 1 ? "url(#map-halftone) brightness(1.28) contrast(1.14)" : "url(#map-halftone) contrast(1.22)",
                      }}
                    />
                  ) : (
                    <div style={{ width: "100%", height: "100%", background: "#49473d" }} />
                  )}
                  <svg width="100%" height="100%" style={{ ...A, inset: 0, pointerEvents: "none" }}>
                    <rect width="100%" height="100%" fill="url(#map-screen)" />
                  </svg>
                </div>

                {/* Engraved plate location caption under photo */}
                <div
                  style={{
                    ...A,
                    left: 6,
                    right: 6,
                    bottom: 4,
                    display: "flex",
                    justifyContent: "space-between",
                    fontFamily: `"${C.monoFont}", monospace`,
                    fontWeight: 700,
                    fontSize: Math.max(10, Math.round(photoW * 0.058)),
                    letterSpacing: "0.08em",
                    color: C.ink,
                    opacity: 0.85,
                  }}
                >
                  <span>{stop.label}</span>
                  <span style={{ opacity: 0.65 }}>{stop.sub}</span>
                </div>

                {/* Red rubber stamp slamming across each pinned map photo */}
                {stActive ? (
                  <div
                    style={{
                      ...A,
                      left: "50%",
                      top: "52%",
                      width: stampW,
                      height: stampH,
                      marginLeft: -stampW / 2,
                      marginTop: -stampH / 2,
                      opacity: 0.94,
                      mixBlendMode: "multiply",
                      transform: `rotate(-14deg) scale(${stScale.toFixed(4)})`,
                      zIndex: 8,
                    }}
                  >
                    {renderStampSvg(stampW, stampH)}
                  </div>
                ) : null}

                {/* Brass/crimson map tack at top center */}
                <div
                  style={{
                    ...A,
                    left: "50%",
                    top: 4,
                    width: 18,
                    height: 18,
                    marginLeft: -9,
                    borderRadius: "50%",
                    background: `radial-gradient(circle at 35% 30%, #e04a48 0%, ${stampDeep} 100%)`,
                    boxShadow: "2px 4px 7px rgba(0,0,0,0.72)",
                    zIndex: 9,
                  }}
                />
              </div>
            );
          })}

          {/* TAUT RED STRING CONNECTING STOPS (PULLS INTO INVERTED V ON EXIT) */}
          <svg
            width={width}
            height={height * 1.50}
            viewBox={`0 0 ${width} ${height * 1.50}`}
            style={{ ...A, inset: 0, overflow: "visible", zIndex: 8 }}
          >
            <path
              d={stringPath}
              fill="none"
              stroke="rgba(0,0,0,0.46)"
              style={{ strokeWidth: 10, strokeLinecap: "round", strokeLinejoin: "round" }}
              transform="translate(0, 7)"
            />
            <path
              d={stringPath}
              fill="none"
              stroke={C.accent}
              style={{ strokeWidth: 7.5, strokeLinecap: "round", strokeLinejoin: "round" }}
            />
          </svg>
        </div>

        {/* Vignette + plunge into darkness for Scene 7 */}
        <div
          style={{
            ...A,
            inset: 0,
            background: "radial-gradient(ellipse at 50% 48%, transparent 54%, rgba(10,8,5,0.52) 100%)",
            zIndex: 9,
          }}
        />
        {fadeDark > 0.001 ? (
          <div style={{ ...A, inset: 0, background: "#05090a", opacity: fadeDark, zIndex: 10 }} />
        ) : null}

        {/* Living film grain (100% deterministic) */}
        <div
          style={{
            ...A,
            inset: 0,
            opacity: 0.055,
            backgroundImage:
              "repeating-radial-gradient(circle at 20% 30%, rgba(255,255,255,0.45) 0px, transparent 1px, rgba(0,0,0,0.45) 2px, transparent 3px)",
            backgroundSize: "7px 7px",
            backgroundPosition: `${(grainStep * 27) % 7}px ${(grainStep * 39) % 7}px`,
            mixBlendMode: "overlay",
            pointerEvents: "none",
            zIndex: 11,
          }}
        />
      </div>
    );
  };

  if (isStampFast || isPullFast) {
    return (
      <div style={{ ...A, inset: 0, width, height, overflow: "hidden" }}>
        {svgDefs}
        <MotionBlur time={time} fps={fps || 24} shutter={180} samples={16} render={renderScene} />
      </div>
    );
  }
  return (
    <div style={{ ...A, inset: 0, width, height, overflow: "hidden" }}>
      {svgDefs}
      {renderScene(time)}
    </div>
  );
}
