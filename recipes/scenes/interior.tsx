import { Canvas } from '@react-three/fiber';
import { EquirectangularReflectionMapping, FloatType, RepeatWrapping, SRGBColorSpace } from 'three';

export default function Graphic({ time, width, height }) {
  const DURATION = 8;
  const clamp01 = v => Math.min(1, Math.max(0, v));
  const ease = v => {
    const t = clamp01(v);
    return t * t * (3 - 2 * t);
  };
  const mix = (a, b, t) => a + (b - a) * t;
  const hash = n => {
    const h = Math.sin(n * 91.7) * 43758.5453;
    return h - Math.floor(h);
  };

  // Oak planks: one tile of eight boards with grain, tiled across the floor.
  const T = 256;
  const planks = Uint8Array.from({ length: T * T * 4 }, (_, i) => {
    const p = i >> 2;
    const c = i & 3;
    if (c === 3) return 255;
    const x = p % T;
    const y = Math.floor(p / T);
    const board = Math.floor(y / 32);
    const seam = y % 32 === 0 || (x + board * 97) % T === 0 ? 0.55 : 1;
    const grain = 0.88 + 0.12 * Math.sin(x * 0.09 + Math.sin(y * 0.4 + board) * 3 + board * 5);
    const tone = (0.85 + hash(board) * 0.3) * grain * seam;
    return Math.round(255 * clamp01([0.72, 0.55, 0.38][c] * tone));
  });

  // Soft dark disc under furniture: a cheap contact shadow where the shadow map is too coarse.
  const C = 64;
  const contact = Uint8Array.from({ length: C * C * 4 }, (_, i) => {
    const p = i >> 2;
    const d = Math.hypot((p % C) / C - 0.5, Math.floor(p / C) / C - 0.5) * 2;
    return (i & 3) === 3 ? Math.round(150 * Math.pow(clamp01(1 - d), 2)) : 0;
  });

  // Interior environment: warm walls, a bright window to the left.
  const ENV_W = 128;
  const ENV_H = 64;
  const env = Float32Array.from({ length: ENV_W * ENV_H * 4 }, (_, i) => {
    const p = i >> 2;
    const c = i & 3;
    if (c === 3) return 1;
    const u = (p % ENV_W) / ENV_W;
    const v = Math.floor(p / ENV_W) / ENV_H;
    const pane = Math.abs(u - 0.25) < 0.08 && v > 0.45 && v < 0.85 ? 3 : 0;
    return [0.55, 0.47, 0.38][c] * 0.5 + pane;
  });

  // Camera rig: a slow push-in across the room.
  const shot = ease(time / DURATION);
  const eye = [mix(1.6, 1.1, shot), mix(1.55, 1.4, shot), mix(6.2, 4.6, shot)];
  const target = [-0.3, 0.75, 0];

  const wall = '#e9e3d9';
  const box = (key, position, size, color, rough = 0.8) => (
    <mesh key={key} castShadow receiveShadow position={position}>
      <boxGeometry args={size} />
      <meshStandardMaterial color={color} roughness={rough} />
    </mesh>
  );
  const shadowDisc = (key, x, z, w, d) => (
    <mesh key={key} position={[x, 0.004, z]} rotation={[-Math.PI / 2, 0, 0]}>
      <planeGeometry args={[w, d]} />
      <meshBasicMaterial transparent depthWrite={false}>
        <dataTexture attach="map" args={[contact, C, C]} needsUpdate />
      </meshBasicMaterial>
    </mesh>
  );

  return (
    <div style={{ width, height }}>
      <Canvas shadows gl={{ toneMappingExposure: 0.8 }} camera={{ position: eye, fov: 42, lookAt: target }}>
        <color attach="background" args={['#f4efe6']} />
        <dataTexture
          attach="environment"
          args={[env, ENV_W, ENV_H]}
          type={FloatType}
          mapping={EquirectangularReflectionMapping}
          needsUpdate
        />
        <ambientLight intensity={0.12} color="#ffeedd" />
        {/* Sun through the window: the shadow camera is fitted to the room so the frame's shadow stays sharp. */}
        <directionalLight
          castShadow
          position={[-9, 5, -1.5]}
          intensity={5}
          color="#ffe2b8"
          shadow-mapSize={[4096, 4096]}
          shadow-radius={2}
          shadow-bias={-0.0003}
          shadow-camera-left={-6}
          shadow-camera-right={6}
          shadow-camera-top={6}
          shadow-camera-bottom={-6}
        />
        {/* Bounce: warm light thrown back up from the sunlit floor patch. */}
        <pointLight position={[-0.8, 0.4, 0.6]} intensity={1.4} distance={6} color="#ffcf9a" />
        <pointLight castShadow position={[2.1, 1.55, -1.2]} intensity={1.6} distance={5} color="#ffb870" />

        {/* Floor and walls; the left wall is built around a window opening. */}
        <mesh receiveShadow rotation={[-Math.PI / 2, 0, 0]}>
          <planeGeometry args={[8, 8]} />
          <meshStandardMaterial roughness={0.75} envMapIntensity={0.35}>
            <dataTexture
              attach="map"
              args={[planks, T, T]}
              wrapS={RepeatWrapping}
              wrapT={RepeatWrapping}
              repeat={[2, 4]}
              colorSpace={SRGBColorSpace}
              needsUpdate
            />
          </meshStandardMaterial>
        </mesh>
        {box('back', [0, 1.5, -2.5], [8, 3, 0.1], wall, 0.95)}
        {box('left-low', [-2.5, 0.35, 2], [0.1, 0.7, 9], wall, 0.95)}
        {box('left-high', [-2.5, 2.75, 2], [0.1, 0.5, 9], wall, 0.95)}
        {box('left-back', [-2.5, 1.5, -2.05], [0.1, 3, 0.9], wall, 0.95)}
        {box('left-front', [-2.5, 1.5, 4.3], [0.1, 3, 5.4], wall, 0.95)}
        {box('right', [3.5, 1.5, 2], [0.1, 3, 9], wall, 0.95)}
        {box('ceiling', [0.5, 3.05, 2], [6.2, 0.1, 9], '#f3efe8', 0.95)}
        {[-1.6, 0, 1.6].map(z => box(`mullion-${z}`, [-2.5, 1.5, z], [0.12, 1.8, 0.06], '#3b3530', 0.6))}
        {box('transom', [-2.5, 1.5, 0], [0.12, 0.06, 3.3], '#3b3530', 0.6)}

        {/* Sofa, coffee table, lamp, plant. */}
        <group position={[0.2, 0, -1.6]}>
          {box('seat', [0, 0.25, 0], [2.4, 0.4, 0.9], '#9a9187')}
          {box('back', [0, 0.65, -0.35], [2.4, 0.6, 0.22], '#958c82')}
          {box('arm-l', [-1.25, 0.45, 0], [0.22, 0.5, 0.9], '#8f877d')}
          {box('arm-r', [1.25, 0.45, 0], [0.22, 0.5, 0.9], '#8f877d')}
          {box('cushion-a', [-0.6, 0.58, -0.12], [0.5, 0.42, 0.14], '#7f8f6a')}
          {box('cushion-b', [0.65, 0.58, -0.12], [0.5, 0.42, 0.14], '#c4673e')}
        </group>
        {shadowDisc('sofa', 0.2, -1.55, 3.2, 1.6)}
        <group position={[0.2, 0, 0]}>
          {box('top', [0, 0.42, 0], [1.3, 0.05, 0.7], '#b98d5c', 0.5)}
          {[-0.6, 0.6].flatMap(x =>
            [-0.3, 0.3].map(z => box(`leg-${x}-${z}`, [x, 0.2, z], [0.05, 0.4, 0.05], '#8a6640'))
          )}
          {box('book', [-0.25, 0.47, 0.05], [0.32, 0.05, 0.24], '#2f4a5c')}
          <mesh castShadow position={[0.3, 0.5, -0.05]}>
            <cylinderGeometry args={[0.05, 0.045, 0.11, 24]} />
            <meshStandardMaterial color="#f2efe9" roughness={0.3} />
          </mesh>
        </group>
        {shadowDisc('table', 0.2, 0, 1.8, 1.1)}
        <group position={[2.1, 0, -1.2]}>
          <mesh castShadow position={[0, 0.8, 0]}>
            <cylinderGeometry args={[0.015, 0.015, 1.6, 8]} />
            <meshStandardMaterial color="#b08a4a" metalness={1} roughness={0.3} />
          </mesh>
          <mesh position={[0, 1.65, 0]}>
            <cylinderGeometry args={[0.16, 0.24, 0.3, 32, 1, true]} />
            <meshStandardMaterial color="#f7f1e6" emissive="#ffcf95" emissiveIntensity={0.6} side={2} />
          </mesh>
        </group>
        <group position={[-1.9, 0, -1.9]}>
          <mesh castShadow position={[0, 0.2, 0]}>
            <cylinderGeometry args={[0.2, 0.16, 0.4, 24]} />
            <meshStandardMaterial color="#efe9df" roughness={0.6} />
          </mesh>
          {Array.from({ length: 14 }, (_, k) => {
            const a = k * 2.4;
            const h = 0.5 + hash(k) * 0.9;
            return (
              <mesh
                key={k}
                castShadow
                position={[Math.cos(a) * 0.18, h, Math.sin(a) * 0.18]}
                rotation={[Math.sin(a) * 0.7, a, Math.cos(a) * 0.7]}
              >
                <sphereGeometry args={[0.16, 8, 6]} />
                <meshStandardMaterial color="#3f6b39" roughness={0.7} />
              </mesh>
            );
          })}
        </group>
      </Canvas>
    </div>
  );
}
