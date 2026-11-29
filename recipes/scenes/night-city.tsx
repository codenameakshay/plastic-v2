import { Canvas } from '@react-three/fiber';
import { DoubleSide } from 'three';

export default function Graphic({ time, width, height }) {
  const DURATION = 8;
  const clamp01 = v => Math.min(1, Math.max(0, v));
  const ease = v => {
    const t = clamp01(v);
    return t * t * (3 - 2 * t);
  };
  const mix = (a, b, t) => a + (b - a) * t;
  const hash = n => {
    const h = Math.sin(n * 91.7 + 13.1) * 43758.5453;
    return h - Math.floor(h);
  };

  // Two rows of towers lining a street that runs along -z.
  const towers = Array.from({ length: 80 }, (_, k) => {
    const side = k % 2 === 0 ? -1 : 1;
    const row = Math.floor(k / 2);
    const w = 5 + hash(k) * 4;
    const h = 8 + Math.pow(hash(k + 40), 2) * 45;
    return { x: side * (8 + w / 2 + hash(k + 7) * 3), z: 6 - row * 7.5, w, d: 5 + hash(k + 3) * 2, h };
  });
  const matrices = Float32Array.from({ length: towers.length * 16 }, (_, i) => {
    const { x, z, w, d, h } = towers[(i / 16) | 0];
    return [w, 0, 0, 0, 0, h, 0, 0, 0, 0, d, 0, x, h / 2, z, 1][i % 16];
  });

  // Facades are unlit: lit windows come from world position, so every tower gets the same window size.
  const facade = {
    uniforms: { fogColor: { value: [0.006, 0.007, 0.016] } },
    vertexShader: `
      varying vec3 vWorld; varying vec3 vNormal; varying float vDepth;
      void main() {
        vec4 world = modelMatrix * instanceMatrix * vec4(position, 1.0);
        vWorld = world.xyz;
        vNormal = normalize(mat3(modelMatrix * instanceMatrix) * normal);
        vec4 view = viewMatrix * world;
        vDepth = -view.z;
        gl_Position = projectionMatrix * view;
      }`,
    fragmentShader: `
      uniform vec3 fogColor; varying vec3 vWorld; varying vec3 vNormal; varying float vDepth;
      float hash(vec2 p) { return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
      void main() {
        vec3 n = normalize(vNormal);
        vec2 face = abs(n.x) > 0.5 ? vWorld.zy : vWorld.xy;
        vec2 cell = floor(face / vec2(1.6, 1.4));
        vec2 f = fract(face / vec2(1.6, 1.4));
        float pane = step(0.18, f.x) * step(f.x, 0.82) * step(0.25, f.y) * step(f.y, 0.75);
        float lit = step(0.62, hash(cell + floor(vWorld.x * 0.1) * 17.0));
        vec3 warm = mix(vec3(1.0, 0.72, 0.42), vec3(0.65, 0.8, 1.0), hash(cell * 1.7));
        float shade = abs(n.x) > 0.5 ? 0.6 : 1.0;
        vec3 col = vec3(0.007, 0.008, 0.013) * shade + pane * lit * warm * 0.7;
        if (abs(n.y) > 0.5) col = vec3(0.02);
        float fog = 1.0 - exp(-0.00012 * vDepth * vDepth);
        gl_FragColor = vec4(mix(col, fogColor, clamp(fog, 0.0, 1.0)), 1.0);
        #include <tonemapping_fragment>
        #include <colorspace_fragment>
      }`,
  };

  const neon = [
    { x: -7.6, y: 4, z: -6, w: 0.25, h: 3, color: '#ff2d95' },
    { x: 7.6, y: 5, z: -14, w: 0.25, h: 4, color: '#2de2ff' },
    { x: -7.6, y: 6, z: -24, w: 0.25, h: 2.5, color: '#ffb02d' },
    { x: 7.6, y: 3.5, z: -33, w: 0.25, h: 3, color: '#9d5cff' },
  ];
  // The city, drawn once upright and once mirrored under the wet street.
  const city = mirror => (
    <group scale={[1, mirror ? -1 : 1, 1]}>
      <instancedMesh args={[undefined, undefined, towers.length]}>
        <instancedBufferAttribute attach="instanceMatrix" args={[matrices, 16]} />
        <boxGeometry />
        <shaderMaterial {...facade} side={mirror ? DoubleSide : 0} />
      </instancedMesh>
      {neon.map(sign => (
        <mesh key={sign.z} position={[sign.x, sign.y, sign.z]}>
          <boxGeometry args={[sign.w, sign.h, 1.6]} />
          <meshBasicMaterial color={sign.color} toneMapped={false} />
        </mesh>
      ))}
    </group>
  );

  // Camera rig: a crane from street level up to roof height, drifting forward.
  const shot = ease(time / DURATION);
  const eye = [mix(1.5, 0, shot), mix(1.4, 16, shot), mix(16, 6, shot)];
  const target = [0, mix(4, 9, shot), -30];

  return (
    <div style={{ width, height }}>
      <Canvas camera={{ position: eye, fov: 45, far: 600, lookAt: target }}>
        <color attach="background" args={['#05060c']} />
        <fogExp2 attach="fog" args={['#05060c', 0.011]} />
        <ambientLight intensity={0.15} />
        {neon.map(sign => (
          <pointLight
            key={sign.z}
            position={[sign.x * 0.8, sign.y, sign.z]}
            color={sign.color}
            intensity={60}
            distance={22}
          />
        ))}
        {city(false)}
        {city(true)}
        {/* Wet asphalt: glossy and partly see-through, so the mirrored city reads as a reflection. */}
        <mesh rotation={[-Math.PI / 2, 0, 0]} position={[0, 0, -60]}>
          <planeGeometry args={[200, 200]} />
          <meshStandardMaterial color="#10121a" roughness={0.35} metalness={0.3} transparent opacity={0.82} />
        </mesh>
      </Canvas>
    </div>
  );
}
