export default function Graphic({ time, width, height }) {
  const { duration, params } = __MOTION_DATA__;
  const clamp = (v, a = 0, b = 1) => Math.max(a, Math.min(b, v));
  const easeOutExpo = (x) => (x >= 1 ? 1 : 1 - Math.pow(2, -10 * clamp(x)));
  const easeInExpo = (x) => (x <= 0 ? 0 : Math.pow(2, 10 * (clamp(x) - 1)));
  const easeInOutSine = (x) => -(Math.cos(Math.PI * clamp(x)) - 1) * 0.5;

  const u = clamp(time / Math.max(0.001, duration));
  const minDim = Math.min(width, height);
  const cols = Math.max(18, Math.min(60, Math.round(params.columns)));
  const spacing = width / (cols + 0.5);
  const rows = Math.max(12, Math.round(height / spacing));
  const offsetX = (width - (cols - 1) * spacing) * 0.5;
  const offsetY = (height - (rows - 1) * spacing) * 0.5;
  const cx = width * 0.5;
  const cy = height * 0.5;

  const bloom = easeOutExpo(u / 0.20);
  const exitEase = easeInExpo((u - 0.89) / 0.11);
  const pulses = Math.max(1, Math.min(4, Math.round(params.pulses)));

  const breath = 1 + 0.04 * Math.sin(u * Math.PI * 2 * pulses);
  const majorR = 0.262 * bloom * breath;
  const tubeR = 0.152 * bloom * breath;
  const boundR = majorR + tubeR + 0.02;

  const spinPeak = Math.sin(clamp((u - 0.20) / 0.30) * Math.PI);
  const tiltY = 0.22 + 0.44 * spinPeak + 0.14 * Math.sin(u * Math.PI * 2);
  const tiltX = 0.18 + 0.36 * spinPeak + 0.12 * Math.cos(u * Math.PI * 2.2);
  const tiltZ = -0.32 + 0.24 * Math.sin(u * Math.PI * 1.5);

  const cX = Math.cos(tiltX), sX = Math.sin(tiltX);
  const cY = Math.cos(tiltY), sY = Math.sin(tiltY);
  const cZ = Math.cos(tiltZ), sZ = Math.sin(tiltZ);

  const worldToLocal = (x, y, z) => {
    const x1 = x * cZ + y * sZ;
    const y1 = -x * sZ + y * cZ;
    const x2 = x1 * cY - z * sY;
    const z2 = x1 * sY + z * cY;
    const y3 = y1 * cX + z2 * sX;
    const z3 = -y1 * sX + z2 * cX;
    return [x2, y3, z3];
  };
  const localToWorld = (x, y, z) => {
    const y1 = y * cX - z * sX;
    const z1 = y * sX + z * cX;
    const x2 = x * cY + z1 * sY;
    const z2 = -x * sY + z1 * cY;
    const x3 = x2 * cZ - y1 * sZ;
    const y3 = x2 * sZ + y1 * cZ;
    return [x3, y3, z2];
  };

  const lRaw = [-0.52, -0.46, 0.72];
  const lLen = Math.hypot(lRaw[0], lRaw[1], lRaw[2]);
  const lx = lRaw[0] / lLen, ly = lRaw[1] / lLen, lz = lRaw[2] / lLen;
  const fRaw = [0.22, 0.35, 0.91];
  const fLen = Math.hypot(fRaw[0], fRaw[1], fRaw[2]);
  const fx = fRaw[0] / fLen, fy = fRaw[1] / fLen, fz = fRaw[2] / fLen;

  const rd = worldToLocal(0, 0, -1);

  const activeWaves = [];
  for (let p = 0; p < pulses; p++) {
    const wStart = 0.25 + p * (0.42 / Math.max(1, pulses));
    const wp = (u - wStart) / 0.50;
    if (wp > 0 && wp < 1.15) {
      activeWaves.push({
        radius: minDim * (0.04 + wp * 0.96),
        width: minDim * 0.11,
        strength: clamp(1 - wp * 0.78),
      });
    }
  }

  const maxDotR = spacing * 0.44;
  const baseDotR = Math.max(1.2, spacing * 0.045);
  const dots = [];

  for (let r = 0; r < rows; r++) {
    const py = offsetY + r * spacing;
    for (let c = 0; c < cols; c++) {
      const px = offsetX + c * spacing;
      const nxW = (px - cx) / minDim;
      const nyW = (py - cy) / minDim;
      const distNorm = Math.hypot(nxW, nyW);

      let litWeight = 0;
      let hitTorus = false;

      if (bloom > 0.03 && distNorm <= boundR) {
        const startZ = boundR + 0.04;
        const ro = worldToLocal(nxW, nyW, startZ);
        let tRay = 0;
        const maxT = startZ * 2;
        for (let step = 0; step < 14; step++) {
          const sx = ro[0] + rd[0] * tRay;
          const sy = ro[1] + rd[1] * tRay;
          const sz = ro[2] + rd[2] * tRay;
          const q = Math.hypot(sx, sy) - majorR;
          const dist = Math.hypot(q, sz) - tubeR;
          if (dist < 0.0025) {
            const qLen = Math.hypot(sx, sy) || 1e-6;
            const lnx = sx - (sx / qLen) * majorR;
            const lny = sy - (sy / qLen) * majorR;
            const lnz = sz;
            const nLen = Math.hypot(lnx, lny, lnz) || 1e-6;
            const wN = localToWorld(lnx / nLen, lny / nLen, lnz / nLen);
            const ndotl = Math.max(0, wN[0] * lx + wN[1] * ly + wN[2] * lz);
            const fill = Math.max(0, wN[0] * fx + wN[1] * fy + wN[2] * fz) * 0.24;
            const facing = Math.max(0, wN[2]);
            litWeight = clamp(Math.pow(clamp(ndotl * 0.92 + fill), 0.95) * (0.35 + 0.65 * facing));
            hitTorus = true;
            break;
          }
          tRay += dist;
          if (tRay > maxT) break;
        }
      }

      const distRaw = distNorm * minDim;
      let waveWeight = 0;
      for (let wi = 0; wi < activeWaves.length; wi++) {
        const w = activeWaves[wi];
        const wb = Math.max(0, 1 - Math.abs(distRaw - w.radius) / w.width);
        waveWeight = Math.max(waveWeight, easeInOutSine(wb) * w.strength);
      }

      const torusR = hitTorus ? baseDotR + (maxDotR - baseDotR) * litWeight * bloom : baseDotR;
      const dotR = hitTorus && litWeight > 0.12
        ? torusR
        : baseDotR + spacing * 0.145 * waveWeight;
      const isWave = waveWeight > 0.12 && (!hitTorus || litWeight < 0.18);
      const fill = isWave ? params.waveColor : params.dotColor;
      const bgAlpha = params.transparent ? 0.10 : 0.42;
      const baseAlpha = hitTorus ? (params.transparent ? 0.15 : 0.22) + 0.78 * litWeight : bgAlpha;
      const alpha = clamp(Math.max(baseAlpha, waveWeight * 0.95)) * (1 - exitEase * 0.92);

      const smearZone = exitEase > 0.06 && px < width * (0.14 + exitEase * 0.22);
      const streak = smearZone ? exitEase * spacing * (isWave ? 1.8 : 1.2) : 0;

      if (streak > 1.5) {
        dots.push(
          <rect
            key={`d-${r}-${c}`}
            x={px - dotR}
            y={py - dotR * 0.55}
            width={dotR * 2 + streak}
            height={Math.max(1.8, dotR * 1.1)}
            rx={dotR * 0.55}
            fill={isWave || px < width * 0.35 ? params.waveColor : fill}
            opacity={alpha}
          />
        );
      } else {
        dots.push(
          <circle
            key={`d-${r}-${c}`}
            cx={px}
            cy={py}
            r={Math.max(0.9, dotR)}
            fill={fill}
            opacity={alpha}
          />
        );
      }
    }
  }

  return (
    <div style={{ position: "relative", width, height, overflow: "hidden", background: params.transparent ? "transparent" : params.background }}>
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`}>{dots}</svg>
    </div>
  );
}
