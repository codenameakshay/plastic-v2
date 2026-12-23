// size: 1920x1080 or 1080x1920
// Story trailer — Scene 1: Aged folded archival title page slammed by red rubber stamp, then plunges into the ink.
// Edit CONFIG only. Times are seconds from the start of THIS clip (24 fps).
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, fps, width, height, assets }) {
  const CONFIG = {
    title: "frankenstein",
    subtitleTop: "VOL. I  —  INGOLSTADT  —  MDCCCXVIII",
    stampTop: "INGOLSTADT 1818",
    stampMid: "SEALED",
    stampBot: "PRIVATE EDITION",
    paper: "#c6ba9c",
    ink: "#0a1316",
    accent: "#a21b19",
    titleFont: "Playfair Display",
    stampFont: "Courier Prime",
    stampStart: 0.042,
    stampLand: 0.125,
    zoomStart: 0.75,
    zoomEnd: 1.458,
    duration: 1.5,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const isPortrait = height > width;
  const clamp01 = (v) => Math.max(0, Math.min(1, v));
  const easeOutCubic = (u) => 1 - Math.pow(1 - u, 3);
  const smoothstep = (u) => u * u * (3 - 2 * u);

  // Auto-fit massive tight Didone title filling ~88% of canvas width for any length (3 to 16+ letters)
  const titleText = String(C.title || "");
  const targetWidthRatio = isPortrait ? 0.84 : 0.89;
  const maxFontH = isPortrait ? height * 0.24 : height * 0.50;
  const charWFactor = 0.435;
  const fittedSize = Math.min(
    maxFontH,
    (width * targetWidthRatio) / Math.max(2.2, titleText.length * charWFactor)
  );
  const titleSize = Math.max(56, Math.round(fittedSize));

  // Bold oversized archival rubber stamp
  const stampW = Math.round(Math.min(width * (isPortrait ? 0.74 : 0.46), height * 0.70));
  const stampH = Math.round(stampW * 0.46);
  const fitStampLine = (text, baseFs, baseLs, maxW) => {
    const n = Math.max(1, String(text || "").length);
    const est = n * (baseFs * 0.65 + baseLs) - baseLs;
    if (est <= maxW) return { fs: baseFs, ls: baseLs };
    const scale = maxW / est;
    return { fs: Math.max(12, Math.floor(baseFs * scale)), ls: Math.max(1, Math.floor(baseLs * scale)) };
  };
  const stTopFit = fitStampLine(C.stampTop, 26, 4, 352);
  const stMidFit = fitStampLine(C.stampMid, 58, 8, 352);
  const stBotFit = fitStampLine(C.stampBot, 23, 4, 352);

  // Subtle living paper grain (12 fps stepped, deterministic)
  const grainStep = Math.floor(time * 12);
  const gx = ((grainStep * 37) % 19) - 9;
  const gy = ((grainStep * 53) % 19) - 9;

  const isStampFast = time >= C.stampStart - 0.02 && time <= C.stampLand + 0.04;
  const isZoomFast = time >= C.zoomStart + 0.06 && time <= C.zoomEnd + 0.04;

  // Uneven hand-torn deckled outer paper border polygon (leaves a dark archival table rim around page)
  const deckleClip =
    "polygon(0.8% 1.2%, 9% 0.6%, 18% 1.3%, 29% 0.7%, 41% 1.2%, 53% 0.5%, 64% 1.1%, 76% 0.6%, 88% 1.2%, 99.1% 0.9%, 99.4% 14%, 98.9% 29%, 99.5% 46%, 98.8% 63%, 99.4% 81%, 99.0% 98.8%, 87% 99.3%, 74% 98.7%, 61% 99.4%, 49% 98.8%, 36% 99.3%, 23% 98.7%, 11% 99.2%, 0.9% 98.9%, 0.5% 82%, 1.1% 65%, 0.6% 48%, 1.2% 31%, 0.6% 15%)";

  const renderScene = (t) => {
    // Recoil shake right after stamp hits
    const recoilT = t - C.stampLand;
    let shakeX = 0;
    let shakeY = 0;
    let shakeRot = 0;
    if (recoilT >= 0 && recoilT < 0.16) {
      const decay = Math.pow(1 - recoilT / 0.16, 2);
      shakeX = Math.sin(recoilT * 115) * width * 0.007 * decay;
      shakeY = Math.cos(recoilT * 145) * height * 0.010 * decay;
      shakeRot = Math.sin(recoilT * 95) * 0.75 * decay;
    }

    // Slow creeping push, then dramatic power-curve zoom straight into dark ink stroke
    const holdU = clamp01((t - C.stampLand) / Math.max(0.1, C.zoomStart - C.stampLand));
    const zoomU = clamp01((t - C.zoomStart) / Math.max(0.1, C.zoomEnd - C.zoomStart));
    const camScale = 1 + 0.06 * smoothstep(holdU) + 12.5 * Math.pow(zoomU, 2.75);

    // Stamp slam transform
    const stU = clamp01((t - C.stampStart) / Math.max(0.02, C.stampLand - C.stampStart));
    const stVisible = t >= C.stampStart;
    const stScale = 3.4 - 2.4 * easeOutCubic(stU);
    const stOpacity = stVisible ? Math.min(0.95, 0.30 + 0.65 * stU) : 0;

    // Final darkness veil as camera enters solid black ink stroke (last 3 frames)
    const blackoutU = clamp01((t - (C.zoomEnd - 0.11)) / 0.11);
    const blackoutOpacity = Math.pow(blackoutU, 1.5);

    const paperDark = `color-mix(in srgb, ${C.paper} 78%, #5e4e35)`;
    const stampDeep = `color-mix(in srgb, ${C.accent} 85%, #240404)`;

    return (
      <div
        style={{
          ...A,
          inset: 0,
          width,
          height,
          overflow: "hidden",
          background: "#12100c",
        }}
      >
        <div
          style={{
            ...A,
            inset: 0,
            transform: `translate(${shakeX.toFixed(2)}px, ${shakeY.toFixed(2)}px) scale(${camScale.toFixed(4)}) rotate(${shakeRot.toFixed(3)}deg)`,
            transformOrigin: "50% 50%",
          }}
        >
          {/* Uneven deckled aged book title page */}
          <div
            style={{
              ...A,
              inset: 0,
              clipPath: deckleClip,
              WebkitClipPath: deckleClip,
              background: `radial-gradient(ellipse at 48% 46%, ${C.paper} 0%, ${paperDark} 100%)`,
            }}
          >
            {/* Primary stained parchment texture */}
            {assets && assets.paper ? (
              <img
                src={assets.paper.url}
                style={{
                  ...A,
                  inset: -16,
                  width: width + 32,
                  height: height + 32,
                  objectFit: "cover",
                  opacity: 0.54,
                  mixBlendMode: "multiply",
                  filter: "sepia(0.24) contrast(1.14) brightness(1.02)",
                }}
              />
            ) : null}

            {/* Real folded paper creases texture */}
            {assets && assets.paperFold ? (
              <img
                src={assets.paperFold.url}
                style={{
                  ...A,
                  inset: -16,
                  width: width + 32,
                  height: height + 32,
                  objectFit: "cover",
                  opacity: 0.28,
                  mixBlendMode: "multiply",
                  filter: "grayscale(0.6) contrast(1.22)",
                }}
              />
            ) : null}

            {/* Crisp physical fold creases, foxing stains & fine paper fibres */}
            <svg width={width} height={height} viewBox="0 0 1920 1080" preserveAspectRatio="none" style={{ ...A, inset: 0, pointerEvents: "none" }}>
              {/* Vertical & horizontal book-folio fold creases */}
              <line x1="960" y1="0" x2="956" y2="1080" stroke="rgba(42,31,18,0.20)" style={{ strokeWidth: 3 }} />
              <line x1="963" y1="0" x2="959" y2="1080" stroke="rgba(255,248,228,0.22)" style={{ strokeWidth: 2 }} />
              <line x1="0" y1="544" x2="1920" y2="538" stroke="rgba(42,31,18,0.16)" style={{ strokeWidth: 2.5 }} />
              <line x1="0" y1="547" x2="1920" y2="541" stroke="rgba(255,248,228,0.18)" style={{ strokeWidth: 1.5 }} />
              {/* Diagonal corner dog-ear crease */}
              <path d="M 1640 0 L 1920 260" stroke="rgba(46,34,20,0.20)" style={{ strokeWidth: 2.5 }} />
              {/* Organic paper fibres */}
              <path d="M 210 780 Q 228 770 245 776 M 1320 190 Q 1338 202 1352 195 M 640 160 Q 656 152 672 162 M 1180 890 Q 1202 882 1218 892 M 430 420 Q 445 415 456 426 M 1690 540 Q 1705 552 1720 544" fill="none" stroke="rgba(54,40,22,0.32)" style={{ strokeWidth: 1.4 }} />
            </svg>

            {/* Soft feathered organic foxing/water stains (no hard vector edges) */}
            <div
              style={{
                ...A,
                inset: 0,
                background:
                  "radial-gradient(ellipse 22% 18% at 18% 22%, rgba(92,66,34,0.16) 0%, transparent 72%), radial-gradient(ellipse 26% 20% at 82% 78%, rgba(84,58,28,0.18) 0%, transparent 70%), radial-gradient(ellipse 14% 14% at 75% 24%, rgba(96,70,36,0.11) 0%, transparent 68%)",
                pointerEvents: "none",
              }}
            />

            {/* Subtle aged corner vignette & deckled edge burn */}
            <div
              style={{
                ...A,
                inset: 0,
                background:
                  "radial-gradient(ellipse at 50% 50%, transparent 56%, rgba(28, 21, 12, 0.36) 100%)",
                boxShadow: "inset 0 0 28px rgba(32,24,14,0.42)",
              }}
            />

            {/* Subtle antique 1818 title-page running rule & volume line */}
            {C.subtitleTop ? (
              <div
                style={{
                  ...A,
                  left: "7%",
                  right: "7%",
                  top: isPortrait ? "12%" : "8%",
                  textAlign: "center",
                  fontFamily: `"${C.stampFont}", monospace`,
                  fontSize: Math.max(14, Math.round(Math.min(width, height) * 0.020)),
                  letterSpacing: "0.26em",
                  color: C.ink,
                  opacity: 0.56,
                  borderBottom: `1.5px solid rgba(10,19,22,0.34)`,
                  paddingBottom: Math.round(height * 0.012),
                  zIndex: 1,
                }}
              >
                {C.subtitleTop}
              </div>
            ) : null}

            {/* Bold tilted red rubber stamp behind/multiplied with title */}
            {stVisible ? (
              <div
                style={{
                  ...A,
                  left: "52%",
                  top: "50%",
                  width: stampW,
                  height: stampH,
                  marginLeft: -stampW / 2,
                  marginTop: -stampH / 2,
                  opacity: stOpacity,
                  mixBlendMode: "multiply",
                  transform: `rotate(-13deg) scale(${stScale.toFixed(4)})`,
                  transformOrigin: "50% 50%",
                  zIndex: 2,
                }}
              >
                <svg width={stampW} height={stampH} viewBox="0 0 420 190" style={{ display: "block", overflow: "visible" }}>
                  <defs>
                    <filter id="stamp-grunge" x="-8%" y="-8%" width="116%" height="116%">
                      <feTurbulence type="fractalNoise" baseFrequency="0.065" numOctaves="3" seed="7" result="noise" />
                      <feDisplacementMap in="SourceGraphic" in2="noise" scale="3.2" xChannelSelector="R" yChannelSelector="G" />
                    </filter>
                  </defs>
                  <g filter="url(#stamp-grunge)">
                    <rect
                      x="8"
                      y="8"
                      width="404"
                      height="174"
                      rx="7"
                      fill="none"
                      stroke={stampDeep}
                      style={{ strokeWidth: 9 }}
                    />
                    <rect
                      x="20"
                      y="20"
                      width="380"
                      height="150"
                      rx="4"
                      fill="none"
                      stroke={C.accent}
                      style={{ strokeWidth: 3, strokeDasharray: "12 3" }}
                    />
                    <text
                      x="210"
                      y="58"
                      fill={stampDeep}
                      style={{
                        fontFamily: `"${C.stampFont}", monospace`,
                        fontWeight: 700,
                        fontSize: `${stTopFit.fs}px`,
                        letterSpacing: `${stTopFit.ls}px`,
                        textAnchor: "middle",
                      }}
                    >
                      {C.stampTop}
                    </text>
                    <text
                      x="210"
                      y="116"
                      fill={C.accent}
                      style={{
                        fontFamily: `"${C.stampFont}", monospace`,
                        fontWeight: 700,
                        fontSize: `${stMidFit.fs}px`,
                        letterSpacing: `${stMidFit.ls}px`,
                        textAnchor: "middle",
                      }}
                    >
                      {C.stampMid}
                    </text>
                    <text
                      x="210"
                      y="154"
                      fill={stampDeep}
                      style={{
                        fontFamily: `"${C.stampFont}", monospace`,
                        fontWeight: 700,
                        fontSize: `${stBotFit.fs}px`,
                        letterSpacing: `${stBotFit.ls}px`,
                        textAnchor: "middle",
                      }}
                    >
                      {C.stampBot}
                    </text>
                  </g>
                </svg>
              </div>
            ) : null}

            {/* Giant heavy tight Didone lowercase title filling ~88% of canvas width */}
            <div
              style={{
                ...A,
                inset: 0,
                display: "flex",
                alignItems: "center",
                justifyContent: "center",
                padding: `0 ${Math.round(width * 0.03)}px`,
                zIndex: 3,
              }}
            >
              <div
                style={{
                  fontFamily: `"${C.titleFont}", Georgia, serif`,
                  fontWeight: 900,
                  fontSize: titleSize,
                  lineHeight: 0.88,
                  letterSpacing: "-0.056em",
                  color: C.ink,
                  textAlign: "center",
                  whiteSpace: "nowrap",
                }}
              >
                {titleText}
              </div>
            </div>
          </div>
        </div>

        {/* Fine living paper film grain (100% deterministic) */}
        <div
          style={{
            ...A,
            inset: 0,
            opacity: 0.06,
            backgroundImage:
              "repeating-radial-gradient(circle at 25% 35%, rgba(20,16,10,0.5) 0px, transparent 1px, rgba(255,248,230,0.4) 2px, transparent 3px)",
            backgroundSize: "7px 7px",
            backgroundPosition: `${gx}px ${gy}px`,
            mixBlendMode: "multiply",
            pointerEvents: "none",
          }}
        />

        {/* Darkness entry into black ink stroke at end of plunge */}
        {blackoutOpacity > 0.001 ? (
          <div
            style={{
              ...A,
              inset: 0,
              background: "#0a0d0e",
              opacity: blackoutOpacity,
              zIndex: 10,
            }}
          />
        ) : null}
      </div>
    );
  };

  if (isStampFast || isZoomFast) {
    return (
      <div style={{ ...A, inset: 0, width, height, overflow: "hidden" }}>
        <MotionBlur
          time={time}
          fps={fps || 24}
          shutter={180}
          samples={isZoomFast ? 20 : 16}
          render={renderScene}
        />
      </div>
    );
  }
  return renderScene(time);
}
