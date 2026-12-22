// size: 1920x1080 (adapts to 1080x1920)
// App journey: "point" fills ~half the frame width with the blue pin as big as the letter "o" on a horizontal blue
// route ribbon; the pin detaches and rides the ribbon flanked by speed lines, scales open into the traveller clip,
// then tilts diagonally and pitches into a 3D perspective road while the puck flattens smoothly like a coin on the road.
// Pair with templates/lens-warp.glsl on top (23-28s).
// Edit CONFIG only. Times are seconds from the start of THIS clip.
// Assets (optional): travellerClip = road/scooter travel video revealed inside the blue navigation pin.
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, width, height, assets }) {
  const CONFIG = {
    bg: "#ffffff",
    darkTile: "#1d1d1d",
    accent: "#0472fb",
    placePrefix: "HARBOUR",
    oWordBefore: "p",
    oWordAfter: "int",
    // Key timings (clip runs ~5.70s, global 23.17s - 28.87s)
    launchStart: 1.05,
    launchEnd: 2.25,
    travellerOpenStart: 3.35,
    travellerOpenEnd: 4.20,
    letterboxOutStart: 3.60,
    letterboxOutEnd: 4.10,
    tiltDiagStart: 4.42,
    tiltDiagEnd: 5.02,
    tilt3DStart: 4.98,
    tilt3DEnd: 5.66,
    blurSamples: 6,
  };

  const C = CONFIG;
  const A = { position: "absolute" };
  const clamp = (x, a, b) => Math.max(a, Math.min(b, x));
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x, 0, 1), 3);
  const easeInCubic = (x) => Math.pow(clamp(x, 0, 1), 3);
  const easeInOutCubic = (x) => {
    const t = clamp(x, 0, 1);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };
  const easeOutBack = (x) => {
    const t = clamp(x, 0, 1);
    const c1 = 1.35;
    const c3 = c1 + 1;
    return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2);
  };

  const portrait = height > width;
  const W = portrait ? 1080 : 1920;
  const H = portrait ? 1920 : 1080;
  const fitScale = Math.min(width / W, height / H);

  const travellerClip = assets && assets.travellerClip;

  const parseHex = (hex) => {
    const h = (hex || "#000000").replace("#", "");
    const full = h.length === 3 ? h.split("").map((c) => c + c).join("") : h;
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
    return `rgba(${r},${g},${b},${clamp(a, 0, 1).toFixed(3)})`;
  };
  const ribbonMid = mixHex(C.accent, "#ffffff", 0.315);
  const ribbonLight = mixHex(C.accent, "#ffffff", 0.38);
  const ribbonDark = mixHex(ribbonMid, "#000000", 0.07);
  const domeLight = mixHex(C.accent, "#ffffff", 0.34);
  const domeDark = mixHex(C.accent, "#000000", 0.34);
  const shadowBase = mixHex(C.accent, "#000000", 0.46);

  // Deterministic straight speed lines flanking the blue stripe (top-track lens-warp.glsl bends them organically!)
  const speedLines = [
    { yOff: -162, len: 920, speed: 2500, phase: 0.08, thick: 4.2, op: 0.68 },
    { yOff: -138, len: 740, speed: 3050, phase: 0.42, thick: 3.0, op: 0.52 },
    { yOff: -116, len: 1040, speed: 3500, phase: 0.72, thick: 4.5, op: 0.78 },
    { yOff: 116, len: 980, speed: 3350, phase: 0.25, thick: 4.5, op: 0.78 },
    { yOff: 138, len: 780, speed: 2850, phase: 0.62, thick: 3.2, op: 0.54 },
    { yOff: 162, len: 880, speed: 2550, phase: 0.88, thick: 4.0, op: 0.64 },
  ];

  const renderFrame = (t) => {
    // 1. Word & dark tile exit left cleanly ahead of pin launch (1.05 -> 2.25s)
    const launchP = easeInOutCubic((t - C.launchStart) / (C.launchEnd - C.launchStart));
    const pinLaunchOffset = Math.sin(launchP * Math.PI) * 160;
    const wordSlideX = -easeInCubic(clamp((t - C.launchStart) / 1.05, 0, 1)) * (W * 1.35);
    const darkTileX = -launchP * (W * 1.15);

    // 2. Pin grows heroically and opens into live traveller clip (3.35 -> 4.20s)
    const openP = easeOutBack((t - C.travellerOpenStart) / (C.travellerOpenEnd - C.travellerOpenStart));
    const videoOp = easeInOutCubic((t - (C.travellerOpenStart + 0.08)) / 0.50);

    // 3. Cinema letterbox bars (24.5% pre-lens -> ~16% on screen under lens-warp, retracting cleanly as traveller opens)
    const lbOut = easeInOutCubic((t - C.letterboxOutStart) / (C.letterboxOutEnd - C.letterboxOutStart));
    const letterboxH = (1 - lbOut) * (H * 0.245);

    // 4. Diagonal tilt (-28 deg) then 3D perspective road pitch (4.42 -> 5.66s)
    const diagP = easeInOutCubic((t - C.tiltDiagStart) / (C.tiltDiagEnd - C.tiltDiagStart));
    const p3d = easeInOutCubic((t - C.tilt3DStart) / (C.tilt3DEnd - C.tilt3DStart));

    // Road plane tilts cleanly with generous 1100px perspective so trapezoid tapers smoothly to top edge
    const rotZ = -28 * diagP + (-90 - -28) * p3d;
    const rotX = 64 * p3d;
    const roadShiftY = p3d * (portrait ? 24 : 18);

    // Fade traveller footage smoothly into glossy blue map puck right at the 3D handoff (5.32 -> 5.68s)
    const puckP = easeInOutCubic((t - 5.32) / 0.36);

    // Word & pin proportions scale cleanly for any word length (3-14+ letters) while staying exact for 5-letter "point"
    const beforeLen = C.oWordBefore.length;
    const afterLen = C.oWordAfter.length;
    const wordSizeFactor = Math.min(1, 5 / Math.max(3, beforeLen + 1 + afterLen));
    const wordFontSize = Math.round((portrait ? 245 : 286) * wordSizeFactor);
    const basePinD = Math.round((portrait ? 136 : 158) * wordSizeFactor);
    const ribbonH = portrait ? 168 : 186;
    // Grow ribbon as lens-warp eases off (4.0 -> 5.1s) so 3D receding road matches social-post width
    const ribbonWiden = 1 + easeInOutCubic((t - 4.0) / 1.1) * 1.15;
    const curRibbonH = ribbonH * ribbonWiden;

    // Pin grows into big traveller circle (~465px diameter when lens flattens at 28.0s), then flattens like a coin!
    const openTargetD = portrait ? 416 : 466;
    const pinD = basePinD + (openTargetD - basePinD) * openP;
    const prefixFontSize = Math.min(portrait ? 36 : 42, Math.round((portrait ? 480 : 620) / Math.max(7, C.placePrefix.length * 1.15)));
    const prefixLeft =
      beforeLen === 1 && afterLen === 3 && C.placePrefix.length <= 8
        ? (portrait ? -185 : -210)
        : -(beforeLen * wordFontSize * 0.56 + basePinD * 0.5 + 14 * wordSizeFactor);
    // Coin flattening: vertical squash from 1.0 -> 0.42 (horizontal coin ellipse, NEVER a tall egg!)
    const coinScaleX = 1.0 + p3d * 0.10;
    const coinScaleY = 1.0 - p3d * 0.58;
    // Directional arrow orbits cleanly from 0 deg (right) -> -28 deg (diagonal) -> -90 deg (straight up along road!)
    const arrowAngleDeg = rotZ;

    // Speed lines fade cleanly as road enters 3D
    const linesOp = clamp((t - 1.15) / 0.45, 0, 1) * (1 - p3d * 0.94);

    // Pin screen position during launch moves along tilted ribbon axis, then centers dead-on road
    const rad = (rotZ * Math.PI) / 180;
    const pinScreenX = W / 2 + Math.cos(rad) * pinLaunchOffset;
    const pinScreenY = H / 2 + roadShiftY + Math.sin(rad) * pinLaunchOffset * (1 - p3d * 0.5);

    return (
      <div
        style={{
          ...A,
          left: 0,
          top: 0,
          width: W,
          height: H,
          background: C.bg,
          overflow: "hidden",
          fontFamily: "Plus Jakarta Sans, Inter, sans-serif",
        }}
      >
        {/* 3D Perspective Stage for the Blue Route Road, Dark Panel, Word, and Speed Lines */}
        <div
          style={{
            ...A,
            inset: 0,
            perspective: "1100px",
            perspectiveOrigin: "50% 0%",
            overflow: "hidden",
          }}
        >
          <div
            style={{
              ...A,
              left: "50%",
              top: "50%",
              width: W * 2.4,
              height: H * 2.6,
              transform: `translate(-50%, -50%) translateY(${roadShiftY}px) rotateX(${rotX}deg) rotateZ(${rotZ}deg)`,
            }}
          >
            {/* Dark "point" panel exiting left during launch */}
            {launchP < 0.99 ? (
              <div
                style={{
                  ...A,
                  left: "50%",
                  top: "50%",
                  width: portrait ? W * 0.86 : W * 0.72,
                  height: "100%",
                  transform: `translate(calc(-50% + ${darkTileX}px), -50%)`,
                  background: C.darkTile,
                }}
              />
            ) : null}

            {/* Crisp horizontal speed lines flanking the blue ribbon (lens-warp.glsl curves them!) */}
            {linesOp > 0.01 ? (
              <div style={{ ...A, inset: 0, opacity: linesOp }}>
                <svg
                  width={W * 2.4}
                  height={H * 2.6}
                  viewBox={`0 0 ${W * 2.4} ${H * 2.6}`}
                  style={{ ...A, inset: 0 }}
                >
                  {[-170, -145, -118, 118, 145, 170].map((off, idx) => {
                    const cy = H * 1.3 + off;
                    return (
                      <line
                        key={`rail-${idx}`}
                        x1={0}
                        y1={cy}
                        x2={W * 2.4}
                        y2={cy}
                        stroke={Math.abs(off) < 130 ? "rgba(52,60,72,0.62)" : "rgba(115,126,142,0.42)"}
                        strokeWidth={Math.abs(off) < 130 ? 3.8 : 2.2}
                      />
                    );
                  })}
                </svg>
                {speedLines.map((sl, i) => {
                  const travel = (t * sl.speed + sl.phase * 2800) % 4400;
                  const x = W * 2.4 - travel;
                  const y = H * 1.3 + sl.yOff;
                  return (
                    <div
                      key={`sl-${i}`}
                      style={{
                        ...A,
                        left: x,
                        top: y,
                        width: sl.len,
                        height: sl.thick,
                        borderRadius: 999,
                        background: `linear-gradient(90deg, rgba(80,90,105,0) 0%, rgba(55,65,80,${Math.min(0.85, sl.op + 0.12)}) 50%, rgba(80,90,105,0) 100%)`,
                      }}
                    />
                  );
                })}
              </div>
            ) : null}

            {/* Hero Horizontal Blue Route Ribbon extending way past viewport so 3D road runs flush to top & bottom */}
            <div
              style={{
                ...A,
                left: "-120%",
                top: "50%",
                width: "340%",
                height: curRibbonH,
                transform: "translateY(-50%)",
                background: `linear-gradient(180deg, ${ribbonLight} 0%, ${ribbonMid} 50%, ${ribbonDark} 100%)`,
              }}
            />

            {/* "HARBOUR" + bold "p [gap=o] int" aligned around the blue pin */}
            {wordSlideX > -W * 1.25 ? (
              <div
                style={{
                  ...A,
                  left: "50%",
                  top: "50%",
                  transform: `translate(calc(-50% + ${wordSlideX}px), -50%)`,
                  opacity: 1 - clamp((launchP - 0.50) / 0.35, 0, 1),
                }}
              >
                <div
                  style={{
                    ...A,
                    left: prefixLeft,
                    top: portrait ? -148 : -168,
                    fontSize: prefixFontSize,
                    fontWeight: 700,
                    letterSpacing: 3.4,
                    color: "#9a9a9a",
                    whiteSpace: "nowrap",
                  }}
                >
                  {C.placePrefix}
                </div>
                <div
                  style={{
                    ...A,
                    left: 0,
                    top: 0,
                    fontSize: wordFontSize,
                    fontWeight: 800,
                    color: "#ffffff",
                    letterSpacing: -8.5 * wordSizeFactor,
                    lineHeight: 1,
                    whiteSpace: "nowrap",
                  }}
                >
                  <span
                    style={{
                      ...A,
                      right: basePinD * 0.5 + 14 * wordSizeFactor,
                      top: 0,
                      transform: "translateY(-55%)",
                    }}
                  >
                    {C.oWordBefore}
                  </span>
                  <span
                    style={{
                      ...A,
                      left: basePinD * 0.5 + 14 * wordSizeFactor,
                      top: 0,
                      transform: "translateY(-55%)",
                    }}
                  >
                    {C.oWordAfter}
                  </span>
                </div>
              </div>
            ) : null}
          </div>
        </div>

        {/* Screen-space Coin Puck & Traveller Circle Layer: flattens horizontally like a coin on the 3D road! */}
        <div
          style={{
            ...A,
            left: pinScreenX,
            top: pinScreenY,
            width: pinD,
            height: pinD,
            transform: `translate(-50%, -50%) scale(${coinScaleX}, ${coinScaleY})`,
          }}
        >
          {/* Soft contact shadow beneath the flattened coin on the 3D road */}
          {p3d > 0.05 ? (
            <div
              style={{
                ...A,
                left: "-2%",
                top: "10%",
                width: "104%",
                height: "104%",
                borderRadius: "50%",
                background: withAlpha(shadowBase, 0.28 * p3d),
                filter: "blur(8px)",
              }}
            />
          ) : null}

          {/* Orbiting Directional Pointer (rotates smoothly with ribbon -> points straight up at 12 o'clock on 3D road!) */}
          <div
            style={{
              ...A,
              inset: 0,
              transform: `rotate(${arrowAngleDeg}deg)`,
            }}
          >
            <svg
              width={pinD * 0.36}
              height={pinD * 0.40}
              viewBox="0 0 44 48"
              style={{
                ...A,
                left: pinD * 0.94,
                top: "50%",
                transform: "translateY(-50%)",
                opacity: 1,
                overflow: "visible",
              }}
            >
              <polygon
                points="4,6 38,24 4,42"
                fill={C.accent}
                stroke={C.accent}
                strokeWidth={5}
                strokeLinejoin="round"
              />
              <polygon points="10,16 25,24 10,32" fill="#ffffff" />
            </svg>
          </div>

          {/* Circular White-Ringed Navigation Badge -> Traveller Window -> Flat Glossy Blue Coin Puck */}
          <div
            style={{
              ...A,
              inset: 0,
              borderRadius: "50%",
              border: `${Math.round(pinD * 0.095)}px solid #ffffff`,
              boxSizing: "border-box",
              overflow: "hidden",
              background: C.accent,
              boxShadow:
                p3d > 0.2
                  ? `0 10px 28px ${withAlpha(C.accent, 0.34)}`
                  : "0 10px 26px rgba(0,0,0,0.22)",
            }}
          >
            {/* Live scooter / road traveller video inside circle (fades cleanly into glossy blue puck at handoff) */}
            {videoOp > 0.01 && puckP < 0.99 ? (
              travellerClip ? (
                <img
                  src={travellerClip.url}
                  style={{
                    ...A,
                    inset: 0,
                    width: "100%",
                    height: "100%",
                    objectFit: "cover",
                    opacity: videoOp * (1 - puckP),
                    transform: "scale(1.18)",
                  }}
                />
              ) : (
                <div
                  style={{
                    ...A,
                    inset: 0,
                    opacity: videoOp * (1 - puckP),
                    background: "linear-gradient(135deg, #16a34a 0%, #38bdf8 55%, #1e293b 100%)",
                  }}
                />
              )
            ) : null}

            {/* Glossy blue coin dome surface fading in smoothly at 28.5-28.87s */}
            {puckP > 0.01 ? (
              <div
                style={{
                  ...A,
                  inset: 0,
                  opacity: puckP,
                  background:
                    `radial-gradient(circle at 44% 34%, ${domeLight} 0%, ${C.accent} 58%, ${domeDark} 100%)`,
                }}
              />
            ) : null}
          </div>
        </div>

        {/* Cinema Letterbox Bars (retract cleanly as traveller opens) */}
        {letterboxH > 1 ? (
          <>
            <div style={{ ...A, left: 0, top: 0, width: W, height: letterboxH, background: "#000000" }} />
            <div style={{ ...A, left: 0, bottom: 0, width: W, height: letterboxH, background: "#000000" }} />
          </>
        ) : null}
      </div>
    );
  };

  // MotionBlur during fast word launch & diagonal/3D whip
  const fastMove =
    (time >= C.launchStart && time <= C.launchEnd) ||
    (time >= C.tiltDiagStart && time <= C.tilt3DEnd);

  return (
    <div style={{ ...A, left: 0, top: 0, width, height, background: C.bg, overflow: "hidden" }}>
      <div
        style={{
          ...A,
          left: (width - W * fitScale) / 2,
          top: (height - H * fitScale) / 2,
          width: W,
          height: H,
          transformOrigin: "0 0",
          transform: `scale(${fitScale})`,
          overflow: "hidden",
        }}
      >
        <MotionBlur
          time={time}
          shutter={fastMove ? 180 : 0}
          samples={C.blurSamples}
          render={renderFrame}
        />
      </div>
    </div>
  );
}
