import { Canvas } from '@react-three/fiber';
import { EquirectangularReflectionMapping, FloatType, Vector2 } from 'three';

export default function Graphic({ time, width, height }) {
  const DURATION = 6;
  const clamp01 = v => Math.min(1, Math.max(0, v));
  const ease = v => {
    const t = clamp01(v);
    return t * t * (3 - 2 * t);
  };
  const mix = (a, b, t) => a + (b - a) * t;

  // Studio environment: dark room, a large softbox key on the left, a strip light behind for the rim.
  const ENV_W = 256;
  const ENV_H = 128;
  const studio = (u, v, c) => {
    const room = 0.015 + 0.02 * v;
    const key = Math.abs(u - 0.15) < 0.09 && Math.abs(v - 0.62) < 0.18 ? 9 : 0;
    const strip = Math.abs(u - 0.62) < 0.015 && Math.abs(v - 0.55) < 0.3 ? 14 : 0;
    const warm = c === 0 ? 1 : c === 1 ? 0.92 : 0.82;
    return room + (key + strip) * warm;
  };
  const env = Float32Array.from({ length: ENV_W * ENV_H * 4 }, (_, i) => {
    const p = i >> 2;
    const c = i & 3;
    return c === 3 ? 1 : studio((p % ENV_W) / ENV_W, Math.floor(p / ENV_W) / ENV_H, c);
  });

  // Camera rig: a slow eased orbit around the product, aimed at its shoulder.
  const shot = ease(time / DURATION);
  const angle = mix(-0.5, 0.45, shot);
  const radius = mix(5.6, 4.8, shot);
  const target = [0, 0.9, 0];

  // Bottle profile, revolved: radius by height (x = radius, y = height).
  const bottle = [
    [0, 0],
    [0.42, 0],
    [0.48, 0.04],
    [0.5, 0.12],
    [0.5, 1.0],
    [0.46, 1.1],
    [0.32, 1.18],
    [0.16, 1.22],
    [0.15, 1.3],
    [0, 1.3],
  ].map(([x, y]) => new Vector2(x, y));
  const liquid = [
    [0, 0.06],
    [0.44, 0.06],
    [0.45, 0.12],
    [0.45, 0.82],
    [0, 0.82],
  ].map(([x, y]) => new Vector2(x, y));

  return (
    <div style={{ width, height, background: '#0b0a09' }}>
      <Canvas
        shadows
        gl={{ toneMappingExposure: 1.05 }}
        camera={{ position: [Math.sin(angle) * radius, 1.6, Math.cos(angle) * radius], fov: 32, lookAt: target }}
      >
        <color attach="background" args={['#0b0a09']} />
        <dataTexture
          attach="environment"
          args={[env, ENV_W, ENV_H]}
          type={FloatType}
          mapping={EquirectangularReflectionMapping}
          needsUpdate
        />
        <spotLight
          castShadow
          position={[-3, 4, 2]}
          angle={0.45}
          penumbra={1}
          intensity={70}
          color="#fff1dc"
          shadow-mapSize={[2048, 2048]}
          shadow-radius={8}
          shadow-bias={-0.0002}
        />
        <spotLight position={[1.5, 2.5, -3]} angle={0.5} penumbra={1} intensity={45} color="#ffd8a8" />

        <group position={[0, 0.3, 0]}>
          <mesh castShadow>
            <latheGeometry args={[bottle, 96]} />
            <meshPhysicalMaterial transmission={1} thickness={0.6} ior={1.5} roughness={0.04} color="#ffffff" />
          </mesh>
          <mesh>
            <latheGeometry args={[liquid, 96]} />
            <meshPhysicalMaterial color="#a3500c" emissive="#3a1403" roughness={0.15} clearcoat={1} />
          </mesh>
          <mesh castShadow position={[0, 1.48, 0]}>
            <cylinderGeometry args={[0.24, 0.24, 0.36, 64]} />
            <meshStandardMaterial color="#d9b25a" metalness={1} roughness={0.22} />
          </mesh>
        </group>

        <mesh castShadow receiveShadow position={[0, 0.15, 0]}>
          <cylinderGeometry args={[0.95, 1.0, 0.3, 96]} />
          <meshStandardMaterial color="#3a3632" roughness={0.85} />
        </mesh>
        <mesh receiveShadow rotation={[-Math.PI / 2, 0, 0]}>
          <circleGeometry args={[12, 64]} />
          <meshStandardMaterial color="#1a1816" roughness={0.6} />
        </mesh>
        <fog attach="fog" args={['#0b0a09', 5, 11]} />
      </Canvas>
    </div>
  );
}
