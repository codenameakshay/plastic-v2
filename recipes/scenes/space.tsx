import { Canvas } from '@react-three/fiber';
import { AdditiveBlending, BackSide } from 'three';

export default function Graphic({ time, width, height }) {
  const DURATION = 10;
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

  const sun = [1, 0.25, 0.35];
  // Starfield: points on a far sphere, brightness varied per star.
  const STARS = 3000;
  const starPositions = Float32Array.from({ length: STARS * 3 }, (_, i) => {
    const k = (i / 3) | 0;
    const z = hash(k) * 2 - 1;
    const a = hash(k + 0.5) * Math.PI * 2;
    const r = Math.sqrt(1 - z * z) * 400;
    return [Math.cos(a) * r, z * 400, Math.sin(a) * r][i % 3];
  });
  const starColors = Float32Array.from({ length: STARS * 3 }, (_, i) => {
    const b = 0.25 + Math.pow(hash(((i / 3) | 0) + 0.25), 6) * 2;
    return b * [1, 0.95, 0.9][i % 3];
  });

  const noise = `
    float hash3(vec3 p) { return fract(sin(dot(p, vec3(127.1, 311.7, 74.7))) * 43758.5453); }
    float noise3(vec3 p) {
      vec3 i = floor(p); vec3 f = fract(p); f = f * f * (3.0 - 2.0 * f);
      return mix(mix(mix(hash3(i), hash3(i + vec3(1, 0, 0)), f.x), mix(hash3(i + vec3(0, 1, 0)), hash3(i + vec3(1, 1, 0)), f.x), f.y),
                 mix(mix(hash3(i + vec3(0, 0, 1)), hash3(i + vec3(1, 0, 1)), f.x), mix(hash3(i + vec3(0, 1, 1)), hash3(i + vec3(1, 1, 1)), f.x), f.y), f.z);
    }
    float fbm(vec3 p) { float v = 0.0; float a = 0.5; for (int i = 0; i < 6; i++) { v += a * noise3(p); p *= 2.03; a *= 0.5; } return v; }`;
  const surface = `
    uniform vec3 sun; uniform float spin; varying vec3 vLocal; varying vec3 vNormal;
    ${noise}
    void main() {
      float c = cos(spin), s = sin(spin);
      vec3 p = vec3(c * vLocal.x + s * vLocal.z, vLocal.y, -s * vLocal.x + c * vLocal.z);
      float land = smoothstep(0.47, 0.5, fbm(p * 1.8));
      float ice = smoothstep(0.82, 0.9, abs(p.y));
      vec3 ocean = mix(vec3(0.005, 0.02, 0.07), vec3(0.01, 0.05, 0.13), fbm(p * 6.0));
      vec3 ground = mix(vec3(0.07, 0.12, 0.04), vec3(0.24, 0.19, 0.11), fbm(p * 5.0 + 3.0));
      vec3 albedo = mix(mix(ocean, ground, land), vec3(0.9), ice);
      float cloud = smoothstep(0.55, 0.75, fbm(p * 3.0 + vec3(spin * 0.4, 0.0, 0.0)));
      float day = dot(normalize(vNormal), normalize(sun));
      float lit = smoothstep(-0.08, 0.25, day);
      vec3 col = mix(albedo, vec3(0.95), cloud) * lit * 1.3;
      col += (1.0 - lit) * land * (1.0 - cloud) * step(0.66, fbm(p * 90.0)) * smoothstep(0.45, 0.6, fbm(p * 7.0)) * vec3(1.0, 0.62, 0.28) * 1.2;
      col += pow(max(dot(reflect(-normalize(sun), normalize(vNormal)), vec3(0, 0, 1)), 0.0), 40.0) * (1.0 - land) * 0.4 * lit;
      gl_FragColor = vec4(col, 1.0);
      #include <tonemapping_fragment>
      #include <colorspace_fragment>
    }`;
  const atmosphere = `
    uniform vec3 sun; varying vec3 vNormal; varying vec3 vView;
    void main() {
      float rim = pow(1.0 - abs(dot(normalize(vNormal), normalize(vView))), 3.0);
      float day = smoothstep(-0.3, 0.4, dot(normalize(vNormal), normalize(sun)));
      gl_FragColor = vec4(vec3(0.3, 0.6, 1.0) * rim * day * 1.6, 1.0);
    }`;
  const vertex = `
    varying vec3 vLocal; varying vec3 vNormal; varying vec3 vView;
    void main() {
      vLocal = normalize(position);
      vNormal = normalize(mat3(modelMatrix) * normal);
      vec4 world = modelMatrix * vec4(position, 1.0);
      vView = cameraPosition - world.xyz;
      gl_Position = projectionMatrix * viewMatrix * world;
    }`;

  // Camera rig: orbit a quarter turn from the night side into daylight while pushing in.
  const shot = ease(time / DURATION);
  const angle = mix(-1.9, -0.6, shot);
  const distance = mix(7.5, 4.6, shot);

  return (
    <div style={{ width, height }}>
      <Canvas
        camera={{
          position: [Math.sin(angle) * distance, 0.6, Math.cos(angle) * distance],
          fov: 35,
          far: 1000,
          lookAt: [0, 0, 0],
        }}
      >
        <color attach="background" args={['#000004']} />
        <points>
          <bufferGeometry>
            <bufferAttribute attach="attributes-position" args={[starPositions, 3]} />
            <bufferAttribute attach="attributes-color" args={[starColors, 3]} />
          </bufferGeometry>
          <pointsMaterial size={1.4} sizeAttenuation={false} vertexColors toneMapped={false} />
        </points>
        <mesh>
          <sphereGeometry args={[1.5, 128, 64]} />
          <shaderMaterial
            uniforms={{ sun: { value: sun }, spin: { value: time * 0.03 } }}
            vertexShader={vertex}
            fragmentShader={surface}
          />
        </mesh>
        <mesh scale={1.06}>
          <sphereGeometry args={[1.5, 96, 48]} />
          <shaderMaterial
            uniforms={{ sun: { value: sun } }}
            vertexShader={vertex}
            fragmentShader={atmosphere}
            side={BackSide}
            transparent
            blending={AdditiveBlending}
            depthWrite={false}
          />
        </mesh>
        <directionalLight position={sun} intensity={2.4} />
        <mesh position={[6, 1.6, -12]}>
          <sphereGeometry args={[0.42, 64, 32]} />
          <meshStandardMaterial color="#9b978f" roughness={1} />
        </mesh>
      </Canvas>
    </div>
  );
}
