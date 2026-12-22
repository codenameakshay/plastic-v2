// size: 1920x1080 (adapts to 1080x1920)
// Story Launch Film — Act 4 Callback Museum Room (Three.js) & Clean White End Card (Rule 12 & Rule 5):
// Part 1: Grey 3D museum room with gridded skylights, concrete floor, and white plinths holding the Act 1 evolution artifacts
//         (lantern, compass/globe, gold coins, gramophone, vintage CRT, film reel), gliding to the hero center pedestal
//         where the old app icon flashes into the flat single-colour product mark from CONFIG.logoPath.
// Part 2: Exact position-locked match cut (Rule 5) to a pure white end card with rhythmic tonal pulses, left CTA,
//         right product name, and a clear, readable bottom line (or empty to omit).
// Edit CONFIG only. Times are seconds from the start of THIS clip.
import { Canvas } from '@react-three/fiber';
import { LinearFilter, RGBAFormat, SRGBColorSpace } from 'three';

export default function Graphic({ time, width, height }) {
  const CONFIG = {
    font: 'Plus Jakarta Sans',
    ctaLeft: 'Get early access',
    ctaRight: 'yourapp.example',
    footnote: 'Built for speed · Local · Always yours',
    // Single flat-colour geometric mark (100x100 viewBox, fill-rule="evenodd"). Replace with your own SVG path.
    logoPath: 'M32 10H68C80.15 10 90 19.85 90 32V68C90 80.15 80.15 90 68 90H32C19.85 90 10 80.15 10 68V32C10 19.85 19.85 10 32 10ZM34 28C31.24 28 29 30.24 29 33V67C29 69.76 31.24 72 34 72C36.76 72 39 69.76 39 67V33C39 30.24 36.76 28 34 28ZM50.5 29.5C47.7 27.9 44.5 29.9 44.5 33.1V66.9C44.5 70.1 47.7 72.1 50.5 70.5L74.2 53.6C76.7 51.8 76.7 48.2 74.2 46.4L50.5 29.5Z',
    accent: '#141416',
    // Exact local times inside this 9.20s clip (starts at 65.80s global):
    morphAt: 5.38,       // 71.18s global ("starts today.") — hero plinth swaps old icon -> neutral product mark
    endCardAt: 6.00,     // 71.80s global — match cut to clean white end card
    shimmerBeats: [6.30, 6.71, 7.12, 7.53], // 0.41s rhythmic pulses on end card
  };

  const C = CONFIG;
  const A = { position: 'absolute' };
  const clamp = (v, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
  const easeOut = (x) => 1 - Math.pow(1 - clamp(x), 3);
  const easeInOut = (x) => {
    const t = clamp(x);
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  };
  const s = Math.min(width / 1920, height / 1080);
  const isTall = height > width;
  const parseHex = (hex) => {
    const h = (hex || '#000000').replace('#', '');
    const full = h.length === 3 ? h.split('').map((c) => c + c).join('') : h;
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
  const softAccent = mixHex(C.accent, '#ffffff', 0.19);

  // Flat single-colour neutral mark (shared in exact pixel lock between 3D museum hero & white end card!)
  const renderHeroMark = (tilePx, mode, sheenPhase) => {
    if (mode === 'legacy') {
      return (
        <div style={{
          width: tilePx * 0.82,
          height: tilePx * 0.82,
          borderRadius: Math.round(tilePx * 0.20),
          background: 'linear-gradient(180deg, #60a5fa 0%, #2563eb 100%)',
          boxShadow: `0 ${14 * s}px ${36 * s}px rgba(37,99,235,0.30), inset 0 ${2 * s}px ${4 * s}px rgba(255,255,255,0.38)`,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
        }}>
          <svg width={tilePx * 0.50} height={tilePx * 0.50} viewBox="0 0 40 40" fill="none" stroke="#ffffff" strokeWidth="2.8" strokeLinejoin="round">
            <rect x="5" y="9" width="30" height="22" rx="4" fill="rgba(255,255,255,0.18)" />
            <line x1="5" y1="15" x2="35" y2="15" />
            <line x1="12" y1="9" x2="10" y2="15" />
            <line x1="20" y1="9" x2="18" y2="15" />
            <line x1="28" y1="9" x2="26" y2="15" />
            <polygon points="17,19 26,23 17,27" fill="#ffffff" stroke="none" />
          </svg>
        </div>
      );
    }

    // Subtle rhythmic pulse scale on each beat while keeping the mark strictly in CONFIG.accent family
    const beatPulse = sheenPhase > 0 && sheenPhase < 1 ? 1 + 0.045 * Math.sin(sheenPhase * Math.PI) : 1;
    const fillCol = mode === 'soft' ? softAccent : C.accent;
    return (
      <div style={{
        width: tilePx,
        height: tilePx,
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        position: 'relative',
        transform: `scale(${beatPulse})`,
      }}>
        <svg
          width={tilePx}
          height={tilePx}
          viewBox="0 0 100 100"
          style={{ display: 'block', overflow: 'visible', filter: `drop-shadow(0 ${12 * s}px ${26 * s}px rgba(0,0,0,0.14))` }}
        >
          <path fill={fillCol} fillRule="evenodd" d={C.logoPath} />
        </svg>
      </div>
    );
  };

  // PART 1: Three.js 3D Grey Museum Gallery Room (0 -> endCardAt)
  if (time < C.endCardAt) {
    const u = easeInOut(time / C.endCardAt);
    const camX = -1.65 * (1 - u) * (1 - u);
    const camY = 1.62 - 0.14 * u;
    const camZ = 9.2 - 7.1 * u;
    const lookX = 0;
    const lookY = 1.48 - 0.08 * u;
    const lookZ = -4.2;

    const floorTex = Uint8Array.from({ length: 64 * 64 * 4 }, (_, i) => {
      const c = i % 4;
      const x = (i >> 2) % 64;
      const y = (i >> 2) >> 6;
      const n = Math.sin(x * 12.9898 + y * 78.233) * 43758.5453;
      const grain = (n - Math.floor(n) - 0.5) * 16;
      const base = 98 + grain;
      return c === 3 ? 255 : Math.max(40, Math.min(180, Math.round(base)));
    });

    const plinth = (key, x, z, h = 1.15) => (
      <group key={key} position={[x, 0, z]}>
        <mesh castShadow receiveShadow position={[0, h / 2, 0]}>
          <boxGeometry args={[0.92, h, 0.92]} />
          <meshStandardMaterial color="#e4e5e8" roughness={0.78} />
        </mesh>
      </group>
    );

    const morphed = time >= C.morphAt;
    const flashU = morphed ? Math.exp(-(time - C.morphAt) * 10) : 0;

    // Projected pixel size & screen center of the floating hero mark above the far pedestal
    // At t = endCardAt, camZ = 2.1, pedestal z = -3.8 -> distance = 5.9 -> exact match to 230px end-card mark!
    const distToHero = Math.max(2.5, camZ - (-3.8));
    const iconScreenPx = Math.round((1357 / distToHero) * s);
    const heroShiftX = (-camX / distToHero) * width * 0.48;
    const heroShiftY = (-(1.72 - camY) / distToHero) * height * 0.65;

    return (
      <div style={{ ...A, inset: 0, width, height, background: '#7c7e84', overflow: 'hidden' }}>
        <Canvas
          shadows="percentage"
          gl={{ toneMappingExposure: 1.14 }}
          camera={{ position: [camX, camY, camZ], lookAt: [lookX, lookY, lookZ], fov: isTall ? 56 : 44 }}
        >
          <color attach="background" args={['#94969c']} />
          <fog attach="fog" args={['#94969c', 12, 26]} />

          <ambientLight intensity={0.82} />
          <directionalLight
            castShadow
            position={[0.8, 6.2, 2.5]}
            intensity={2.1}
            color="#f8f9fc"
            shadow-mapSize={[512, 512]}
            shadow-camera-left={-9}
            shadow-camera-right={9}
            shadow-camera-top={9}
            shadow-camera-bottom={-9}
            shadow-radius={4}
            shadow-bias={-0.0004}
          />
          <pointLight position={[0, 3.8, -2.2]} intensity={2.4} distance={12} color="#ffffff" />

          {/* Concrete floor */}
          <mesh receiveShadow rotation={[-Math.PI / 2, 0, 0]} position={[0, 0, 1]}>
            <planeGeometry args={[16, 22]} />
            <meshStandardMaterial roughness={0.55} metalness={0.06}>
              <dataTexture attach="map" args={[floorTex, 64, 64, RGBAFormat]} colorSpace={SRGBColorSpace} magFilter={LinearFilter} needsUpdate />
            </meshStandardMaterial>
          </mesh>

          {/* Architectural grey gallery walls & gridded skylights */}
          <mesh receiveShadow position={[0, 2.6, -5.6]}>
            <boxGeometry args={[14, 5.2, 0.2]} />
            <meshStandardMaterial color="#a6a8ae" roughness={0.9} />
          </mesh>
          <mesh receiveShadow position={[-5.2, 2.6, 1]}>
            <boxGeometry args={[0.2, 5.2, 18]} />
            <meshStandardMaterial color="#96989e" roughness={0.9} />
          </mesh>
          <mesh receiveShadow position={[5.2, 2.6, 1]}>
            <boxGeometry args={[0.2, 5.2, 18]} />
            <meshStandardMaterial color="#96989e" roughness={0.9} />
          </mesh>
          <mesh position={[0, 4.9, 1]}>
            <boxGeometry args={[14, 0.2, 18]} />
            <meshStandardMaterial color="#8d8f96" roughness={0.9} />
          </mesh>
          {[-2.2, 1.4, 5.0].map((zl, li) => (
            <group key={li} position={[0, 4.76, zl]}>
              <mesh>
                <boxGeometry args={[5.8, 0.06, 2.8]} />
                <meshBasicMaterial color="#e8eef7" toneMapped={false} />
              </mesh>
              {[-1.4, 0, 1.4].map((xm, mi) => (
                <mesh key={mi} position={[xm, -0.04, 0]}>
                  <boxGeometry args={[0.08, 0.06, 2.85]} />
                  <meshStandardMaterial color="#8d8f96" />
                </mesh>
              ))}
            </group>
          ))}

          {/* Callback artifacts from Act 1 (Rule 12) */}
          {plinth('p-light', -2.7, 4.4, 1.15)}
          <group position={[-2.7, 1.15, 4.4]}>
            <mesh castShadow position={[0, 0.14, 0]}><cylinderGeometry args={[0.22, 0.26, 0.28, 24]} /><meshStandardMaterial color="#9a7b3f" metalness={0.75} roughness={0.32} /></mesh>
            <mesh position={[0, 0.44, 0]}><cylinderGeometry args={[0.14, 0.18, 0.36, 24]} /><meshStandardMaterial color="#fde68a" emissive="#f59e0b" emissiveIntensity={1.6} roughness={0.2} /></mesh>
            <mesh castShadow position={[0, 0.68, 0]}><coneGeometry args={[0.22, 0.16, 24]} /><meshStandardMaterial color="#785c2b" metalness={0.8} roughness={0.3} /></mesh>
          </group>

          {plinth('p-maps', 2.7, 4.4, 1.15)}
          <group position={[2.7, 1.15, 4.4]}>
            <mesh castShadow position={[0, 0.08, 0]}><cylinderGeometry args={[0.18, 0.22, 0.16, 24]} /><meshStandardMaterial color="#6b4e2e" roughness={0.6} /></mesh>
            <mesh castShadow position={[0, 0.52, 0]} rotation={[0.25, time * 0.25, 0.2]}><sphereGeometry args={[0.34, 28, 20]} /><meshStandardMaterial color="#c8b58a" roughness={0.55} /></mesh>
          </group>

          {plinth('p-money', -2.7, 1.4, 1.15)}
          <group position={[-2.7, 1.15, 1.4]}>
            {[[-0.14, 0.16, 0.08, 0.32], [0.16, 0.24, -0.06, 0.48], [0.02, 0.12, 0.18, 0.24]].map(([cx, cy, cz, ch], ci) => (
              <mesh key={ci} castShadow position={[cx, cy, cz]}><cylinderGeometry args={[0.17, 0.17, ch, 24]} /><meshStandardMaterial color="#d4af37" metalness={0.85} roughness={0.22} /></mesh>
            ))}
          </group>

          {plinth('p-music', 2.7, 1.4, 1.15)}
          <group position={[2.7, 1.15, 1.4]} rotation={[0, -0.4, 0]}>
            <mesh castShadow position={[0, 0.16, 0]}><boxGeometry args={[0.52, 0.32, 0.52]} /><meshStandardMaterial color="#5c3a21" roughness={0.65} /></mesh>
            <mesh castShadow position={[0, 0.34, 0]}><cylinderGeometry args={[0.22, 0.22, 0.03, 24]} /><meshStandardMaterial color="#18181b" roughness={0.3} /></mesh>
            <mesh castShadow position={[0.08, 0.66, -0.05]} rotation={[0.55, 0, -0.45]}><coneGeometry args={[0.32, 0.58, 24, 1, true]} /><meshStandardMaterial color="#c99c4a" metalness={0.8} roughness={0.28} side={2} /></mesh>
          </group>

          {plinth('p-comp', -2.7, -1.6, 1.15)}
          <group position={[-2.7, 1.15, -1.6]} rotation={[0, 0.32, 0]}>
            <mesh castShadow position={[0, 0.30, 0]}><boxGeometry args={[0.56, 0.56, 0.48]} /><meshStandardMaterial color="#d6cfc2" roughness={0.72} /></mesh>
            <mesh position={[0, 0.34, 0.245]}><planeGeometry args={[0.42, 0.32]} /><meshStandardMaterial color="#1e293b" roughness={0.2} emissive="#0f172a" /></mesh>
            <mesh castShadow position={[0, 0.05, 0.36]}><boxGeometry args={[0.54, 0.08, 0.20]} /><meshStandardMaterial color="#cfc8b8" roughness={0.75} /></mesh>
          </group>

          {plinth('p-film', 2.7, -1.6, 1.15)}
          <group position={[2.7, 1.15, -1.6]} rotation={[0, -0.35, 0]}>
            <mesh castShadow position={[0, 0.24, 0]}><boxGeometry args={[0.48, 0.42, 0.32]} /><meshStandardMaterial color="#27272a" roughness={0.55} metalness={0.35} /></mesh>
            <mesh castShadow position={[-0.14, 0.62, 0]} rotation={[Math.PI / 2, 0, 0]}><cylinderGeometry args={[0.20, 0.20, 0.06, 24]} /><meshStandardMaterial color="#52525b" metalness={0.7} roughness={0.3} /></mesh>
            <mesh castShadow position={[0.16, 0.60, 0]} rotation={[Math.PI / 2, 0, 0]}><cylinderGeometry args={[0.18, 0.18, 0.06, 24]} /><meshStandardMaterial color="#52525b" metalness={0.7} roughness={0.3} /></mesh>
          </group>

          {/* HERO CENTER PEDESTAL */}
          {plinth('p-hero', 0, -3.8, 1.24)}
        </Canvas>

        {/* Floating crisp flat mark cleanly pinned above the hero pedestal, scaling with perspective dolly */}
        <div style={{
          ...A,
          left: width * 0.5 + heroShiftX,
          top: height * 0.48 + heroShiftY,
          transform: `translate(-50%, -50%) scale(${morphed ? 1 + flashU * 0.16 : 1})`,
          filter: flashU > 0.05 ? `drop-shadow(0 0 ${38 * flashU * s}px rgba(255,255,255,0.95))` : 'none',
        }}>
          {renderHeroMark(iconScreenPx, morphed ? 'brand' : 'legacy', morphed ? clamp((time - C.morphAt) / 0.45) : 0)}
        </div>
      </div>
    );
  }

  // PART 2: Clean pure-white End Card — exact match-cut lock on the center flat neutral mark! (Rule 5)
  const et = time - C.endCardAt;
  const textU = easeOut((et - 0.18) / 0.45);
  const footU = easeOut((et - 0.55) / 0.50);
  const iconPx = Math.round(230 * s);

  // Rhythmic beat pulses on the 0.41s ticks (strictly one flat neutral colour family)
  let tileMode = 'brand';
  let sheenPhase = 0;
  for (let i = 0; i < C.shimmerBeats.length; i++) {
    const b = C.shimmerBeats[i];
    if (time >= b && time < b + 0.36) {
      tileMode = i % 2 === 0 ? 'soft' : 'brand';
      sheenPhase = clamp((time - b) / 0.36);
      break;
    }
  }

  return (
    <div style={{
      ...A,
      inset: 0,
      width,
      height,
      background: '#fbf9fc',
      display: 'flex',
      alignItems: 'center',
      justifyContent: 'center',
      overflow: 'hidden',
      fontFamily: `${C.font}, Inter, sans-serif`,
    }}>
      {/* Horizontal lockup: Left CTA — Center Flat Mark (exact match-cut position!) — Right Wordmark */}
      <div style={{
        display: 'flex',
        flexDirection: isTall ? 'column' : 'row',
        alignItems: 'center',
        justifyContent: 'center',
        gap: `${isTall ? 38 * s : 62 * s}px`,
      }}>
        {(() => {
          const maxSideChars = Math.max(C.ctaLeft.length, C.ctaRight.length);
          const sideW = isTall ? 'auto' : Math.min(620, Math.max(380, maxSideChars <= 16 ? 380 : maxSideChars * 28)) * s;
          const leftSize = Math.round(Math.min(38, 680 / Math.max(16, C.ctaLeft.length)) * s);
          const rightSize = Math.round(Math.min(44, 760 / Math.max(15, C.ctaRight.length)) * s);
          return (
            <>
              <div style={{
                width: sideW,
                textAlign: isTall ? 'center' : 'right',
                fontSize: leftSize,
                fontWeight: 500,
                letterSpacing: '-0.02em',
                color: '#3f3f46',
                opacity: textU,
                transform: `translateX(${(1 - textU) * 28 * s}px)`,
                whiteSpace: isTall ? 'normal' : 'nowrap',
              }}>
                {C.ctaLeft}
              </div>

              <div>
                {renderHeroMark(iconPx, tileMode, sheenPhase)}
              </div>

              <div style={{
                width: sideW,
                textAlign: isTall ? 'center' : 'left',
                fontSize: rightSize,
                fontWeight: 700,
                letterSpacing: '-0.03em',
                color: C.accent,
                opacity: textU,
                transform: `translateX(${-(1 - textU) * 28 * s}px)`,
                whiteSpace: isTall ? 'normal' : 'nowrap',
              }}>
                {C.ctaRight}
              </div>
            </>
          );
        })()}
      </div>

      {/* Clearly readable bottom line (omit by setting CONFIG.footnote = '') */}
      {C.footnote ? (
        <div style={{
          ...A,
          bottom: height * 0.08,
          left: 0,
          right: 0,
          textAlign: 'center',
          fontFamily: 'Inter, sans-serif',
          fontSize: Math.round(24 * s),
          fontWeight: 500,
          color: '#52525b',
          letterSpacing: '-0.01em',
          opacity: footU,
        }}>
          {C.footnote}
        </div>
      ) : null}
    </div>
  );
}
