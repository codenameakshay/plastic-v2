// Product Orbit — Scene 7: Calm Closing Studio Mark on Seamless White
// Target: 1920x1080 (adapts to 1080x1920), 50 fps, 2.04 s (102 frames)
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height }: { time: number; width: number; height: number }) {
  const CONFIG = {
    productName: "PEBBLE ONE",
    subline: "CONCEPT AUDIO",
    accent: "#E09F1F", // Saffron
    studioBg: "#F6F6F6",
    body: "tall" as "tall" | "square" | "round", // outer silhouette: "tall" (3:4 pebble), "square", or "round"
    loop: true, // true: woven side lanyard loop ear; false: clean unbroken silhouette
    surface: "polymer" as "polymer" | "metal", // "polymer": matte charcoal linework; "metal": satin steel linework
    face: {
      slot: "grille" as "grille" | "bar" | "none", // top feature: "grille", "bar", or "none"
      dial: "audio" as "audio" | "sun" | "ring" | "none", // upper-middle dial: "audio", "sun", "ring", or "none"
      button: true, // lower-center accent button; turning slot, dial, and button all off gives a clean designed front
    },
    fontDisplay: "Space Grotesk",
    fontMono: "IBM Plex Mono",
    settleDuration: 0.48,
    duration: 2.04,
  };

  const isPortrait = height > width;
  const shortSide = Math.min(width, height);
  const clamp01 = (v: number) => Math.max(0, Math.min(1, v));
  const easeOutQuint = (u: number) => 1 - Math.pow(1 - clamp01(u), 5);

  const settle = easeOutQuint(clamp01(time / CONFIG.settleDuration));
  const scale = 0.94 + 0.06 * settle;
  const opacity = clamp01(time / 0.14);

  const markSize = shortSide * (isPortrait ? 0.172 : 0.152);
  const maxTextW = width * (isPortrait ? 0.80 : 0.54);
  const nameSize = Math.min(shortSide * (isPortrait ? 0.072 : 0.058), maxTextW / Math.max(4, CONFIG.productName.length * 0.72));
  const baseSubSize = Math.max(15, nameSize * 0.38);
  const subSize = CONFIG.subline
    ? Math.min(baseSubSize, Math.max(12, (width * (isPortrait ? 0.88 : 0.78)) / Math.max(1, CONFIG.subline.length * 0.86)))
    : baseSubSize;

  // Build the closing mark from the exact asymmetric pebble language across tall, square, and round:
  // asymmetric pebble shell + slim top speaker slot + small round screen + large lower-center accent button + side loop
  const bodyPath =
    CONFIG.body === "round"
      ? "M 50 14 A 36 36 0 1 1 49.99 14 Z"
      : CONFIG.body === "square"
      ? "M 32 14 L 74 14 Q 86 14 86 26 L 86 64 Q 86 86 64 86 L 28 86 Q 14 86 14 72 L 14 34 Q 14 14 32 14 Z"
      : "M 37 10 L 66 10 Q 77 10 77 21 L 77 67 Q 77 90 56 90 L 33 90 Q 21 90 21 78 L 21 31 Q 21 10 37 10 Z";

  const loopPath =
    CONFIG.body === "round"
      ? "M 82 35 C 94 31, 96 52, 85 52"
      : CONFIG.body === "square"
      ? "M 86 33 C 97 29, 98 51, 86 49"
      : "M 77 31 C 90 26, 91 51, 77 48";

  const spk =
    CONFIG.body === "round"
      ? { x1: 38, x2: 62, y: 29 }
      : CONFIG.body === "square"
      ? { x1: 36, x2: 64, y: 27 }
      : { x1: 38, x2: 60, y: 23 };

  const scr =
    CONFIG.body === "round"
      ? { cx: 50, cy: 43, r: 5.5 }
      : CONFIG.body === "square"
      ? { cx: 50, cy: 42, r: 5.8 }
      : { cx: 49, cy: 38, r: 5.8 };

  const btn =
    CONFIG.body === "round"
      ? { cx: 50, cy: 65, r: 12.5 }
      : CONFIG.body === "square"
      ? { cx: 50, cy: 64, r: 13 }
      : { cx: 49, cy: 64, r: 13.5 };

  const strokeCol = CONFIG.surface === "metal" ? "#454A54" : "#2D2F34";
  const isCleanFront = CONFIG.face.slot === "none" && CONFIG.face.dial === "none" && !CONFIG.face.button;
  const vbW = CONFIG.loop ? 104 : 100;

  return (
    <div
      style={{
        width,
        height,
        position: "relative",
        background: CONFIG.studioBg,
        display: "flex",
        flexDirection: "column",
        alignItems: "center",
        justifyContent: "center",
        overflow: "hidden",
      }}
    >
      <div
        style={{
          position: "relative",
          zIndex: 1,
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          transform: `scale(${scale.toFixed(4)})`,
          opacity,
        }}
      >
        {/* Minimalist product-echoing geometric mark drawn from body, loop, surface, and face */}
        <svg width={markSize} height={markSize} viewBox={`0 0 ${vbW} 100`}>
          {CONFIG.loop && (
            <path
              d={loopPath}
              fill="none"
              style={{ stroke: strokeCol, strokeWidth: 4.5, strokeLinecap: "round" }}
            />
          )}
          <path
            d={bodyPath}
            fill="none"
            style={{ stroke: strokeCol, strokeWidth: 5.5, strokeLinejoin: "round" }}
          />
          {CONFIG.face.slot === "grille" && (
            <line
              x1={spk.x1}
              y1={spk.y}
              x2={spk.x2}
              y2={spk.y}
              style={{ stroke: strokeCol, strokeWidth: 4, strokeLinecap: "round" }}
            />
          )}
          {CONFIG.face.slot === "bar" && (
            <line
              x1={spk.x1 - 3}
              y1={spk.y}
              x2={spk.x2 + 3}
              y2={spk.y}
              style={{ stroke: strokeCol, strokeWidth: 2.6, strokeLinecap: "round", opacity: 0.72 }}
            />
          )}
          {CONFIG.face.dial === "audio" && (
            <circle
              cx={scr.cx}
              cy={scr.cy}
              r={scr.r}
              fill="none"
              style={{ stroke: strokeCol, strokeWidth: 3.4 }}
            />
          )}
          {CONFIG.face.dial === "sun" && (
            <g>
              <circle
                cx={scr.cx}
                cy={scr.cy}
                r={scr.r + 1.4}
                fill="none"
                style={{ stroke: strokeCol, strokeWidth: 3.0 }}
              />
              <path
                d={`M ${scr.cx - 4.2} ${scr.cy + 1.2} A 4.2 4.2 0 0 1 ${scr.cx + 4.2} ${scr.cy + 1.2} Z`}
                fill={CONFIG.accent}
              />
              <line
                x1={scr.cx - 5.2}
                y1={scr.cy + 1.8}
                x2={scr.cx + 5.2}
                y2={scr.cy + 1.8}
                style={{ stroke: strokeCol, strokeWidth: 2.0, strokeLinecap: "round" }}
              />
            </g>
          )}
          {CONFIG.face.dial === "ring" && (
            <g>
              <circle
                cx={scr.cx}
                cy={scr.cy}
                r={scr.r + 2.4}
                fill="none"
                style={{ stroke: strokeCol, strokeWidth: 3.2 }}
              />
              <circle
                cx={scr.cx}
                cy={scr.cy}
                r={scr.r - 1.6}
                fill="none"
                style={{ stroke: strokeCol, strokeWidth: 2.0, opacity: 0.75 }}
              />
              <circle cx={scr.cx} cy={scr.cy - scr.r - 2.4} r={1.8} fill={CONFIG.accent} />
            </g>
          )}
          {CONFIG.face.button && <circle cx={btn.cx} cy={btn.cy} r={btn.r} fill={CONFIG.accent} />}
          {isCleanFront && (
            <g>
              <g transform="translate(50 50) scale(0.74) translate(-50 -50)">
                <path
                  d={bodyPath}
                  fill="none"
                  style={{ stroke: strokeCol, strokeWidth: 2.4, strokeLinejoin: "round", opacity: 0.34 }}
                />
              </g>
              <circle cx={btn.cx} cy={btn.cy - 4} r={5.5} fill={CONFIG.accent} />
            </g>
          )}
        </svg>

        <div
          style={{
            marginTop: shortSide * 0.022,
            fontFamily: `"${CONFIG.fontDisplay}", sans-serif`,
            fontSize: nameSize,
            fontWeight: 700,
            letterSpacing: "0.18em",
            paddingLeft: "0.18em",
            color: "#2C2E33",
            textTransform: "uppercase",
            whiteSpace: "nowrap",
          }}
        >
          {CONFIG.productName}
        </div>

        <div
          style={{
            marginTop: shortSide * 0.008,
            fontFamily: `"${CONFIG.fontMono}", monospace`,
            fontSize: subSize,
            fontWeight: 400,
            letterSpacing: "0.24em",
            paddingLeft: "0.24em",
            color: "#7C8088",
            textTransform: "uppercase",
            whiteSpace: "nowrap",
          }}
        >
          {CONFIG.subline}
        </div>
      </div>
    </div>
  );
}
