// size: 1920x1080 or 1080x1920
// Story trailer — Scene 5: One lone standing silhouette outside a warm glowing paned window looking at a family's shadows inside, with bright light behind huge lowercase serif words, exiting via a diagonal black shadow wipe.
// Edit CONFIG only. Times are seconds from the start of THIS clip (24 fps).
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, fps, width, height, assets }) {
  const CONFIG = {
    windowScene: "cottage", // "cottage" | "cabin" (ship) | "city" (street window)
    windowPeople: "family", // "family" | "plotters" | "alone" | "none"
    lines: ["alone in", "the dark."],
    wordTimes: [0.02, 0.12, 0.24, 0.38],
    bg: "#050706",
    lightColor: "#d8ceb0",
    windowGlow: "#efe5c6",
    ink: "#090d0d",
    accent: "#9c1d1b",
    font: "Playfair Display",
    portalFinishEnd: 0.125,
    wipeStart: 1.375,
    wipeEnd: 1.792,
    duration: 1.833,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const isPortrait = height > width;
  const clamp01 = (v) => Math.max(0, Math.min(1, v));
  const expoOut = (u) => (u >= 1 ? 1 : 1 - Math.pow(2, -10 * u));

  const wordsByLine = C.lines.map((ln) => ln.split(/\s+/).filter(Boolean));
  const longestLine = Math.max(...C.lines.map((l) => l.length), 5);
  // Massive ~85% width lowercase Didone type — sits on bright warm light wash so every word reads at a glance!
  const headlineSize = Math.round(
    Math.min(
      isPortrait ? height * 0.112 : height * 0.23,
      (width * (isPortrait ? 0.90 : 0.85)) / Math.max(3.8, longestLine * 0.44)
    )
  );

  const portalCrimson = `color-mix(in srgb, ${C.accent} 62%, #120000)`;
  const isPortalFast = time <= C.portalFinishEnd + 0.02;
  const isWipeFast = time >= C.wipeStart + 0.04 && time <= C.wipeEnd;
  const grainStep = Math.floor(time * 12);

  // Cottage window geometry (right of center in 16:9, upper-middle in 9:16)
  const winW = Math.round(isPortrait ? width * 0.48 : width * 0.25);
  const winH = Math.round(isPortrait ? height * 0.26 : height * 0.42);
  const winLeft = Math.round(isPortrait ? width * 0.44 : width * 0.56);
  const winTop = Math.round(isPortrait ? height * 0.48 : height * 0.44);

  const renderScene = (t) => {
    const pushU = clamp01(t / C.wipeEnd);
    const camScale = 1 + 0.06 * pushU;

    const pU = clamp01(t / Math.max(0.04, C.portalFinishEnd));
    const borderPx = pU < 0.999 ? Math.round((1 - expoOut(pU)) * Math.min(width, height) * 0.18) : 0;

    // Diagonal shadow wipe sweeping cleanly left-to-right into 2 frames of pitch black
    const wU = clamp01((t - C.wipeStart) / Math.max(0.1, C.wipeEnd - C.wipeStart));
    const wipeProg = Math.pow(wU, 1.05);
    const wipeX = -width * 1.35 + width * 1.50 * wipeProg;

    // Subtle warm fireplace flicker inside the cottage window
    const flicker = 0.96 + 0.04 * Math.sin(t * 19.0);

    let globalIdx = 0;
    const renderedLines = wordsByLine.map((lineWords, li) => (
      <div key={li} style={{ lineHeight: 0.84 }}>
        {lineWords.map((w, wi) => {
          const wt = C.wordTimes[globalIdx] !== undefined ? C.wordTimes[globalIdx] : 0.02 + globalIdx * 0.10;
          globalIdx += 1;
          const wu = clamp01((t - wt) / 0.08);
          const op = expoOut(wu);
          return (
            <span
              key={`${li}-${wi}`}
              style={{
                display: "inline-block",
                marginRight: wi < lineWords.length - 1 ? "0.18em" : 0,
                opacity: op,
              }}
            >
              {w}
            </span>
          );
        })}
      </div>
    ));

    const lightMid = `color-mix(in srgb, ${C.lightColor} 78%, #6d6856)`;

    return (
      <div style={{ ...A, inset: 0, width, height, overflow: "hidden", background: C.bg }}>
        <div
          style={{
            ...A,
            inset: 0,
            transform: `scale(${camScale.toFixed(4)})`,
            transformOrigin: "54% 56%",
          }}
        >
          {/* Wide pale moonlit fog & window-spill backdrop behind the upper headline so black type is 100% readable at a glance */}
          <div
            style={{
              ...A,
              inset: 0,
              background: `radial-gradient(ellipse ${isPortrait ? "92% 46%" : "86% 52%"} at 50% ${isPortrait ? "26%" : "25%"}, ${C.windowGlow} 0%, ${C.lightColor} 42%, ${lightMid} 68%, #1a1c18 90%, ${C.bg} 100%)`,
            }}
          />

          {/* Subtle dark pine forest & night mist texture blended low */}
          {assets && assets.forest ? (
            <img
              src={assets.forest.url}
              style={{
                ...A,
                inset: 0,
                width: "100%",
                height: "100%",
                objectFit: "cover",
                objectPosition: "50% 40%",
                opacity: 0.24,
                mixBlendMode: "multiply",
                filter: "grayscale(1) contrast(1.3)",
              }}
            />
          ) : null}

          {/* Exterior architectural silhouette on the right half: cottage (default), ship cabin, or city townhouse */}
          <svg
            width={width}
            height={height}
            viewBox={`0 0 ${width} ${height}`}
            style={{ ...A, inset: 0, pointerEvents: "none", zIndex: 1 }}
          >
            {C.windowScene === "cabin" ? (
              <g>
                {/* Ship's raised quarterdeck rail, rigging spar & cabin bulkhead silhouette */}
                <polygon
                  points={`${width * (isPortrait ? 0.32 : 0.46)},${height * (isPortrait ? 0.42 : 0.37)} ${width},${height * (isPortrait ? 0.39 : 0.34)} ${width},${height} ${width * (isPortrait ? 0.34 : 0.48)},${height}`}
                  fill="#0c0e0c"
                />
                <line x1={width * (isPortrait ? 0.36 : 0.50)} y1={height * (isPortrait ? 0.42 : 0.37)} x2={width * (isPortrait ? 0.42 : 0.54)} y2={height * 0.08} stroke="#0a0c0a" style={{ strokeWidth: 8 }} />
                <line x1={width * (isPortrait ? 0.38 : 0.52)} y1={height * (isPortrait ? 0.41 : 0.36)} x2={width * 0.96} y2={height * 0.22} stroke="#0a0c0a" style={{ strokeWidth: 3 }} opacity="0.7" />
              </g>
            ) : C.windowScene === "city" ? (
              <g>
                {/* Urban Victorian townhouse facade with flat cornice, parapet & chimney pots */}
                <rect
                  x={width * (isPortrait ? 0.34 : 0.48)}
                  y={height * (isPortrait ? 0.37 : 0.29)}
                  width={width * (isPortrait ? 0.66 : 0.52)}
                  height={height * (isPortrait ? 0.63 : 0.71)}
                  fill="#0c0e0c"
                />
                <rect
                  x={width * (isPortrait ? 0.32 : 0.46)}
                  y={height * (isPortrait ? 0.36 : 0.28)}
                  width={width * (isPortrait ? 0.68 : 0.54)}
                  height={height * 0.022}
                  fill="#080a08"
                />
                <rect x={width * (isPortrait ? 0.74 : 0.80)} y={height * (isPortrait ? 0.30 : 0.21)} width={width * 0.065} height={height * 0.07} fill="#0a0c0a" />
                <rect x={width * (isPortrait ? 0.755 : 0.812)} y={height * (isPortrait ? 0.275 : 0.185)} width={width * 0.015} height={height * 0.03} fill="#0a0c0a" />
                <rect x={width * (isPortrait ? 0.782 : 0.84)} y={height * (isPortrait ? 0.275 : 0.185)} width={width * 0.015} height={height * 0.03} fill="#0a0c0a" />
                {/* Distant streetlamp post silhouette on far left */}
                <rect x={width * 0.055} y={height * (isPortrait ? 0.44 : 0.38)} width={width * 0.011} height={height * 0.62} fill="#090b09" />
                <path
                  d={`M ${width * 0.036} ${height * (isPortrait ? 0.44 : 0.38)} L ${width * 0.085} ${height * (isPortrait ? 0.44 : 0.38)} L ${width * 0.075} ${height * (isPortrait ? 0.40 : 0.33)} L ${width * 0.046} ${height * (isPortrait ? 0.40 : 0.33)} Z`}
                  fill="#090b09"
                />
                <ellipse cx={width * 0.0605} cy={height * (isPortrait ? 0.42 : 0.355)} rx={width * 0.012} ry={height * 0.014} fill={C.windowGlow} opacity="0.55" />
              </g>
            ) : (
              <g>
                {/* Pitched cottage roof gable + eaves + chimney silhouette */}
                <polygon
                  points={`${width * (isPortrait ? 0.30 : 0.44)},${height * (isPortrait ? 0.43 : 0.39)} ${width * (isPortrait ? 0.68 : 0.78)},${height * (isPortrait ? 0.34 : 0.25)} ${width},${height * (isPortrait ? 0.38 : 0.31)} ${width},${height} ${width * (isPortrait ? 0.34 : 0.48)},${height} ${width * (isPortrait ? 0.34 : 0.48)},${height * (isPortrait ? 0.43 : 0.39)}`}
                  fill="#0c0e0c"
                />
                <rect x={width * (isPortrait ? 0.78 : 0.85)} y={height * (isPortrait ? 0.26 : 0.16)} width={width * 0.04} height={height * 0.14} fill="#0b0d0b" />
              </g>
            )}
          </svg>
          <div
            style={{
              ...A,
              left: isPortrait ? "34%" : "48%",
              top: isPortrait ? "43%" : "39%",
              right: 0,
              bottom: 0,
              background: "linear-gradient(105deg, #0b0d0b 0%, #151713 28%, #090b09 100%)",
              boxShadow: "-24px 0 60px rgba(0,0,0,0.85)",
              zIndex: 1,
            }}
          >
            {/* Subtle weathered planks (cottage/cabin) or stone masonry courses (city) */}
            {Array.from({ length: 14 }).map((_, pi) => (
              <div
                key={pi}
                style={{
                  ...A,
                  left: 0,
                  right: 0,
                  top: `${pi * 7.5}%`,
                  height: 2,
                  background: C.windowScene === "city" ? "rgba(255,248,225,0.06)" : "rgba(0,0,0,0.55)",
                }}
              />
            ))}
          </div>

          {/* Warm light cone spilling out of the cottage window across the night ground toward the lone creature */}
          <svg
            width={width}
            height={height}
            viewBox={`0 0 ${width} ${height}`}
            style={{ ...A, inset: 0, pointerEvents: "none", zIndex: 2 }}
          >
            <defs>
              <linearGradient id="win-spill" x1="100%" y1="30%" x2="0%" y2="80%">
                <stop offset="0%" stopColor={C.windowGlow} stopOpacity={(0.52 * flicker).toFixed(3)} />
                <stop offset="52%" stopColor={C.lightColor} stopOpacity={(0.22 * flicker).toFixed(3)} />
                <stop offset="100%" stopColor={C.bg} stopOpacity="0" />
              </linearGradient>
            </defs>
            <polygon
              points={`${winLeft},${winTop} ${winLeft + winW},${winTop + winH} ${width * 0.06},${height} ${width * 0.02},${winTop + winH * 0.45}`}
              fill="url(#win-spill)"
            />
          </svg>

          {/* ONE WARM LIT PANED COTTAGE WINDOW WITH A FAMILY'S SHADOWS INSIDE */}
          <div
            style={{
              ...A,
              left: winLeft,
              top: winTop,
              width: winW,
              height: winH,
              background: `radial-gradient(ellipse at 50% 42%, #f7f0d4 0%, ${C.windowGlow} 52%, #b2a27a 100%)`,
              border: `${Math.max(10, Math.round(winW * 0.032))}px solid #0e100d`,
              boxSizing: "border-box",
              boxShadow: `0 0 110px rgba(239,229,198,${(0.72 * flicker).toFixed(2)}), 0 0 38px rgba(246,238,208,0.85), inset 0 0 28px rgba(72,56,28,0.45)`,
              overflow: "hidden",
              zIndex: 3,
            }}
          >
            {/* Family gathered inside the De Lacey cottage (sculpted organic human profile silhouettes behind glass) */}
            <svg width="100%" height="100%" viewBox="0 0 320 360" preserveAspectRatio="xMidYMax slice" style={{ display: "block" }}>
              <defs>
                <radialGradient id="hearth-glow" cx="52%" cy="62%" r="54%">
                  <stop offset="0%" stopColor="#fff8dc" stopOpacity="0.65" />
                  <stop offset="65%" stopColor="#efe5c6" stopOpacity="0.18" />
                  <stop offset="100%" stopColor="#b2a27a" stopOpacity="0" />
                </radialGradient>
                <filter id="glass-soft" x="-8%" y="-8%" width="116%" height="116%">
                  <feGaussianBlur stdDeviation="1.4" />
                </filter>
              </defs>
              <rect x="0" y="0" width="320" height="360" fill="url(#hearth-glow)" />
              {/* Interior silhouettes inside the lit window: family (default), plotters, alone, or none */}
              {C.windowPeople === "plotters" ? (
                <>
                  <g fill="#2b2318" opacity="0.88" filter="url(#glass-soft)">
                    {/* Seated conspirator on left leaning in */}
                    <path d="M 28 360 L 34 256 C 38 228 50 212 66 206 C 62 194 64 178 74 170 C 84 162 100 168 104 180 C 108 190 104 202 98 208 C 114 218 124 240 128 272 L 132 360 Z" />
                    {/* Standing ringleader in center leaning forward & gesturing over barrel */}
                    <path d="M 142 360 L 148 238 C 150 206 160 184 174 176 C 166 168 158 164 164 154 C 176 144 206 144 214 156 C 218 162 210 168 204 176 C 218 188 228 214 230 250 L 234 360 Z" />
                    <line x1="210" y1="224" x2="242" y2="356" stroke="#2b2318" style={{ strokeWidth: 8 }} />
                    <path d="M 156 226 L 122 252 L 128 262 L 164 240 Z" />
                    {/* Second conspirator on right hunched forward listening */}
                    <path d="M 238 360 L 244 252 C 246 226 256 208 268 198 C 264 186 266 172 276 164 C 286 156 300 162 304 176 C 308 188 302 200 296 208 C 308 220 314 244 316 278 L 318 360 Z" />
                    {/* Barrel & hanging lantern */}
                    <rect x="116" y="294" width="106" height="66" rx="14" />
                    <line x1="170" y1="0" x2="170" y2="112" stroke="#2b2318" style={{ strokeWidth: 4 }} />
                    <rect x="158" y="112" width="24" height="34" rx="4" />
                  </g>
                  <ellipse cx="170" cy="130" rx="5" ry="9" fill="#fffef2" />
                </>
              ) : C.windowPeople === "alone" ? (
                <>
                  <g fill="#2b2318" opacity="0.88" filter="url(#glass-soft)">
                    {/* Lone solitary figure standing/leaning by a desk lamp looking toward the glass */}
                    <path d="M 118 360 L 124 244 C 126 212 138 190 156 180 C 150 170 150 154 160 144 C 170 134 188 136 196 148 C 202 158 198 172 190 182 C 208 192 218 218 222 252 L 228 360 Z" />
                    {/* Small study desk & oil lamp */}
                    <rect x="206" y="294" width="104" height="12" rx="2" />
                    <path d="M 244 294 L 248 268 L 266 268 L 270 294 Z" />
                    <ellipse cx="257" cy="264" rx="14" ry="8" />
                  </g>
                  <ellipse cx="257" cy="252" rx="5" ry="9" fill="#fffef2" />
                </>
              ) : C.windowPeople === "none" ? (
                <g fill="#2b2318" opacity="0.62" filter="url(#glass-soft)">
                  {/* Empty illuminated room with parted side drapes */}
                  <path d="M 0 0 L 58 0 C 46 115 34 220 44 360 L 0 360 Z" />
                  <path d="M 320 0 L 262 0 C 274 115 286 220 276 360 L 320 360 Z" />
                </g>
              ) : (
                <>
                  {/* Organic human silhouettes inside the warm room (slightly softened through antique glass) */}
                  <g fill="#2b2318" opacity="0.88" filter="url(#glass-soft)">
                    {/* Seated elder on left (old De Lacey) in side profile, head bowed gently toward table */}
                    <path d="M 38 360 L 42 268 C 44 242 54 226 68 220 C 66 212 64 202 68 192 C 74 180 92 178 100 188 C 106 196 105 204 108 208 C 110 212 104 218 98 222 C 112 232 122 252 128 278 L 146 286 L 142 296 L 118 294 L 122 360 Z" />
                    {/* Young woman standing/leaning warmly in center (Agatha, gathered hair bun, soft shawl) */}
                    <path d="M 140 360 L 148 258 C 150 226 158 204 170 194 C 166 184 166 170 174 160 C 180 152 194 152 200 162 C 206 164 210 172 204 178 C 202 184 198 190 194 196 C 208 208 214 230 216 264 L 222 360 Z" />
                    {/* Standing man on right (Felix) facing left toward family, 3/4 profile */}
                    <path d="M 224 360 L 228 244 C 230 214 238 192 252 182 C 248 172 246 158 254 148 C 262 138 278 140 284 152 C 288 162 284 176 278 184 C 294 194 304 218 308 254 L 312 360 Z" />
                    {/* Domestic table & slender brass candlestick between them */}
                    <rect x="116" y="298" width="118" height="10" rx="2" />
                    <rect x="167" y="266" width="6" height="32" />
                    <ellipse cx="170" cy="298" rx="14" ry="4" />
                  </g>
                  {/* Soft warm candle flame */}
                  <ellipse cx="170" cy="258" rx="4.5" ry="9" fill="#fffef2" />
                </>
              )}
              {/* Wooden window muntin crossbars */}
              <rect x="153" y="0" width="14" height="360" fill="#10120f" />
              <rect x="0" y="168" width="320" height="14" fill="#10120f" />
              <rect x="0" y="0" width="320" height="360" fill="none" stroke="#10120f" style={{ strokeWidth: 16 }} />
            </svg>
          </div>

          {/* Window sill ledge */}
          <div
            style={{
              ...A,
              left: winLeft - 14,
              top: winTop + winH - 2,
              width: winW + 28,
              height: 16,
              background: "#0d0f0c",
              boxShadow: "0 8px 18px rgba(0,0,0,0.85)",
              zIndex: 4,
            }}
          />

          {/* Dark wet foreground ground plane */}
          <div
            style={{
              ...A,
              left: 0,
              right: 0,
              bottom: 0,
              height: isPortrait ? "14%" : "13%",
              background: "linear-gradient(180deg, rgba(16,18,15,0.65) 0%, #050706 45%, #020303 100%)",
              zIndex: 3,
            }}
          />

          {/* ONE CLEAR FULL STANDING SILHOUETTE (THE CREATURE) ALONE OUTSIDE LOOKING AT THE LIT WINDOW — clean separation below headline */}
          <div
            style={{
              ...A,
              left: isPortrait ? "4%" : "19%",
              bottom: isPortrait ? "4%" : "3.5%",
              height: Math.round(height * (isPortrait ? 0.42 : 0.54)),
              width: Math.round(height * (isPortrait ? 0.28 : 0.36)),
              zIndex: 5,
            }}
          >
            {/* Real grounded shadow stretching away from the cottage window light */}
            <div
              style={{
                ...A,
                left: "-28%",
                bottom: "-1%",
                width: "92%",
                height: "8%",
                borderRadius: "50%",
                background: "radial-gradient(ellipse at 50% 50%, rgba(0,0,0,0.92) 0%, transparent 72%)",
              }}
            />
            {assets && assets.figure ? (
              <img
                src={assets.figure.url}
                style={{
                  ...A,
                  left: "8%",
                  bottom: 0,
                  height: "100%",
                  width: "auto",
                  // Pure deep ink silhouette with subtle warm rim light on the right side facing the cottage window!
                  filter: `brightness(0) drop-shadow(3px 0 4px rgba(235,224,188,0.45))`,
                }}
              />
            ) : (
              <svg width="100%" height="100%" viewBox="0 0 220 420" style={{ ...A, inset: 0 }}>
                <g fill="#050707">
                  <circle cx="110" cy="64" r="28" />
                  <path d="M 68 106 Q 110 92 152 108 L 166 312 L 138 312 L 138 412 L 114 412 L 110 314 L 104 412 L 80 412 L 82 312 L 54 312 Z" />
                </g>
              </svg>
            )}
          </div>

          {/* HUGE LOWERCASE SERIF HEADLINE (~85% WIDTH) OVER BRIGHT WARM MIST — 100% READABLE AT A GLANCE, ZERO OVERLAP WITH FIGURE */}
          <div
            style={{
              ...A,
              left: "4%",
              top: isPortrait ? "8%" : "2.5%",
              width: "92%",
              textAlign: "center",
              fontFamily: `"${C.font}", Georgia, serif`,
              fontWeight: 900,
              fontSize: headlineSize,
              letterSpacing: "-0.055em",
              color: C.ink,
              textShadow: `0 0 28px rgba(239,229,198,0.82), 0 2px 10px rgba(216,206,176,0.68)`,
              zIndex: 6,
            }}
          >
            {renderedLines}
          </div>

          {/* Soft atmospheric corner vignette (keeps headline band bright & readable!) */}
          <div
            style={{
              ...A,
              inset: 0,
              background:
                "radial-gradient(ellipse 78% 72% at 52% 46%, transparent 56%, rgba(3,5,5,0.72) 100%)",
              pointerEvents: "none",
              zIndex: 6,
            }}
          />
        </div>

        {/* Diagonal shadow wipe sweeping left-to-right into pitch black */}
        {wU > 0.001 ? (
          <div
            style={{
              ...A,
              left: wipeX,
              top: -height * 0.25,
              width: width * 1.48,
              height: height * 1.5,
              background: "linear-gradient(90deg, #020403 0%, #020403 86%, transparent 100%)",
              transform: "rotate(-11deg)",
              zIndex: 7,
            }}
          />
        ) : null}

        {/* Final 2 frames locked pitch black */}
        {t >= C.wipeEnd ? (
          <div style={{ ...A, inset: 0, background: "#020403", zIndex: 8 }} />
        ) : null}

        {/* Receding crimson portal border on first 3 frames */}
        {borderPx > 0 ? (
          <div
            style={{
              ...A,
              inset: 0,
              border: `${borderPx}px solid ${portalCrimson}`,
              boxSizing: "border-box",
              zIndex: 9,
            }}
          />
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
            backgroundPosition: `${(grainStep * 23) % 7}px ${(grainStep * 41) % 7}px`,
            mixBlendMode: "overlay",
            pointerEvents: "none",
            zIndex: 10,
          }}
        />
      </div>
    );
  };

  if (isPortalFast || isWipeFast) {
    return (
      <div style={{ ...A, inset: 0, width, height, overflow: "hidden" }}>
        <MotionBlur time={time} fps={fps || 24} shutter={180} samples={16} render={renderScene} />
      </div>
    );
  }
  return renderScene(time);
}
