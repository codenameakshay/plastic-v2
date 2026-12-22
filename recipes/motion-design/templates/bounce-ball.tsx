// Motion design reel — Scene 01 (TIMING): bouncing ball with squash & stretch, dotted trail,
// impact ticks, rippling floor line, adaptive MotionBlur and red-field squash wipe into Scene 02.
// Works at 1920x1080 and 1080x1920. Edit CONFIG only.
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, width, height, fps = 60 }) {
  const CONFIG = {
    duration: 1.567,
    background: "#0e0d10",
    ballColor: "#fe4a1d",
    lineColor: "#efe9dd",
    bounces: 3,
    fillExit: true,
    seed: 1,
  };

  const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
  const easeOutCubic = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const easeInCubic = (x) => Math.pow(clamp(x), 3);
  const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -10 * clamp(x)));
  const hash = (n) => {
    let h = (n ^ (CONFIG.seed * 374761393)) >>> 0;
    h = Math.imul(h ^ (h >>> 13), 1274126177) >>> 0;
    return ((h ^ (h >>> 16)) >>> 0) / 4294967295;
  };

  const D = Math.max(0.1, CONFIG.duration);
  const u = clamp(time / D);
  const portrait = height > width * 1.1;
  const minDim = Math.min(width, height);
  const floorY = height * (portrait ? 0.68 : 0.742);
  const floorPad = width * 0.078;
  const baseR = minDim * (portrait ? 0.052 : 0.041);

  const startDrop = 0.05;
  const endBounce = CONFIG.fillExit ? 0.945 : 0.88;
  const bounces = Math.max(1, Math.min(6, Math.round(CONFIG.bounces)));
  const weights = [0.22];
  for (let i = 1; i <= bounces; i++) {
    weights.push(0.35 * Math.pow(0.68, i - 1));
  }
  const totalW = weights.reduce((a, b) => a + b, 0);
  const segs = [];
  let cursor = startDrop;
  const startX = width * (portrait ? 0.16 : 0.165);
  const endX = width * (portrait ? 0.82 : 0.74);
  const impactXs = [];
  let xAcc = startX + (endX - startX) * 0.10;
  impactXs.push(xAcc);
  const stepFracs = [];
  for (let i = 1; i <= bounces; i++) {
    stepFracs.push(0.42 * Math.pow(0.60, i - 1));
  }
  const stepSum = stepFracs.reduce((a, b) => a + b, 0);
  const stepScale = stepSum > 0.90 ? 0.90 / stepSum : 1;
  for (let i = 1; i <= bounces; i++) {
    xAcc += (endX - startX) * stepFracs[i - 1] * stepScale;
    impactXs.push(Math.min(endX, xAcc));
  }
  for (let i = 0; i < weights.length; i++) {
    const span = ((endBounce - startDrop) * weights[i]) / totalW;
    const t0 = cursor;
    const t1 = cursor + span;
    cursor = t1;
    const x0 = i === 0 ? startX : impactXs[i - 1];
    const x1 = impactXs[i];
    const peakH =
      i === 0
        ? floorY + baseR * 2.2
        : (floorY - height * (portrait ? 0.25 : 0.24)) * Math.pow(0.48, i - 1);
    segs.push({ i, t0, t1, x0, x1, peakH });
  }

  const ballStateAt = (tSec) => {
    const tu = clamp(tSec / D);
    if (tu < startDrop) {
      return { x: startX, y: -baseR * 2.5, sx: 0.76, sy: 1.34, rot: 0, visible: false, speed: 0 };
    }
    if (tu >= endBounce) {
      const last = segs[segs.length - 1];
      const outU = clamp((tu - endBounce) / (1 - endBounce));
      if (CONFIG.fillExit) {
        return { x: last.x1, y: floorY - baseR, sx: 1, sy: 1, rot: 0, visible: true, speed: 0 };
      }
      const exitX = last.x1 + (width - last.x1 + baseR * 3) * easeInCubic(outU);
      const exitY = floorY - baseR - Math.sin(outU * Math.PI) * baseR * 2.2;
      return { x: exitX, y: exitY, sx: 1.2, sy: 0.84, rot: outU * 20, visible: outU < 0.98, speed: 1.3 };
    }
    let seg = segs[segs.length - 1];
    for (let k = 0; k < segs.length; k++) {
      if (tu >= segs[k].t0 && tu <= segs[k].t1) {
        seg = segs[k];
        break;
      }
    }
    const p = clamp((tu - seg.t0) / Math.max(0.0001, seg.t1 - seg.t0));
    const x = seg.x0 + (seg.x1 - seg.x0) * p;
    const landY = floorY - baseR;
    let y;
    let vyNorm;
    if (seg.i === 0) {
      const dropY = -baseR * 2.2;
      y = dropY + (landY - dropY) * (p * p);
      vyNorm = 2 * p;
    } else {
      y = landY - seg.peakH * 4 * p * (1 - p);
      vyNorm = (1 - 2 * p) * Math.pow(0.75, seg.i - 1);
    }
    let squash = 0;
    for (let k = 0; k < segs.length; k++) {
      const dt = Math.abs(tu - segs[k].t1);
      const win = 0.04;
      if (dt < win) {
        squash = Math.max(squash, Math.pow(0.78, k) * Math.cos((dt / win) * Math.PI * 0.5));
      }
    }
    const stretch = Math.min(0.38, Math.abs(vyNorm) * 0.24) * (1 - squash);
    const sx = 1 + squash * 0.5 - stretch * 0.65;
    const sy = 1 - squash * 0.38 + stretch * 0.96;
    const vxNorm = (seg.x1 - seg.x0) / Math.max(0.01, seg.t1 - seg.t0) / width;
    const rot =
      squash > 0.25
        ? 0
        : Math.atan2(vxNorm * 0.55, Math.max(0.35, Math.abs(vyNorm))) *
          (180 / Math.PI) *
          (vyNorm >= 0 ? -1 : 1) *
          0.35;
    return { x, y: y + squash * baseR * 0.34, sx, sy, rot, visible: true, speed: Math.abs(vyNorm) };
  };

  const floorDraw = easeOutExpo(u / 0.08);
  const floorSpan = (width - 2 * floorPad) * floorDraw;
  const floorX0 = width * 0.5 - floorSpan * 0.5;
  const floorX1 = width * 0.5 + floorSpan * 0.5;

  const floorPts = [];
  for (let s = 0; s <= 76; s++) {
    const f = s / 76;
    const px = floorX0 + (floorX1 - floorX0) * f;
    let dy = 0;
    for (let k = 0; k < segs.length; k++) {
      const dt = u - segs[k].t1;
      if (dt >= 0 && dt < 0.22) {
        const amp = minDim * 0.02 * Math.pow(0.72, k) * Math.exp(-dt * 14);
        const dist = Math.abs(px - segs[k].x1);
        const waveR = dt * width * 1.4;
        const env = Math.exp(-Math.pow((dist - waveR * 0.32) / (baseR * 1.85), 2));
        dy += amp * Math.cos(dt * 42 - dist * 0.03) * env;
      }
    }
    floorPts.push(`${s === 0 ? "M" : "L"}${px.toFixed(1)},${(floorY + dy).toFixed(1)}`);
  }

  const trailDots = [];
  const maxTrailU = Math.min(u, endBounce);
  for (let tu = startDrop + 0.008; tu < maxTrailU - 0.005; tu += 0.014) {
    const age = maxTrailU - tu;
    if (age > 0.44) continue;
    const st = ballStateAt(tu * D);
    if (!st.visible || st.y < 0) continue;
    trailDots.push({
      key: `td-${Math.round(tu * 1000)}`,
      x: st.x,
      y: st.y,
      r: Math.max(2, minDim * 0.003),
      alpha: clamp(1 - age / 0.44) * 0.68,
    });
  }

  const impactTicks = [];
  for (let k = 0; k < segs.length; k++) {
    const dt = u - segs[k].t1;
    if (dt < 0 || dt > 0.16) continue;
    const p = dt / 0.16;
    const scale = Math.pow(0.8, k);
    for (let j = 0; j < 7; j++) {
      const jitter = (hash(k * 31 + j * 17) - 0.5) * 0.07;
      const ang = -Math.PI * (0.12 + (0.76 * j) / 6) + jitter;
      const r0 = baseR * (0.78 + 1.55 * easeOutCubic(p)) * scale;
      const len = baseR * (0.92 * (1 - p * 0.72)) * scale;
      impactTicks.push({
        key: `tk-${k}-${j}`,
        x1: segs[k].x1 + Math.cos(ang) * r0,
        y1: floorY + Math.sin(ang) * r0,
        x2: segs[k].x1 + Math.cos(ang) * (r0 + len),
        y2: floorY + Math.sin(ang) * (r0 + len),
        alpha: clamp(1 - p * 1.05),
      });
    }
  }

  const nowState = ballStateAt(time);
  const fillU = CONFIG.fillExit ? clamp((u - endBounce) / (1 - endBounce)) : 0;

  const renderBall = (tSample) => {
    const st = ballStateAt(tSample);
    if (!st.visible) return null;
    return (
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", inset: 0 }}>
        <g transform={`translate(${st.x.toFixed(2)} ${st.y.toFixed(2)}) rotate(${st.rot.toFixed(2)}) scale(${st.sx.toFixed(3)} ${st.sy.toFixed(3)})`}>
          <circle cx={0} cy={0} r={baseR} fill={CONFIG.ballColor} />
        </g>
      </svg>
    );
  };

  const renderFillWipe = (tSample) => {
    const tu = clamp(tSample / D);
    const fu = clamp((tu - endBounce) / (1 - endBounce));
    const fw = easeInCubic(Math.min(1, fu * 1.25));
    const fh = easeInCubic(fu);
    return (
      <div
        style={{
          position: "absolute",
          left: (width * 0.5 - width * 0.22) * (1 - fw),
          top: (floorY - baseR * 1.4) * (1 - fh),
          width: width * 0.44 + width * 0.56 * fw,
          height: baseR * 2.4 + (height - baseR * 2.4) * fh,
          borderRadius: Math.max(0, baseR * 0.6 * (1 - fh)),
          background: CONFIG.ballColor,
        }}
      />
    );
  };

  // Speed-adaptive samples: 24 on full-frame squash-fill exit, 18 on fast drop/launch, 10 on medium arcs, 1 when still
  const ballSamples = nowState.speed > 0.95 ? 18 : nowState.speed > 0.42 ? 12 : nowState.speed > 0.2 ? 8 : 1;
  const fullRedEnd = CONFIG.fillExit && u > 0.992;

  return (
    <div style={{ position: "relative", width, height, overflow: "hidden", background: fullRedEnd ? CONFIG.ballColor : CONFIG.background }}>
      {!fullRedEnd && (
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ position: "absolute", inset: 0 }}>
          {trailDots.map((d) => (
            <circle key={d.key} cx={d.x} cy={d.y} r={d.r} fill={CONFIG.lineColor} opacity={d.alpha} />
          ))}
          {floorSpan > 1 && (
            <path d={floorPts.join(" ")} fill="none" stroke={CONFIG.lineColor} opacity={0.88} style={{ strokeWidth: Math.max(2, minDim * 0.0025), strokeLinecap: "round" }} />
          )}
          {impactTicks.map((tk) => (
            <line key={tk.key} x1={tk.x1} y1={tk.y1} x2={tk.x2} y2={tk.y2} stroke={CONFIG.lineColor} opacity={tk.alpha} style={{ strokeWidth: Math.max(2, minDim * 0.0025), strokeLinecap: "round" }} />
          ))}
        </svg>
      )}
      {fillU === 0 && (
        <MotionBlur time={time} fps={fps} shutter={ballSamples > 1 ? 190 : 0} samples={Math.max(2, ballSamples)} render={renderBall} />
      )}
      {fillU > 0 && !fullRedEnd && (
        <MotionBlur time={time} fps={fps} shutter={220} samples={24} render={renderFillWipe} />
      )}
    </div>
  );
}
