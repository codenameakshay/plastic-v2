// size: 1920x1080 or 1080x1920
// Story trailer — Scene 7: Lone standing figure on a fractured Arctic sheet of ice under one low hanging lantern light, with bright pale fog light behind the colossal "maker = monster" words and real grounded contact shadow.
// Edit CONFIG only. Supports setting: "ice" | "deck" | "street" | "floor", with or without a background photo (assets.ground or assets.ice). Times are seconds from start of THIS clip (24 fps).

export default function Graphic({ time, width, height, assets }) {
  const CONFIG = {
    setting: "ice", // "ice" | "deck" | "street" | "floor"
    wallParts: ["maker", "=", "monster"],
    revealOrder: [1, 0, 2],
    revealTimes: [0.24, 0.48, 0.78],
    lampOnAt: 0.125,
    fogLight: "#d4ceb8",
    skyMid: "#5b5c52",
    roomDark: "#060a0b",
    ink: "#070b0c",
    font: "Playfair Display",
    duration: 2.167,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const isPortrait = height > width;
  const clamp01 = (v) => Math.max(0, Math.min(1, v));
  const expoOut = (u) => (u >= 1 ? 1 : 1 - Math.pow(2, -10 * u));

  // Massive ~86% width equation ("maker = monster") — backed by wide luminous lantern fog so every single letter pops clearly!
  const fullWallStr = C.wallParts.join(" ");
  const wallFontSize = Math.round(
    Math.min(
      isPortrait ? height * 0.10 : height * 0.255,
      (width * (isPortrait ? 0.90 : 0.88)) / Math.max(4.0, fullWallStr.length * 0.46)
    )
  );

  // Single hanging lantern flick-on curve (dark -> 1-frame flash -> dip -> luminous polar cone)
  let lightLevel = 0;
  const lt = time - C.lampOnAt;
  if (lt >= 0) {
    if (lt < 0.045) lightLevel = 0.80;
    else if (lt < 0.085) lightLevel = 0.28;
    else lightLevel = Math.min(1, 0.78 + 0.22 * expoOut(clamp01((lt - 0.085) / 0.12)));
  }

  const pushU = clamp01((time - C.lampOnAt) / Math.max(0.2, C.duration - C.lampOnAt));
  const camScale = 1 + 0.07 * pushU;

  // Tall lone standing figure planted squarely on the ice sheet in front of "=" (exact match-cut anchor for Scene 8!)
  const figureH = Math.round(height * (isPortrait ? 0.36 : 0.47));
  const figureBottom = Math.round(height * (isPortrait ? 0.14 : 0.095));
  const grainStep = Math.floor(time * 12);
  const horizonY = isPortrait ? "64%" : "68%";
  const bgAsset = assets && (assets.ground || assets.ice);

  return (
    <div style={{ ...A, inset: 0, width, height, overflow: "hidden", background: C.roomDark }}>
      <div
        style={{
          ...A,
          inset: 0,
          transform: `scale(${camScale.toFixed(4)})`,
          transformOrigin: "50% 64%",
        }}
      >
        {/* WIDE LUMINOUS LANTERN-LIT ICE FOG BACKING THE ENTIRE TEXT BAND (~88% WIDTH) — NO DARK-ON-DARK LOSS! */}
        <div
          style={{
            ...A,
            inset: 0,
            opacity: Math.max(0.02, lightLevel),
            background: `radial-gradient(ellipse ${isPortrait ? "94% 58%" : "86% 68%"} at 50% 42%, #eae4cf 0%, ${C.fogLight} 34%, ${C.skyMid} 64%, #181d1d 88%, ${C.roomDark} 100%)`,
          }}
        />

        {/* Optional environment stock photo (works for any setting when provided; omitted cleanly when absent) */}
        {bgAsset ? (
          <img
            src={bgAsset.url}
            style={{
              ...A,
              left: 0,
              top: isPortrait ? "24%" : "22%",
              width: "100%",
              height: isPortrait ? "76%" : "78%",
              objectFit: "cover",
              objectPosition: "50% 60%",
              opacity: Math.max(0.02, 0.44 * lightLevel),
              mixBlendMode: "multiply",
              filter: "grayscale(1) sepia(0.18) contrast(1.22)",
              WebkitMaskImage: "linear-gradient(180deg, transparent 0%, rgba(0,0,0,0.45) 24%, rgba(0,0,0,1) 52%, rgba(0,0,0,1) 100%)",
              maskImage: "linear-gradient(180deg, transparent 0%, rgba(0,0,0,0.45) 24%, rgba(0,0,0,1) 52%, rgba(0,0,0,1) 100%)",
            }}
          />
        ) : null}

        {/* Foreground ground plane: ice (default), ship deck, cobblestone street, or interior floor */}
        <div
          style={{
            ...A,
            left: 0,
            right: 0,
            top: horizonY,
            bottom: 0,
            opacity: Math.max(0.02, lightLevel),
            background: `radial-gradient(ellipse 56% 52% at 50% 18%, rgba(242,236,214,0.48) 0%, rgba(164,162,146,0.34) 44%, rgba(18,24,25,0.88) 88%, ${C.roomDark} 100%), linear-gradient(180deg, rgba(192,188,170,0.52) 0%, rgba(62,66,62,0.72) 38%, rgba(12,16,17,0.96) 100%)`,
            borderTop: "1.5px solid rgba(242,236,214,0.28)",
            zIndex: 1,
          }}
        >
          <svg width={width} height={height * 0.36} viewBox="0 0 1920 380" preserveAspectRatio="none" style={{ display: "block", width: "100%", height: "100%" }}>
            {C.setting === "deck" ? (
              /* Perspective wet wooden ship-deck planks converging toward the rail */
              <g fill="none" stroke="#0d1314" opacity="0.62">
                {[120, 340, 560, 760, 960, 1160, 1360, 1580, 1800].map((bx, i) => (
                  <line key={i} x1={bx} y1="380" x2={960 + (bx - 960) * 0.42} y2="0" style={{ strokeWidth: 2.6 }} />
                ))}
                {[65, 145, 245].map((hy, i) => (
                  <line key={`h-${i}`} x1="0" y1={hy} x2="1920" y2={hy} style={{ strokeWidth: 1.6 }} opacity="0.45" />
                ))}
              </g>
            ) : C.setting === "street" ? (
              /* Wet cobblestone street with converging curbstones & receding stone courses */
              <g fill="none" stroke="#0d1314" opacity="0.60">
                <line x1="210" y1="380" x2="620" y2="0" style={{ strokeWidth: 4.5 }} />
                <line x1="1710" y1="380" x2="1300" y2="0" style={{ strokeWidth: 4.5 }} />
                <line x1="270" y1="380" x2="650" y2="0" style={{ strokeWidth: 1.8 }} opacity="0.55" />
                <line x1="1650" y1="380" x2="1270" y2="0" style={{ strokeWidth: 1.8 }} opacity="0.55" />
                {[36, 78, 130, 194, 272, 354].map((ry, ri) => (
                  <path
                    key={`cr-${ri}`}
                    d={`M 0 ${ry} Q 960 ${ry - 14} 1920 ${ry}`}
                    style={{ strokeWidth: 1.6 + ri * 0.25 }}
                    opacity={0.35 + ri * 0.06}
                  />
                ))}
                {[380, 580, 780, 960, 1140, 1340, 1540].map((cx, ci) => (
                  <line
                    key={`cs-${ci}`}
                    x1={cx}
                    y1="380"
                    x2={960 + (cx - 960) * 0.36}
                    y2="0"
                    style={{ strokeWidth: 1.6, strokeDasharray: "18 26" }}
                    opacity="0.48"
                  />
                ))}
              </g>
            ) : C.setting === "floor" ? (
              /* Interior stone flagstones / floorboards in 1-point perspective */
              <g fill="none" stroke="#0d1314" opacity="0.58">
                {[-360, 40, 380, 680, 960, 1240, 1540, 1880, 2280].map((fx, i) => (
                  <line key={`fl-${i}`} x1={fx} y1="380" x2={960 + (fx - 960) * 0.28} y2="0" style={{ strokeWidth: 2.2 }} />
                ))}
                {[42, 98, 174, 272].map((fy, i) => (
                  <line key={`fh-${i}`} x1="0" y1={fy} x2="1920" y2={fy} style={{ strokeWidth: 2.0 }} opacity="0.52" />
                ))}
              </g>
            ) : (
              /* Perspective ice-floe fractures radiating across the sheet of ice */
              <g fill="none" stroke="#0d1314" opacity="0.56">
                <path d="M 120 370 L 420 220 L 580 140 L 720 40" style={{ strokeWidth: 2.8 }} />
                <path d="M 420 220 L 660 250 L 920 218 L 1240 264 L 1640 340" style={{ strokeWidth: 2.4 }} />
                <path d="M 1810 365 L 1460 205 L 1310 120 L 1180 35" style={{ strokeWidth: 2.8 }} />
                <path d="M 660 250 L 590 375 M 1240 264 L 1360 378" style={{ strokeWidth: 2.0 }} />
                <path d="M 780 125 L 960 112 L 1140 130" style={{ strokeWidth: 1.6 }} opacity="0.45" />
              </g>
            )}
          </svg>
        </div>

        {/* COLOSSAL LOWERCASE SERIF EQUATION ("maker = monster") — ~88% WIDTH, CRISP BLACK ON LUMINOUS FOG */}
        <div
          style={{
            ...A,
            left: "2%",
            top: isPortrait ? "26%" : "24%",
            width: "96%",
            display: "flex",
            justifyContent: "center",
            alignItems: "baseline",
            gap: "0.14em",
            fontFamily: `"${C.font}", Georgia, serif`,
            fontWeight: 900,
            fontSize: wallFontSize,
            lineHeight: 0.88,
            letterSpacing: "-0.056em",
            color: C.ink,
            textShadow: "0 0 34px rgba(238,232,210,0.75)",
            opacity: 0.96 * lightLevel,
            zIndex: 2,
          }}
        >
          {C.wallParts.map((part, idx) => {
            const orderPos = C.revealOrder.indexOf(idx);
            const rt = C.revealTimes[orderPos >= 0 ? orderPos : idx] ?? 0.24 + idx * 0.26;
            const u = clamp01((time - rt) / 0.08);
            const op = expoOut(u);
            const sc = 1.07 - 0.07 * op;
            return (
              <span
                key={idx}
                style={{
                  display: "inline-block",
                  opacity: op,
                  transform: `scale(${sc.toFixed(4)})`,
                }}
              >
                {part}
              </span>
            );
          })}
        </div>

        {/* Soft feathered lantern halo glow (full-frame inset so glow NEVER clips on a box edge!) */}
        {lightLevel > 0.1 ? (
          <div
            style={{
              ...A,
              inset: 0,
              background:
                "radial-gradient(circle at 50% 9%, rgba(255,250,224,0.62) 0%, rgba(240,232,198,0.24) 13%, rgba(220,214,186,0.06) 24%, transparent 36%)",
              opacity: lightLevel,
              pointerEvents: "none",
              zIndex: 3,
            }}
          />
        ) : null}

        {/* SINGLE LOW HANGING SHIP'S LANTERN AT TOP CENTER */}
        <svg
          width={Math.round(height * 0.16)}
          height={Math.round(height * 0.18)}
          viewBox="0 0 140 160"
          style={{
            ...A,
            left: "50%",
            top: 0,
            marginLeft: -Math.round(height * 0.08),
            zIndex: 4,
          }}
        >
          {/* Hanging iron chain/wire */}
          <line x1="70" y1="0" x2="70" y2="54" stroke="#141818" style={{ strokeWidth: 4 }} />
          {/* Lantern cap & cage */}
          <path d="M 46 66 Q 70 46 94 66 Z" fill="#121616" />
          <rect x="52" y="66" width="36" height="44" rx="4" fill={lightLevel > 0.1 ? "#fff9e0" : "#222726"} opacity={lightLevel > 0.1 ? lightLevel : 0.45} />
          <rect x="52" y="66" width="36" height="44" rx="4" fill="none" stroke="#121616" style={{ strokeWidth: 4 }} />
          <line x1="70" y1="66" x2="70" y2="110" stroke="#121616" style={{ strokeWidth: 2.5 }} />
          <rect x="46" y="110" width="48" height="9" rx="2" fill="#121616" />
        </svg>

        {/* GROUNDED LONE STANDING FIGURE ON THE SHEET OF ICE (CASTING SOFT REAL CONTACT SHADOW ON ICE!) */}
        <div
          style={{
            ...A,
            left: "50%",
            bottom: figureBottom,
            width: Math.round(figureH * 0.66),
            height: figureH,
            marginLeft: -Math.round(figureH * 0.33),
            zIndex: 4,
            opacity: Math.max(0.08, lightLevel),
          }}
        >
          {/* Soft feathered dark contact shadow directly beneath both boots + soft cast shadow across ice */}
          <div
            style={{
              ...A,
              left: "12%",
              bottom: "-2.5%",
              width: "76%",
              height: "6.5%",
              borderRadius: "50%",
              background: "radial-gradient(ellipse at 50% 50%, rgba(2,5,6,0.92) 0%, rgba(2,5,6,0.52) 48%, transparent 76%)",
              pointerEvents: "none",
            }}
          />
          <div
            style={{
              ...A,
              left: "-12%",
              bottom: "-18%",
              width: "124%",
              height: "22%",
              background: "radial-gradient(ellipse 46% 52% at 50% 18%, rgba(4,8,9,0.62) 0%, rgba(4,8,9,0.22) 55%, transparent 82%)",
              filter: "blur(6px)",
              pointerEvents: "none",
            }}
          />

          {assets && assets.figure ? (
            <img
              src={assets.figure.url}
              style={{
                ...A,
                left: "50%",
                bottom: 0,
                height: "100%",
                width: "auto",
                transform: "translateX(-50%)",
                // Deep pure ink silhouette with crisp pale polar rim highlight from overhead lantern
                filter: "brightness(0) drop-shadow(0 -2px 4px rgba(242,236,210,0.45))",
              }}
            />
          ) : (
            <svg width="100%" height="100%" viewBox="0 0 200 380" style={{ ...A, inset: 0 }}>
              <g fill="#070a0b">
                <circle cx="100" cy="54" r="24" />
                <path d="M 62 94 Q 100 80 138 94 L 152 288 L 128 288 L 128 376 L 106 376 L 100 290 L 94 376 L 72 376 L 72 288 L 48 288 Z" />
              </g>
            </svg>
          )}
        </div>

        {/* Subtle polar night vignette framing the edges without dimming the words */}
        <div
          style={{
            ...A,
            inset: 0,
            background: "radial-gradient(ellipse 84% 74% at 50% 45%, transparent 56%, rgba(4,8,9,0.74) 100%)",
            pointerEvents: "none",
            zIndex: 5,
          }}
        />
      </div>

      {/* Deterministic 12 fps film grain */}
      <div
        style={{
          ...A,
          inset: 0,
          opacity: 0.055,
          backgroundImage:
            "repeating-radial-gradient(circle at 20% 30%, rgba(255,255,255,0.45) 0px, transparent 1px, rgba(0,0,0,0.45) 2px, transparent 3px)",
          backgroundSize: "7px 7px",
          backgroundPosition: `${(grainStep * 31) % 7}px ${(grainStep * 47) % 7}px`,
          mixBlendMode: "overlay",
          pointerEvents: "none",
          zIndex: 10,
        }}
      />
    </div>
  );
}
