// size: 1920x1080 or 1080x1920
// Archive Launch Film — Dark Antique Cartographic Map (geographically matched per stop: coastlines, place names, paper folds)
// with Glowing White Route and Bold Film Splice/Cut Mark (or optional cross).
// Edit CONFIG only. Times are seconds from the start of THIS clip.
// Assets: bind per-stop map photos matching CONFIG.stops[].mapAsset (e.g. map0, map1, map2) or a single world map as `map`.
// Rule: every stop's map crop must show the real region of that city — no place name on screen may contradict the city.
import { MotionBlur } from 'plastic/motion';

export default function Graphic({ time, fps, width, height, assets }) {
  const CONFIG = {
    bg: '#06080A',
    routeColor: '#F7F9FB',
    markColor: '#D80B24', // bold crimson film splice/cut mark (derives from accent if set to '')
    markStyle: 'splice', // 'splice' (35mm film guillotine splice/cut mark) | 'cross'
    accent: '#5BE0D4',
    font: 'Plus Jakarta Sans',
    monoFont: 'JetBrains Mono',
    mapAsset: 'map', // default fallback asset key if a stop omits mapAsset
    stops: [
      {
        start: 0.0,
        end: 1.50,
        label: 'LOS ANGELES',
        mapAsset: 'map0',
        mapTone: 'light', // 'light' (cream/bright paper map) | 'dark' (dark amber/sepia map)
        mapPosX: 0.16, // exact normalized [0..1] X of the city inside the map photo
        mapPosY: 0.55, // exact normalized [0..1] Y of the city inside the map photo
        mapScale: 3.15, // zoom factor framing the region without showing image edges
        routeD: 'M 0.14 0.22 C 0.28 0.30, 0.38 0.38, 0.46 0.50 C 0.54 0.62, 0.68 0.68, 0.86 0.58',
        crossX: 0.46,
        crossY: 0.50,
        labelX: 0.50,
        labelY: 0.72,
      },
      {
        start: 1.50,
        end: 2.95,
        label: 'LONDON',
        mapAsset: 'map1',
        mapTone: 'dark',
        mapPosX: 0.255,
        mapPosY: 0.245,
        mapScale: 2.35,
        routeD: 'M 0.24 0.66 C 0.34 0.56, 0.42 0.48, 0.50 0.50 C 0.58 0.52, 0.66 0.44, 0.76 0.36',
        crossX: 0.50,
        crossY: 0.50,
        labelX: 0.50,
        labelY: 0.32,
      },
      {
        start: 2.95,
        end: 4.40,
        label: 'TOKYO',
        mapAsset: 'map2',
        mapTone: 'light',
        mapPosX: 0.56,
        mapPosY: 0.65,
        mapScale: 1.75,
        routeD: 'M 0.28 0.62 C 0.38 0.55, 0.45 0.52, 0.50 0.49 C 0.58 0.44, 0.66 0.36, 0.74 0.26',
        crossX: 0.50,
        crossY: 0.49,
        labelX: 0.50,
        labelY: 0.69,
      },
    ],
  };

  const C = CONFIG;
  const A = { position: 'absolute' };
  const safeFps = fps || 24;
  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const expoOut = (x) => {
    const t = clamp(x);
    return t >= 1 ? 1 : 1 - Math.pow(2, -10 * t);
  };
  const backOut = (x) => {
    const t = clamp(x);
    const c1 = 1.6;
    const c3 = c1 + 1;
    return 1 + c3 * Math.pow(t - 1, 3) + c1 * Math.pow(t - 1, 2);
  };
  const isTall = height > width;
  const unit = Math.min(width, height);
  const s = unit / 1080;

  const markColor = C.markColor || C.crossColor || C.accent || '#D80B24';
  const markStyle = C.markStyle || 'splice';

  let stopIdx = C.stops.length - 1;
  for (let i = 0; i < C.stops.length; i++) {
    if (time >= C.stops[i].start && time < C.stops[i].end) {
      stopIdx = i;
      break;
    }
  }
  const stop = C.stops[stopIdx];
  const localT = Math.max(0, time - stop.start);
  const dur = Math.max(0.2, stop.end - stop.start);
  const u = clamp(localT / dur);

  // Convert normalized [0..1] SVG path string to pixel coordinates cleanly
  const scalePath = (normD) => {
    const tokens = normD.trim().split(/[\s,]+/);
    const out = [];
    let expectY = false;
    for (let i = 0; i < tokens.length; i++) {
      const tok = tokens[i];
      if (/^[A-Za-z]$/.test(tok)) {
        out.push(tok);
        expectY = false;
      } else {
        const val = parseFloat(tok);
        if (!isNaN(val)) {
          if (!expectY) {
            out.push((val * width).toFixed(1));
            expectY = true;
          } else {
            out.push((val * height).toFixed(1));
            expectY = false;
          }
        }
      }
    }
    return out.join(' ');
  };

  // Resolve per-stop map asset, falling back cleanly to CONFIG.mapAsset or 'map'
  const assetKey = stop.mapAsset || C.mapAsset || 'map';
  const mapAsset = (assets && assets[assetKey]) || (assets && assets[C.mapAsset || 'map']) || (assets && assets.map) || null;
  const mapPx = typeof stop.mapPosX === 'number' ? stop.mapPosX : 0.5;
  const mapPy = typeof stop.mapPosY === 'number' ? stop.mapPosY : 0.5;
  const baseMapScale = typeof stop.mapScale === 'number' ? stop.mapScale : 1.65;
  const mapTone = stop.mapTone || 'dark';
  const mapFilter = mapTone === 'light'
    /* Bright cream/parchment map -> invert turns paper to deep obsidian & ink coastlines/names to crisp etched silver */
    ? 'grayscale(1) contrast(1.65) brightness(1.12) invert(1) contrast(1.85) brightness(0.46)'
    /* Dark sepia/amber map -> lift paper brightness first, then invert to obsidian with crisp silver ink */
    : 'grayscale(1) brightness(2.65) contrast(2.55) invert(1) contrast(1.85) brightness(0.42)';

  const camScale = 1.02 + 0.08 * u;
  const routeDraw = expoOut(clamp(localT / 0.42));
  const markHitFast = localT >= 0.16 && localT < 0.36;
  const labelAge = clamp((localT - 0.12) / 0.22);
  const labelAlpha = expoOut(labelAge);

  // Auto-size uppercase map title for 3-letter to 14+ letter labels
  const labelLen = String(stop.label || '').length;
  const baseFontSize = isTall ? width * 0.056 : height * 0.052;
  const lenFactor = labelLen > 10 ? Math.max(0.66, 10 / labelLen) : 1.0;
  const labelSize = Math.round(baseFontSize * lenFactor);

  const cxPx = stop.crossX * width;
  const cyPx = stop.crossY * height;
  const arm = Math.round(unit * (isTall ? 0.052 : 0.048));

  // Film Splice / Cut Mark (or optional X cross) stamping sharply onto the route
  const renderMark = (t) => {
    const lt = Math.max(0, t - stop.start);
    const a = clamp((lt - 0.16) / 0.22);
    if (a <= 0) return null;
    const sc = backOut(a);
    return (
      <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0, pointerEvents: 'none' }}>
        <defs>
          <filter id="markGlow" x="-40%" y="-40%" width="180%" height="180%">
            <feGaussianBlur stdDeviation={7 * s} result="b" />
            <feMerge>
              <feMergeNode in="b" />
              <feMergeNode in="SourceGraphic" />
            </feMerge>
          </filter>
        </defs>
        <g transform={`translate(${cxPx.toFixed(1)}, ${cyPx.toFixed(1)}) scale(${sc.toFixed(4)})`} filter="url(#markGlow)">
          {markStyle === 'cross' ? (
            <g>
              <path
                d={`M ${-arm} ${-arm * 0.92} Q ${-arm * 0.1} ${-arm * 0.06}, ${arm * 0.96} ${arm * 0.95}`}
                fill="none"
                stroke={markColor}
                style={{ strokeWidth: Math.round(14 * s), strokeLinecap: 'round' }}
              />
              <path
                d={`M ${arm * 0.94} ${-arm * 0.96} Q ${arm * 0.05} ${arm * 0.08}, ${-arm * 0.98} ${arm * 0.92}`}
                fill="none"
                stroke={markColor}
                style={{ strokeWidth: Math.round(14 * s), strokeLinecap: 'round' }}
              />
            </g>
          ) : (
            /* Bold crimson 35mm film splice / guillotine cut mark */
            <g>
              <path
                d={`M ${-arm * 0.86} ${-arm * 0.62} L ${-arm * 1.18} ${-arm * 0.62} L ${-arm * 1.18} ${arm * 0.62} L ${-arm * 0.86} ${arm * 0.62}`}
                fill="none"
                stroke={markColor}
                style={{ strokeWidth: Math.round(5.5 * s), strokeLinecap: 'square', opacity: 0.90 }}
              />
              <path
                d={`M ${arm * 0.86} ${-arm * 0.62} L ${arm * 1.18} ${-arm * 0.62} L ${arm * 1.18} ${arm * 0.62} L ${arm * 0.86} ${arm * 0.62}`}
                fill="none"
                stroke={markColor}
                style={{ strokeWidth: Math.round(5.5 * s), strokeLinecap: 'square', opacity: 0.90 }}
              />
              {[-0.64, 0.42].map((fx, i) => (
                <g key={`sp-${i}`}>
                  <rect x={arm * fx} y={-arm * 0.56} width={arm * 0.22} height={arm * 0.15} rx={2 * s} fill={markColor} style={{ opacity: 0.88 }} />
                  <rect x={arm * fx} y={arm * 0.41} width={arm * 0.22} height={arm * 0.15} rx={2 * s} fill={markColor} style={{ opacity: 0.88 }} />
                </g>
              ))}
              <line
                x1={0} y1={-arm * 1.18} x2={0} y2={arm * 1.18}
                stroke={markColor}
                style={{ strokeWidth: Math.round(9.5 * s), strokeLinecap: 'round' }}
              />
              <polygon
                points={`${(-arm * 0.30).toFixed(1)},${(-arm * 1.24).toFixed(1)} ${(arm * 0.30).toFixed(1)},${(-arm * 1.24).toFixed(1)} 0,${(-arm * 0.84).toFixed(1)}`}
                fill={markColor}
              />
              <polygon
                points={`${(-arm * 0.30).toFixed(1)},${(arm * 1.24).toFixed(1)} ${(arm * 0.30).toFixed(1)},${(arm * 1.24).toFixed(1)} 0,${(arm * 0.84).toFixed(1)}`}
                fill={markColor}
              />
              <line
                x1={0} y1={-arm * 0.96} x2={0} y2={arm * 0.96}
                stroke="#FFD8DC"
                style={{ strokeWidth: Math.round(2.4 * s), strokeLinecap: 'round', opacity: 0.92 }}
              />
            </g>
          )}
        </g>
      </svg>
    );
  };

  const gridStep = Math.round(unit * 0.14);
  const fIdx = Math.floor(time * safeFps);
  const grainX = ((fIdx * 17) % 31) - 15;
  const grainY = ((fIdx * 23) % 31) - 15;

  // Ensure vertical 9:16 zooms slightly tighter so the horizontal map covers full height without seams
  const effectiveMapScale = isTall ? Math.max(baseMapScale, 2.2) : baseMapScale;

  return (
    <div style={{ ...A, inset: 0, width, height, overflow: 'hidden', background: C.bg }}>
      {/* Antique dark map backdrop pinned precisely so (mapPosX, mapPosY) lands directly at (crossX, crossY) */}
      <div style={{
        ...A,
        inset: 0,
        transform: `scale(${camScale.toFixed(4)})`,
        transformOrigin: `${(stop.crossX * 100).toFixed(1)}% ${(stop.crossY * 100).toFixed(1)}%`,
      }}>
        {mapAsset ? (
          <img
            src={mapAsset.url}
            style={{
              ...A,
              inset: 0,
              width: '100%',
              height: '100%',
              objectFit: 'cover',
              objectPosition: `${(mapPx * 100).toFixed(2)}% ${(mapPy * 100).toFixed(2)}%`,
              transformOrigin: `${(mapPx * 100).toFixed(2)}% ${(mapPy * 100).toFixed(2)}%`,
              transform: `translate(${((stop.crossX - mapPx) * 100).toFixed(2)}%, ${((stop.crossY - mapPy) * 100).toFixed(2)}%) scale(${effectiveMapScale.toFixed(3)})`,
              filter: mapFilter,
              opacity: 0.94,
            }}
          />
        ) : null}

        {/* Subtle cartographic meridian grid & paper fold creases */}
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0, pointerEvents: 'none' }}>
          <g style={{ opacity: mapAsset ? 0.16 : 0.42 }}>
            {Array.from({ length: Math.ceil(width / gridStep) + 1 }).map((_, gx) => (
              <line key={`gx-${gx}`} x1={gx * gridStep} y1={0} x2={gx * gridStep} y2={height} stroke="#4C545A" style={{ strokeWidth: 1 * s }} />
            ))}
            {Array.from({ length: Math.ceil(height / gridStep) + 1 }).map((_, gy) => (
              <line key={`gy-${gy}`} x1={0} y1={gy * gridStep} x2={width} y2={gy * gridStep} stroke="#4C545A" style={{ strokeWidth: 1 * s }} />
            ))}
          </g>
          {!mapAsset ? (
            <g style={{ opacity: 0.48 }}>
              <path
                d={`M ${width * 0.05} ${height * 0.30} Q ${width * 0.22} ${height * 0.24}, ${width * 0.34} ${height * 0.44} T ${width * 0.62} ${height * 0.36} T ${width * 0.94} ${height * 0.54}`}
                fill="none" stroke="#5A636A" style={{ strokeWidth: 2.0 * s }}
              />
              <path
                d={`M ${width * 0.14} ${height * 0.76} Q ${width * 0.35} ${height * 0.58}, ${width * 0.52} ${height * 0.72} T ${width * 0.88} ${height * 0.68}`}
                fill="none" stroke="#5A636A" style={{ strokeWidth: 1.6 * s, strokeDasharray: `${6 * s} ${6 * s}` }}
              />
            </g>
          ) : null}
          {/* Subtle antique folded paper creases */}
          <g style={{ opacity: 0.34 }}>
            <line x1={width * 0.335} y1={0} x2={width * 0.330} y2={height} stroke="rgba(255,255,255,0.20)" style={{ strokeWidth: 1.8 * s }} />
            <line x1={width * 0.337} y1={0} x2={width * 0.332} y2={height} stroke="rgba(0,0,0,0.85)" style={{ strokeWidth: 3.0 * s }} />
            <line x1={width * 0.668} y1={0} x2={width * 0.672} y2={height} stroke="rgba(255,255,255,0.16)" style={{ strokeWidth: 1.8 * s }} />
            <line x1={width * 0.670} y1={0} x2={width * 0.674} y2={height} stroke="rgba(0,0,0,0.85)" style={{ strokeWidth: 3.0 * s }} />
            <line x1={0} y1={height * 0.502} x2={width} y2={height * 0.498} stroke="rgba(255,255,255,0.16)" style={{ strokeWidth: 1.6 * s }} />
            <line x1={0} y1={height * 0.505} x2={width} y2={height * 0.501} stroke="rgba(0,0,0,0.85)" style={{ strokeWidth: 3.0 * s }} />
          </g>
        </svg>

        {/* Measured vignette keeping regional coastlines & real city names legible in center */}
        <div style={{
          ...A, inset: 0,
          background: 'radial-gradient(ellipse at 50% 50%, rgba(4,6,8,0.08) 26%, rgba(3,4,6,0.62) 76%, rgba(1,2,3,0.95) 100%)',
        }} />

        {/* Glowing white route line */}
        <svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{ ...A, inset: 0 }}>
          <defs>
            <filter id="routeGlow" x="-30%" y="-30%" width="160%" height="160%">
              <feGaussianBlur stdDeviation={6 * s} result="blur" />
              <feMerge>
                <feMergeNode in="blur" />
                <feMergeNode in="SourceGraphic" />
              </feMerge>
            </filter>
          </defs>
          <path
            d={scalePath(stop.routeD)}
            pathLength={1000}
            fill="none"
            stroke={C.routeColor}
            filter="url(#routeGlow)"
            style={{
              strokeWidth: Math.round(7.5 * s),
              strokeLinecap: 'round',
              strokeDasharray: '1000',
              strokeDashoffset: String((1 - routeDraw) * 1000),
            }}
          />
        </svg>

        {/* Bold crimson film splice / cut mark stamping on the route */}
        {markHitFast ? (
          <MotionBlur time={time} fps={safeFps} shutter={180} samples={10} render={renderMark} />
        ) : (
          renderMark(time)
        )}

        {/* Bold wide-tracked uppercase location label */}
        <div style={{
          ...A,
          left: 0,
          right: 0,
          top: Math.round((stop.labelY || 0.66) * height - labelSize * 0.65),
          display: 'flex',
          justifyContent: 'center',
          padding: `0 ${Math.round(width * 0.08)}px`,
          opacity: labelAlpha,
          transform: `translateY(${((1 - labelAlpha) * 10 * s).toFixed(2)}px)`,
        }}>
          <div style={{
            fontFamily: `${C.font}, Inter, sans-serif`,
            fontSize: labelSize,
            fontWeight: 700,
            letterSpacing: '0.30em',
            paddingLeft: '0.30em',
            color: '#FFFFFF',
            textAlign: 'center',
            textShadow: '0 0 18px rgba(255,255,255,0.34), 0 4px 18px rgba(0,0,0,0.95)',
          }}>
            {stop.label}
          </div>
        </div>
      </div>

      {/* Subtle film grain over obsidian dark */}
      <div style={{
        ...A,
        inset: -40,
        opacity: 0.14,
        pointerEvents: 'none',
        mixBlendMode: 'overlay',
        transform: `translate(${grainX}px, ${grainY}px)`,
        backgroundImage: 'radial-gradient(rgba(255,255,255,0.6) 0.8px, transparent 0.8px)',
        backgroundSize: '4px 4px',
      }} />
    </div>
  );
}
