export default function Graphic({ time, frame, width, height, fps = 60 }) {
  const CONFIG = {
    title: "MOTION DESIGN REEL",
    year: "©2026",
    darkInk: "#0e0d10",
    lightInk: "#efe9dd",
    sections: [
      { start: 0.0, label: "01  TIMING", light: true },
      { start: 1.567, label: "02  TYPE", light: false },
      { start: 2.983, label: "03  FORM", light: false },
      { start: 4.417, label: "04  DEPTH", light: true },
      { start: 5.967, label: "05  SYSTEMS", light: true },
      { start: 7.45, label: "06  FLOW", light: true },
      { start: 8.95, label: "07  INTERFACE", light: false },
      { start: 10.5, label: "08  RHYTHM", light: false },
      { start: 11.25, label: "08  RHYTHM", light: true },
      { start: 11.817, label: "08  RHYTHM", light: false },
      { start: 12.0, label: "09  FIN", light: false },
    ],
  };

  const minDim = Math.min(width, height);
  const padX = Math.round(width * 0.028);
  const padY = Math.round(height * 0.044);
  const fontSize = Math.max(6, minDim * 0.0165);
  const monoFont = '"JetBrains Mono", "Plastic Editorial Mono", monospace';

  let active = CONFIG.sections[0];
  for (let i = 0; i < CONFIG.sections.length; i++) {
    if (time >= CONFIG.sections[i].start - 0.0005) {
      active = CONFIG.sections[i];
    }
  }

  const ink = active.light ? CONFIG.lightInk : CONFIG.darkInk;
  const totalFrames = Math.max(0, Math.round(frame ?? time * fps));
  const fRate = Math.max(1, Math.round(fps));
  const ff = totalFrames % fRate;
  const totalSec = Math.floor(totalFrames / fRate);
  const ss = totalSec % 60;
  const mm = Math.floor(totalSec / 60);
  const pad2 = (n) => String(n).padStart(2, "0");
  const tc = `${pad2(mm)}:${pad2(ss)}:${pad2(ff)}`;

  const labelStyle = {
    position: "absolute",
    fontFamily: monoFont,
    fontSize,
    fontWeight: 500,
    letterSpacing: "0.08em",
    color: ink,
    fontVariantNumeric: "tabular-nums",
    lineHeight: 1,
    whiteSpace: "nowrap",
  };

  return (
    <div style={{ position: "relative", width, height, pointerEvents: "none" }}>
      <div style={{ ...labelStyle, left: padX, top: padY }}>{CONFIG.title}</div>
      <div style={{ ...labelStyle, right: padX, top: padY }}>{CONFIG.year}</div>
      <div style={{ ...labelStyle, left: padX, bottom: padY }}>{active.label}</div>
      <div style={{ ...labelStyle, right: padX, bottom: padY }}>{tc}</div>
    </div>
  );
}
