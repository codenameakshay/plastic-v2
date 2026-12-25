// size: 1920x1080 (16:9) or 1080x1920 (9:16)
// Nature documentary — hidden-camera foreground observation layer with slow parallax.
// Modes: 'doorframe' | 'foliage' | 'window-mullion' | 'vignette-lens'.
// Optional real stock leaf/branch asset via assets.foreground (faded, blurred, slowly drifting).
// Edit CONFIG only. Times are seconds from the start of THIS clip.

export default function Graphic({ time, width, height, assets }) {
  const CONFIG = {
    mode: "doorframe",                    // 'doorframe' | 'foliage' | 'window-mullion' | 'vignette-lens'
    tint: "#1A3230",                      // Deep cool teal-green shadow tint matching film grade
    accent: "#4E786E",                    // Muted eucalyptus leaf highlight tint (derives from brand/grade)
    duration: 4.25,                       // Clip duration in seconds
    parallaxShift: 0.045,                 // Slow horizontal observer drift (fraction of width)
    direction: 1,                         // 1 = drift left->right, -1 = right->left
    side: "left",                         // 'left' | 'right' | 'both' (for doorframe/foliage placement)
    edgeWidth: 0.16,                      // Frame occlusion width (fraction of frame width)
    opacity: 0.78,                        // Foreground layer strength (0..1)
    vignetteStrength: 0.56,               // Use 0.54–0.60 when alone; set 0 when stacked above another vignette pass
    blurPx: 14,                           // Out-of-focus foreground optical softness (px at 1080p)
    useAsset: false,                      // When true and assets.foreground is bound, overlays real stock foliage
  };

  const C = CONFIG;
  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const easeInOutSine = (u) => -(Math.cos(Math.PI * clamp(u, 0, 1)) - 1) / 2;

  const hexToRgb = (hex) => {
    const h = String(hex || "#1A3230").replace("#", "");
    const f = h.length === 3 ? h.split("").map((c) => c + c).join("") : h.slice(0, 6);
    const n = parseInt(f, 16) || 0;
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
  };
  const mixHex = (hexA, hexB, w) => {
    const [r1, g1, b1] = hexToRgb(hexA);
    const [r2, g2, b2] = hexToRgb(hexB);
    const k = clamp(w, 0, 1);
    const ch = (a, b) => Math.round(a * k + b * (1 - k)).toString(16).padStart(2, "0");
    return `#${ch(r1, r2)}${ch(g1, g2)}${ch(b1, b2)}`;
  };
  const rgba = (hex, a) => {
    const [r, g, b] = hexToRgb(hex);
    return `rgba(${r}, ${g}, ${b}, ${a})`;
  };

  const u = clamp(time / Math.max(0.1, C.duration), 0, 1);
  const eased = easeInOutSine(u);
  const unit = Math.min(width, height);
  const scaleBlur = C.blurPx * (unit / 1080);

  // Slow organic hidden-camera breathing drift
  const shiftX = (eased - 0.5) * width * C.parallaxShift * C.direction;
  const shiftY = Math.sin(u * Math.PI) * height * 0.008;
  const swayDeg = Math.sin(u * Math.PI * 1.4) * 1.6 * C.direction;

  const leafMid = mixHex(C.accent, C.tint, 0.52);
  const leafLight = mixHex(C.accent, "#C7DDD6", 0.68);

  const fgAsset = C.useAsset && assets && assets.foreground ? assets.foreground : null;

  // Helper: draw one soft organic botanical sprig cluster tucked cleanly against the frame edge
  const renderFoliageCluster = (sideName) => {
    const flip = sideName === "right" ? -1 : 1;
    const wBox = width * (height > width ? 0.34 : 0.24);
    const hBox = height * 1.06;
    const baseStyle = {
      position: "absolute",
      top: Math.round(-height * 0.04),
      [sideName]: Math.round(-wBox * 0.38),
      width: Math.round(wBox),
      height: Math.round(hBox),
      transform: `translate3d(${(shiftX * (sideName === "right" ? 0.65 : 0.75)).toFixed(2)}px, ${shiftY.toFixed(2)}px, 0) scaleX(${flip}) rotate(${swayDeg.toFixed(2)}deg)`,
      transformOrigin: "0% 25%",
      filter: `blur(${scaleBlur.toFixed(1)}px)`,
      opacity: C.opacity * 0.88,
      pointerEvents: "none",
    };

    // Pointed organic leaf silhouettes (tapered stems + blades, never floating ovals)
    const leafPaths = [
      { d: "M -8 6 Q 18 -2 40 16 Q 16 26 -8 6 Z", c: C.tint, o: 0.94 },
      { d: "M -6 18 Q 22 10 46 28 Q 18 38 -6 18 Z", c: leafMid, o: 0.86 },
      { d: "M -8 34 Q 20 26 42 42 Q 16 52 -8 34 Z", c: C.tint, o: 0.90 },
      { d: "M -4 48 Q 18 42 36 58 Q 12 66 -4 48 Z", c: leafLight, o: 0.56 },
      { d: "M -8 64 Q 20 56 44 74 Q 16 84 -8 64 Z", c: C.tint, o: 0.92 },
      { d: "M -6 80 Q 18 72 38 90 Q 14 98 -6 80 Z", c: leafMid, o: 0.82 },
    ];

    return (
      <div key={sideName} style={baseStyle}>
        <svg viewBox="0 0 100 100" width="100%" height="100%" preserveAspectRatio="none">
          <path
            d="M -6 -2 C 6 24, 8 58, -2 102"
            style={{ fill: "none", stroke: C.tint, strokeWidth: 3.5, strokeLinecap: "round" }}
          />
          {leafPaths.map((lf, idx) => (
            <path key={idx} d={lf.d} style={{ fill: lf.c, opacity: lf.o }} />
          ))}
        </svg>
      </div>
    );
  };

  // Helper: blurred architectural doorway/wall edge (hidden camera peeking past jamb)
  const renderDoorEdge = (sideName) => {
    const ew = Math.round(width * C.edgeWidth);
    const pad = Math.round(ew * 0.45);
    const dir = sideName === "left" ? "90deg" : "270deg";
    return (
      <div
        key={sideName}
        style={{
          position: "absolute",
          top: Math.round(-height * 0.04),
          bottom: Math.round(-height * 0.04),
          [sideName]: Math.round(-pad),
          width: ew + pad,
          transform: `translate3d(${(shiftX * (sideName === "left" ? 1 : 0.9)).toFixed(2)}px, 0, 0)`,
          background: `linear-gradient(${dir}, ${rgba(C.tint, 0.94 * C.opacity)} 0%, ${rgba(C.tint, 0.72 * C.opacity)} 42%, ${rgba(mixHex(C.tint, C.accent, 0.75), 0.24 * C.opacity)} 74%, ${rgba(C.tint, 0)} 100%)`,
          filter: `blur(${Math.max(4, scaleBlur * 0.95).toFixed(1)}px)`,
          pointerEvents: "none",
        }}
      />
    );
  };

  const sides = C.side === "both" ? ["left", "right"] : [C.side];

  return (
    <div
      style={{
        position: "relative",
        width,
        height,
        overflow: "hidden",
        background: "transparent",
        pointerEvents: "none",
      }}
    >
      {/* Subtle long-lens cool vignette grounding every shot in one documentary glass */}
      {C.vignetteStrength > 0 && (
        <div
          style={{
            position: "absolute",
            left: 0,
            top: 0,
            width,
            height,
            background: `radial-gradient(ellipse 72% 72% at 50% 48%, rgba(8,18,18,0) 48%, ${rgba(C.tint, C.vignetteStrength)} 100%)`,
          }}
        />
      )}

      {/* Optional real stock foreground video/image drifting gently in bokeh */}
      {fgAsset && (
        <div
          style={{
            position: "absolute",
            left: Math.round(-width * 0.08),
            top: Math.round(-height * 0.08),
            width: Math.round(width * 1.16),
            height: Math.round(height * 1.16),
            transform: `translate3d(${shiftX.toFixed(2)}px, ${shiftY.toFixed(2)}px, 0)`,
            opacity: C.opacity * 0.42,
            mixBlendMode: "normal",
            filter: `blur(${(scaleBlur * 1.35).toFixed(1)}px)`,
            maskImage: "linear-gradient(90deg, rgba(0,0,0,0.95) 0%, rgba(0,0,0,0) 34%, rgba(0,0,0,0) 70%, rgba(0,0,0,0.75) 100%)",
            WebkitMaskImage: "linear-gradient(90deg, rgba(0,0,0,0.95) 0%, rgba(0,0,0,0) 34%, rgba(0,0,0,0) 70%, rgba(0,0,0,0.75) 100%)",
          }}
        >
          {/* Plastic binds video assets as live per-frame stills at (time + in), so <img> animates smoothly */}
          <img
            src={fgAsset.url}
            style={{ width: "100%", height: "100%", objectFit: "cover" }}
          />
        </div>
      )}

      {C.mode === "doorframe" && sides.map((s) => renderDoorEdge(s))}
      {C.mode === "foliage" && sides.map((s) => renderFoliageCluster(s))}

      {C.mode === "window-mullion" && (
        <div
          style={{
            position: "absolute",
            left: 0,
            top: 0,
            width,
            height,
            transform: `translate3d(${shiftX.toFixed(2)}px, 0, 0)`,
            pointerEvents: "none",
          }}
        >
          {renderDoorEdge("left")}
          <div
            style={{
              position: "absolute",
              top: 0,
              bottom: 0,
              left: `${Math.round((0.18 + (eased - 0.5) * 0.02) * 100)}%`,
              width: Math.max(10, Math.round(width * 0.018)),
              background: rgba(C.tint, 0.55 * C.opacity),
              filter: `blur(${Math.max(4, scaleBlur * 0.65).toFixed(1)}px)`,
            }}
          />
        </div>
      )}
    </div>
  );
}
