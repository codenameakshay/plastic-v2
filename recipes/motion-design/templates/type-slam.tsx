// Motion design reel — Scene 02 (TYPE): MAKE fills the width first, then squeezes cleanly as IT
// pushes in with a clear word space; MOVE. starts at the left margin at the same size and fills
// the line, followed by a smooth high-sample zoom through the period dot into Scene 03.
// Works at 1920x1080 and 1080x1920. Edit CONFIG only.
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, width, height, fps = 60 }) {
  const CONFIG = {
    duration: 1.4167,
    line1: "MAKE",
    accentWord: "IT",
    line2: "MOVE",
    punctuation: ".",
    background: "#fe4a1d",
    textColor: "#0e0d10",
    accentColor: "#efe9dd",
    zoomDotExit: true,
    seed: 1,
  };

  const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
  const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -10 * clamp(x)));
  const easeInExpo = (x) => (x <= 0 ? 0 : Math.pow(2, 10 * (clamp(x) - 1)));
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const easeOutBack = (x) => {
    const t = clamp(x) - 1;
    const c = 1.55;
    return 1 + (c + 1) * t * t * t + c * t * t;
  };
  const hash = (n) => {
    let h = (n ^ (CONFIG.seed * 2654435761)) >>> 0;
    h = Math.imul(h ^ (h >>> 15), 2246822519) >>> 0;
    return ((h ^ (h >>> 13)) >>> 0) / 4294967295;
  };

  const abW = {
    A: 0.778, B: 0.778, C: 0.778, D: 0.778, E: 0.722, F: 0.667, G: 0.833, H: 0.833,
    I: 0.389, J: 0.667, K: 0.833, L: 0.667, M: 0.944, N: 0.833, O: 0.833, P: 0.722,
    Q: 0.833, R: 0.778, S: 0.722, T: 0.722, U: 0.833, V: 0.778, W: 1.0, X: 0.778,
    Y: 0.778, Z: 0.722, "0": 0.667, "1": 0.667, "2": 0.667, "3": 0.667, "4": 0.667,
    "5": 0.667, "6": 0.667, "7": 0.667, "8": 0.667, "9": 0.667, "'": 0.278, " ": 0.333,
    ".": 0.333, "-": 0.333, "!": 0.333, "?": 0.611, "&": 0.889,
  };
  const measureEm = (str, trackEm) => {
    if (!str) return 0;
    let s = 0;
    for (let i = 0; i < str.length; i++) {
      const ch = str[i].toUpperCase();
      s += abW[ch] !== undefined ? abW[ch] : 0.78;
    }
    return Math.max(0.4, s + Math.max(0, str.length - 1) * trackEm);
  };

  const D = Math.max(0.1, CONFIG.duration);
  const u = clamp(time / D);
  const portrait = height > width * 1.1;
  const square = !portrait && width < height * 1.25;
  const displayFont = '"Archivo Black", "Inter", sans-serif';

  const w1 = CONFIG.line1.trim().toUpperCase();
  const wAcc = CONFIG.accentWord.trim().toUpperCase();
  const w2 = CONFIG.line2.trim().toUpperCase();
  const punct = CONFIG.punctuation;
  const trackEm = -0.045;
  const capRatio = 0.712;

  const padX = width * (portrait ? 0.05 : 0.042);
  const usableW = width - padX * 2;
  const w1Em = measureEm(w1, trackEm);
  const wAccEm = measureEm(wAcc, trackEm);
  const w2Em = measureEm(w2, trackEm);
  const hasAcc = wAcc.length > 0;
  const hasPunct = punct.length > 0;

  // Target huge cap height matching reference (~365px at 1080p) while guaranteeing clean fit for any words
  const wordGapMinEm = hasAcc ? 0.18 : 0;
  const isDotPunct = punct === ".";
  const dotDiaEm = !hasPunct ? 0 : isDotPunct ? 0.215 : measureEm(punct, trackEm);
  const dotGapEm = hasPunct ? 0.09 : 0;
  const maxByH = height * (portrait ? 0.23 : square ? 0.34 : 0.485);
  // Allow slight horizontal squeeze (up to 0.76x) on Row 1 once IT pushes in, matching the reference squeeze
  const maxByRow1 = usableW / Math.max(1.2, w1Em * 0.76 + wordGapMinEm + wAccEm * 0.76);
  const maxByRow2 = usableW / Math.max(1.2, w2Em * 0.92 + dotGapEm + dotDiaEm);
  const fontSize = Math.min(maxByH, maxByRow1, maxByRow2);

  const capH = fontSize * capRatio;
  const rowGap = Math.max(height * 0.028, capH * 0.115);
  const blockH = capH * 2 + rowGap;
  const row1CapTop = (height - blockH) * 0.5;
  const row2CapTop = row1CapTop + capH + rowGap;
  const dotSize = fontSize * dotDiaEm;
  const dotGapPx = fontSize * dotGapEm;

  // Row 1 layout: MAKE fills usableW first, then squeezes left as IT pushes in with a clear word space
  const w1NatPx = w1Em * fontSize;
  const wAccNatPx = wAccEm * fontSize;
  const makeFullScaleX = clamp(usableW / Math.max(1, w1NatPx), 0.78, 1.12);
  const wordGapPx = hasAcc ? Math.max(fontSize * 0.15, usableW * 0.042) : 0;
  const accScaleX = hasAcc ? clamp((usableW * 0.22) / Math.max(1, wAccNatPx), 0.68, 0.92) : 1;
  const accFinalW = hasAcc ? wAccNatPx * accScaleX : 0;
  const makeTargetW = hasAcc ? Math.max(0, usableW - accFinalW - wordGapPx) : usableW;
  const makeSqueezedScaleX = Math.max(0.25, Math.min(makeFullScaleX, makeTargetW / Math.max(1, w1NatPx)));

  // Row 2 layout: MOVE starts at left margin at the same fontSize and fills the line to the period dot
  const w2NatPx = w2Em * fontSize;
  const moveAvailW = Math.max(usableW * 0.45, usableW - (hasPunct ? dotSize + dotGapPx : 0));
  const moveScaleX = clamp(moveAvailW / Math.max(1, w2NatPx), 0.55, 1.06);

  const clipPad = capH * 0.08;
  const textTopShift = -fontSize * 0.18 + clipPad;

  const renderScene = (tSec) => {
    const tu = clamp(tSec / D);
    // 0.00 - 0.14: MAKE slams up at full width
    // 0.15 - 0.32: IT pushes in from right, squeezing MAKE smoothly to make room with a clear word space
    // 0.34 - 0.64: MOVE letters slam in across Row 2 starting at left margin
    // 0.64 - 0.76: Period dot pops in at bottom-right
    // 0.80 - 1.00: Smooth camera zoom through the period dot into warm paper
    const p1 = easeOutExpo(tu / 0.14);
    const pPush = hasAcc ? easeOutExpo((tu - 0.16) / 0.17) : 0;
    const pDot = easeOutBack((tu - 0.64) / 0.12);
    const exitU = clamp((tu - 0.85) / 0.15);

    const curMakeScaleX = makeFullScaleX + (makeSqueezedScaleX - makeFullScaleX) * pPush;
    const accX = width - padX - accFinalW + (1 - pPush) * (accFinalW + padX + width * 0.18);

    const dotCenterX = width - padX - dotSize * 0.5;
    const dotCenterY = row2CapTop + capH - dotSize * 0.46;
    const camScale = CONFIG.zoomDotExit && exitU > 0 ? 1 + easeInExpo(exitU) * 44 : 1;
    const letters2 = w2.split("");

    return (
      <div
        style={{
          position: "absolute",
          inset: 0,
          overflow: "hidden",
          transformOrigin: `${dotCenterX.toFixed(1)}px ${dotCenterY.toFixed(1)}px`,
          transform: `scale(${camScale.toFixed(4)})`,
        }}
      >
        {/* Row 1: MAKE (full width -> squeezes as IT pushes in) + IT */}
        <div
          style={{
            position: "absolute",
            left: padX,
            width: usableW,
            top: row1CapTop - clipPad,
            height: capH + clipPad * 2,
            overflow: "hidden",
          }}
        >
          <div
            style={{
              position: "absolute",
              left: 0,
              top: textTopShift,
              fontFamily: displayFont,
              fontWeight: 900,
              fontSize,
              lineHeight: 1,
              letterSpacing: `${trackEm}em`,
              color: CONFIG.textColor,
              opacity: p1 > 0.005 ? 1 : 0,
              transformOrigin: "0% 100%",
              transform: `translateY(${(1 - p1) * (capH + clipPad * 3.5)}px) scale(${curMakeScaleX.toFixed(4)}, ${(1 + (1 - p1) * 0.14).toFixed(4)})`,
              whiteSpace: "nowrap",
            }}
          >
            {w1}
          </div>
          {hasAcc && tu > 0.14 && (
            <div
              style={{
                position: "absolute",
                left: accX - padX,
                top: textTopShift,
                fontFamily: displayFont,
                fontWeight: 900,
                fontSize,
                lineHeight: 1,
                letterSpacing: `${trackEm}em`,
                color: CONFIG.accentColor,
                transformOrigin: "0% 50%",
                transform: `scaleX(${accScaleX.toFixed(4)}) skewX(${((1 - pPush) * -10).toFixed(2)}deg)`,
                opacity: clamp((tu - 0.15) / 0.03),
                whiteSpace: "nowrap",
              }}
            >
              {wAcc}
            </div>
          )}
        </div>

        {/* Row 2: MOVE (flush left margin, fills line at same fontSize) + Period dot */}
        <div
          style={{
            position: "absolute",
            left: padX,
            width: usableW,
            top: row2CapTop - clipPad,
            height: capH + clipPad * 2.2,
          }}
        >
          <div
            style={{
              position: "absolute",
              left: 0,
              top: textTopShift,
              display: "flex",
              alignItems: "baseline",
              transformOrigin: "0% 50%",
              transform: `scaleX(${moveScaleX.toFixed(4)})`,
            }}
          >
            {letters2.map((ch, idx) => {
              const s0 = 0.34 + idx * (0.16 / Math.max(1, letters2.length));
              const lp = easeOutExpo((tu - s0) / 0.16);
              const dir = idx === 0 ? -1 : idx % 2 === 0 ? -1 : 1;
              const dist = width * (0.42 + hash(idx + 5) * 0.16) * dir;
              return (
                <span
                  key={`l2-${idx}`}
                  style={{
                    display: "inline-block",
                    fontFamily: displayFont,
                    fontWeight: 900,
                    fontSize,
                    lineHeight: 1,
                    letterSpacing: `${trackEm}em`,
                    color: CONFIG.textColor,
                    opacity: clamp((tu - s0 + 0.01) / 0.035),
                    transform: `translateX(${((1 - lp) * dist).toFixed(1)}px) skewX(${((1 - lp) * dir * -11).toFixed(2)}deg)`,
                  }}
                >
                  {ch === " " ? "\u00A0" : ch}
                </span>
              );
            })}
          </div>

          {hasPunct && (
            isDotPunct ? (
              <div
                style={{
                  position: "absolute",
                  right: 0,
                  top: capH - dotSize + clipPad,
                  width: dotSize,
                  height: dotSize,
                  borderRadius: "50%",
                  background: CONFIG.accentColor,
                  opacity: clamp((tu - 0.63) / 0.04),
                  transform: `scale(${Math.max(0.01, pDot).toFixed(3)}, ${Math.max(0.01, pDot * (tu < 0.70 ? 0.76 + 0.24 * pDot : 1)).toFixed(3)})`,
                  transformOrigin: "50% 85%",
                }}
              />
            ) : (
              <div
                style={{
                  position: "absolute",
                  right: 0,
                  top: textTopShift,
                  fontFamily: displayFont,
                  fontWeight: 900,
                  fontSize,
                  lineHeight: 1,
                  letterSpacing: `${trackEm}em`,
                  color: CONFIG.accentColor,
                  whiteSpace: "nowrap",
                  opacity: clamp((tu - 0.63) / 0.04),
                  transform: `scale(${Math.max(0.01, pDot).toFixed(3)}, ${Math.max(0.01, pDot * (tu < 0.70 ? 0.76 + 0.24 * pDot : 1)).toFixed(3)})`,
                  transformOrigin: "50% 85%",
                }}
              >
                {punct}
              </div>
            )
          )}
        </div>
      </div>
    );
  };

  // Speed-adaptive motion blur: 36 samples on full-frame dot zoom, 22 on letter fly-ins, 18 on MAKE/IT squeeze, 1 on holds
  let samples = 1;
  let shutter = 0;
  if (CONFIG.zoomDotExit && u > 0.85 && u < 0.992) {
    samples = 36;
    shutter = 230;
  } else if (u > 0.33 && u < 0.64) {
    samples = 22;
    shutter = 200;
  } else if (u > 0.0 && u < 0.32) {
    samples = 18;
    shutter = 190;
  } else if (u >= 0.64 && u < 0.74) {
    samples = 8;
    shutter = 140;
  }

  const fullCreamEnd = CONFIG.zoomDotExit && isDotPunct && u >= 0.992;

  return (
    <div style={{ position: "relative", width, height, overflow: "hidden", background: fullCreamEnd ? CONFIG.accentColor : CONFIG.background }}>
      {!fullCreamEnd && (
        <MotionBlur time={time} fps={fps} shutter={shutter} samples={Math.max(2, samples)} render={renderScene} />
      )}
    </div>
  );
}
