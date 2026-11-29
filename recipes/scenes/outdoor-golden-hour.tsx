import { Canvas } from '@react-three/fiber';
import { BackSide, EquirectangularReflectionMapping, FloatType, Shape, Vector2 } from 'three';

export default function Graphic({ time, width, height }) {
  const DURATION = 10;
  const clamp01 = v => Math.min(1, Math.max(0, v));
  const ease = v => {
    const t = clamp01(v);
    return t * t * (3 - 2 * t);
  };
  const mix = (a, b, t) => a + (b - a) * t;
  const hash = (x, z) => {
    const h = Math.sin(x * 127.1 + z * 311.7) * 43758.5453;
    return h - Math.floor(h);
  };
  // Smooth value noise and fBm: the same function shapes the terrain and places the trees on it.
  const noise = (x, z) => {
    const xi = Math.floor(x);
    const zi = Math.floor(z);
    const fx = x - xi;
    const fz = z - zi;
    const u = fx * fx * (3 - 2 * fx);
    const w = fz * fz * (3 - 2 * fz);
    return mix(mix(hash(xi, zi), hash(xi + 1, zi), u), mix(hash(xi, zi + 1), hash(xi + 1, zi + 1), u), w);
  };
  const fbm = (x, z) => noise(x, z) * 0.5 + noise(x * 2.1, z * 2.1) * 0.25 + noise(x * 4.3, z * 4.3) * 0.125;
  // Open ground around the cabin and along the camera's path, so nothing scattered blocks the shot.
  const pathDistance = (x, z) => {
    const t = clamp01(((x - 0) * 6 + (z + 4) * 22) / (6 * 6 + 22 * 22));
    return Math.hypot(x - 6 * t, z + 4 - 22 * t);
  };
  const clearing = (x, z) => clamp01((Math.min(Math.hypot(x, z + 4) - 4, pathDistance(x, z)) - 3) / 8);
  const groundHeight = (x, z) => (fbm(x * 0.06, z * 0.06) - 0.45) * 7 * clearing(x, z);

  // Terrain: a heightfield grid with analytic normals and per-vertex colour.
  const SIZE = 120;
  const GRID = 120;
  const verts = (GRID + 1) * (GRID + 1);
  const at = k => [((k % (GRID + 1)) / GRID - 0.5) * SIZE, (Math.floor(k / (GRID + 1)) / GRID - 0.5) * SIZE];
  const positions = Float32Array.from({ length: verts * 3 }, (_, i) => {
    const [x, z] = at((i / 3) | 0);
    return [x, groundHeight(x, z), z][i % 3];
  });
  const normals = Float32Array.from({ length: verts * 3 }, (_, i) => {
    const [x, z] = at((i / 3) | 0);
    const dx = groundHeight(x + 0.5, z) - groundHeight(x - 0.5, z);
    const dz = groundHeight(x, z + 0.5) - groundHeight(x, z - 0.5);
    const n = [-dx, 1, -dz];
    return n[i % 3] / Math.hypot(n[0], n[1], n[2]);
  });
  const colors = Float32Array.from({ length: verts * 3 }, (_, i) => {
    const [x, z] = at((i / 3) | 0);
    const dirt = 1 - clamp01((Math.hypot(x, z + 4) - 3) / 4);
    const g = fbm(x * 0.4, z * 0.4);
    return [mix(0.2 + g * 0.1, 0.36, dirt), mix(0.3 + g * 0.12, 0.27, dirt), mix(0.1, 0.18, dirt)][i % 3];
  });
  const index = Uint32Array.from({ length: GRID * GRID * 6 }, (_, i) => {
    const cell = (i / 6) | 0;
    const a = Math.floor(cell / GRID) * (GRID + 1) + (cell % GRID);
    return [a, a + GRID + 1, a + 1, a + 1, a + GRID + 1, a + GRID + 2][i % 6];
  });

  // Forest: one instanced mesh per part, placed by rejection sampling outside the clearing.
  const trees = Array.from({ length: 700 }, (_, k) => {
    const x = (hash(k, 1.3) - 0.5) * 110;
    const z = (hash(k, 7.9) - 0.5) * 110 - 10;
    return { x, z, s: 0.8 + hash(k, 3.1) * 0.9, r: hash(k, 5.7) * 6.28 };
  }).filter(t => clearing(t.x, t.z) > 0.25);
  const treeMatrices = (lift, sy) =>
    Float32Array.from({ length: trees.length * 16 }, (_, i) => {
      const { x, z, s, r } = trees[(i / 16) | 0];
      const c = Math.cos(r) * s;
      const n = Math.sin(r) * s;
      const y = groundHeight(x, z) + lift * s;
      return [c, 0, -n, 0, 0, sy * s, 0, 0, n, 0, c, 0, x, y, z, 1][i % 16];
    });

  // Sun low in the west; the sky shader, the environment map and the light all use this direction.
  const sun = [-0.62, 0.16, -0.77];
  const sky = (dx, dy, dz, c) => {
    const up = clamp01(dy);
    const horizon = [1.0, 0.62, 0.36][c];
    const zenith = [0.22, 0.38, 0.62][c];
    const d = clamp01(dx * sun[0] + dy * sun[1] + dz * sun[2]);
    return mix(horizon, zenith, Math.pow(up, 0.5)) + Math.pow(d, 64) * 30 * [1, 0.8, 0.55][c] + Math.pow(d, 6) * 0.6;
  };
  const ENV_W = 128;
  const ENV_H = 64;
  const env = Float32Array.from({ length: ENV_W * ENV_H * 4 }, (_, i) => {
    const p = i >> 2;
    const c = i & 3;
    if (c === 3) return 1;
    const phi = ((p % ENV_W) / ENV_W) * Math.PI * 2;
    const theta = (Math.floor(p / ENV_W) / ENV_H) * Math.PI;
    const dy = -Math.cos(theta);
    const r = Math.sin(theta);
    return dy < 0 ? [0.12, 0.1, 0.06][c] : sky(-Math.cos(phi) * r, dy, Math.sin(phi) * r, c);
  });

  const gable = new Shape([new Vector2(-2, 0), new Vector2(2, 0), new Vector2(0, 1.4)]);

  // Camera rig: a slow dolly toward the cabin with a slight crane down, aimed at the door.
  const shot = ease(time / DURATION);
  const eye = [mix(6, 3.5, shot), mix(4.2, 2.4, shot), mix(16, 7, shot)];
  const target = [0, 1.6, -4];

  return (
    <div style={{ width, height }}>
      <Canvas
        shadows
        gl={{ toneMappingExposure: 0.9 }}
        camera={{ position: eye, fov: 40, near: 0.1, far: 400, lookAt: target }}
      >
        <dataTexture
          attach="environment"
          args={[env, ENV_W, ENV_H]}
          type={FloatType}
          mapping={EquirectangularReflectionMapping}
          needsUpdate
        />
        <fog attach="fog" args={['#e0a070', 20, 110]} />
        <mesh scale={300}>
          <sphereGeometry args={[1, 48, 24]} />
          <shaderMaterial
            side={BackSide}
            depthWrite={false}
            fog={false}
            uniforms={{ sun: { value: sun } }}
            vertexShader={`varying vec3 vDir; void main() { vDir = normalize(position); gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }`}
            fragmentShader={`
              uniform vec3 sun; varying vec3 vDir;
              void main() {
                vec3 d = normalize(vDir);
                float up = clamp(d.y, 0.0, 1.0);
                vec3 col = mix(vec3(1.0, 0.62, 0.36), vec3(0.22, 0.38, 0.62), pow(up, 0.5));
                float s = clamp(dot(d, normalize(sun)), 0.0, 1.0);
                col += pow(s, 900.0) * vec3(6.0, 5.0, 3.6) + pow(s, 8.0) * vec3(0.6, 0.35, 0.15);
                gl_FragColor = vec4(col, 1.0);
                #include <tonemapping_fragment>
                #include <colorspace_fragment>
              }`}
          />
        </mesh>
        <hemisphereLight args={['#ffd2a8', '#3a4a2a', 0.5]} />
        <directionalLight
          castShadow
          position={[sun[0] * 60, sun[1] * 60 + 4, sun[2] * 60]}
          intensity={3.2}
          color="#ffc58a"
          shadow-mapSize={[4096, 4096]}
          shadow-radius={3}
          shadow-bias={-0.0004}
          shadow-normalBias={0.04}
          shadow-camera-left={-45}
          shadow-camera-right={45}
          shadow-camera-top={45}
          shadow-camera-bottom={-45}
          shadow-camera-far={150}
        />

        <mesh receiveShadow>
          <bufferGeometry>
            <bufferAttribute attach="attributes-position" args={[positions, 3]} />
            <bufferAttribute attach="attributes-normal" args={[normals, 3]} />
            <bufferAttribute attach="attributes-color" args={[colors, 3]} />
            <bufferAttribute attach="index" args={[index, 1]} />
          </bufferGeometry>
          <meshStandardMaterial vertexColors roughness={1} />
        </mesh>

        <instancedMesh args={[undefined, undefined, trees.length]} castShadow receiveShadow>
          <instancedBufferAttribute attach="instanceMatrix" args={[treeMatrices(1, 1), 16]} />
          <cylinderGeometry args={[0.18, 0.28, 2, 6]} />
          <meshStandardMaterial color="#4a3222" roughness={1} />
        </instancedMesh>
        <instancedMesh args={[undefined, undefined, trees.length]} castShadow receiveShadow>
          <instancedBufferAttribute attach="instanceMatrix" args={[treeMatrices(4.2, 1.5), 16]} />
          <coneGeometry args={[1.7, 4, 7]} />
          <meshStandardMaterial color="#26401f" roughness={0.9} flatShading />
        </instancedMesh>

        <group position={[0, 0, -4]}>
          <mesh castShadow receiveShadow position={[0, 1.2, 0]}>
            <boxGeometry args={[4, 2.4, 3]} />
            <meshStandardMaterial color="#6b4428" roughness={0.9} />
          </mesh>
          {[-1, 1].map(side => (
            <mesh key={side} castShadow position={[side * 1.0, 3.12, 0]} rotation={[0, 0, side * -0.62]}>
              <boxGeometry args={[2.6, 0.14, 3.5]} />
              <meshStandardMaterial color="#3b2a20" roughness={0.8} />
            </mesh>
          ))}
          <mesh castShadow position={[0, 2.4, -1.5]}>
            <extrudeGeometry args={[gable, { depth: 3, bevelEnabled: false }]} />
            <meshStandardMaterial color="#6b4428" roughness={0.9} />
          </mesh>
          <mesh position={[0, 0.9, 1.51]}>
            <boxGeometry args={[0.8, 1.6, 0.04]} />
            <meshStandardMaterial color="#3a2414" />
          </mesh>
          {[-1.2, 1.2].map(x => (
            <mesh key={x} position={[x, 1.4, 1.51]}>
              <boxGeometry args={[0.7, 0.6, 0.04]} />
              <meshStandardMaterial color="#ffb35c" emissive="#ff9a3c" emissiveIntensity={2} />
            </mesh>
          ))}
        </group>
      </Canvas>
    </div>
  );
}
