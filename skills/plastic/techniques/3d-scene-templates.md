# Start a 3D shot

Choose the scene closest to the shot you need. Save its source as `scene.tsx` and run this check before placing the graphic. Inspect the first and last frames for the camera move.

From a Plastic source checkout, run `node tools/code-render/scene-templates.mjs interior > scene.tsx` to copy a template. The other names are `studio-product`, `outdoor-golden-hour`, `night-city`, and `space`. If you installed Plastic without the checkout, copy the complete TSX block from this guide instead.

For the full camera move, set `--duration 10` for outdoor golden hour or `--duration 8` for night city.

```sh
plastic code check scene.tsx --duration 5 --width 320 --height 180 --out scene-frames --sheet scene.png
```

## Studio product

Give glass and metal something to reflect. This texture puts a bright panel into the scene's environment map without an external image. The front spot casts a soft-edged pool of light, and a cool rim separates the glass from the background.

The vessel uses a revolved profile and a transmissive material. The liquid inside is opaque so it remains visible through the glass. Keep the pedestal's rough surface and the polished cap at different roughness values.

```tsx
import { Canvas } from "@react-three/fiber";
import { EquirectangularReflectionMapping, FloatType, RGBAFormat, Vector2 } from "three";

export default function Graphic({ time }) {
	const env = Float32Array.from({ length:64*32*4 }, (_, i) => {
		const x = (i >> 2) % 64;
		const y = (i >> 2) >> 6;
		if (i % 4 === 3) return 1;
		return x >= 8 && x <= 23 && y >= 14 && y <= 25 ? 6 : 0.04;
	});
	const bottle = [[0,0],[0.36,0],[0.40,0.06],[0.40,0.68],[0.31,0.84],[0.17,0.96],[0.17,1.08]]
		.map(([r,y]) => new Vector2(r,y));
	return (
		<Canvas shadows camera={{ position: [2 - 0.21 * time, 1.45, 4 - 0.14 * time], lookAt: [0, 0.7, 0], fov: 35 }}>
			<color attach="background" args={["#152022"]} />
			<dataTexture attach="environment" args={[env,64,32,RGBAFormat,FloatType]}
				mapping={EquirectangularReflectionMapping} needsUpdate />
			<ambientLight intensity={0.18} />
			<spotLight castShadow position={[-3,4,2]} intensity={76} angle={0.45} penumbra={0.55} />
			<directionalLight position={[-3,1,-2]} color="#92d9f1" intensity={2} />
			<mesh receiveShadow rotation={[-Math.PI/2,0,0]}>
				<planeGeometry args={[30,30]} />
				<meshStandardMaterial color="#253533" roughness={0.9} />
			</mesh>
			<mesh castShadow receiveShadow position={[0,0.18,0]}>
				<cylinderGeometry args={[0.68,0.76,0.36,64]} />
				<meshStandardMaterial color="#59736e" roughness={0.85} />
			</mesh>
			<mesh position={[0,0.77,0]}>
				<cylinderGeometry args={[0.32,0.33,0.69,48]} />
				<meshPhysicalMaterial color="#e56a24" roughness={0.56} emissive="#481603" emissiveIntensity={0.34} />
			</mesh>
			<mesh position={[0,0.36,0]}>
				<latheGeometry args={[bottle,48]} />
				<meshPhysicalMaterial color="#e4fff3" transmission={0.96} thickness={0.2} ior={1.45} roughness={0.08} />
			</mesh>
			<mesh position={[0,1.47,0]} rotation={[0.08,time*0.3,0]}>
				<cylinderGeometry args={[0.19,0.19,0.16,24]} />
				<meshPhysicalMaterial color="#cfac62" metalness={1} roughness={0.21} clearcoat={0.65} />
			</mesh>
		</Canvas>
	);
}
```

## Outdoor golden hour

Dolly toward the cabin and lower the camera during the approach. Keep trees out of the camera path. Use vertex colors to grade the ground from a dry clearing into grass. Keep the sun low for long shadows, and fit the shadow camera to include the trees and the ground their shadows reach. Use one sun direction for the sky shader, HDR environment map, and key light.

```tsx
import { Canvas } from "@react-three/fiber";
import { BackSide, EquirectangularReflectionMapping, FloatType, RGBAFormat } from "three";

export default function Graphic({ time }) {
	const sun = [-0.50, 0.16, -0.851];
	const relief = 1;
	const ground = (x, z) => relief * Math.min(1, Math.max(0, (Math.hypot(x, z) - 2) / 3)) *
		(0.52 * Math.sin(x * 0.64) * Math.cos(z * 0.52) + 0.23 * Math.cos(z * 0.8));
	const terrain = Float32Array.from({ length: 32 * 32 * 18 }, (_, i) => {
		const cell = Math.floor(i / 18);
		const corner = Math.floor(i / 3) % 6;
		const x = (cell % 32 + [0,0,1,1,0,1][corner] - 16) * 2;
		const z = (Math.floor(cell / 32) + [0,1,0,0,1,1][corner] - 16) * 2;
		return [x, ground(x, z), z][i % 3];
	});
	const terrainTint = Float32Array.from({ length: terrain.length }, (_, i) => {
		const p = i - i % 3, c = i % 3;
		const x = terrain[p], z = terrain[p + 2];
		const grass = Math.min(1, Math.max(0, (Math.hypot(x, z) - 1.8) / 2.8));
		const flecks = 0.9 + 0.1 * Math.sin(1.07 * x + 0.91 * z);
		return flecks * ([0.31,0.19,0.092][c] * (1 - grass) + [0.078,0.205,0.058][c] * grass);
	});
	const terrainNormals = Float32Array.from({ length: terrain.length }, (_, i) => {
		const p = i - i % 3, x = terrain[p], z = terrain[p + 2];
		const dx = (ground(x + 0.1, z) - ground(x - 0.1, z)) / 0.2;
		const dz = (ground(x, z + 0.1) - ground(x, z - 0.1)) / 0.2;
		return [-dx, 1, -dz][i % 3] / Math.hypot(dx, 1, dz);
	});
	const trees = Float32Array.from({ length: 48 * 16 }, (_, i) => {
		const row = Math.floor(Math.floor(i / 16) / 12);
		const col = Math.floor(i / 16) % 12;
		const x = (col % 2 ? 1 : -1) * (2.8 + Math.floor(col / 2) * 1.65);
		const z = -3.4 - row * 4 - 0.6 * Math.sin(col * 13.4);
		const h = 1.7 + 0.85 * (1 + Math.sin(col * 4 + row));
		return [0.38*h,0,0,0, 0,h,0,0, 0,0,0.38*h,0, x,ground(x,z)+h/2,z,1][i % 16];
	});
	const sky = [0.06, 0.18, 0.43];
	const horizon = [0.87, 0.48, 0.22];
	const env = Float32Array.from({ length: 64 * 32 * 4 }, (_, i) => {
		const c = i % 4;
		const u = ((i >> 2) % 64 + 0.5) / 64;
		const v = (Math.floor((i >> 2) / 64) + 0.5) / 32;
		const phi = (u - 0.5) * 2 * Math.PI;
		const theta = (v - 0.5) * Math.PI;
		const facing = Math.cos(theta) * (Math.cos(phi) * sun[0] + Math.sin(phi) * sun[2]) + Math.sin(theta) * sun[1];
		const grad = Math.sqrt(Math.max(0, Math.sin(theta)));
		return c === 3 ? 1 : (v < 0.5 ? [0.13, 0.09, 0.045][c] :
			horizon[c] * (1 - grad) + sky[c] * grad + [1, 0.67, 0.29][c] * (0.7 * Math.max(0, facing)**24 + 12 * Number(facing > 0.998)));
	});
	const vertex = `varying vec3 ray;
		void main(){ray=position;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}`;
	const fragment = `uniform vec3 sun; uniform vec3 zenith; uniform vec3 horizon; varying vec3 ray;
		void main(){
			vec3 dir=normalize(ray);
			float facing=max(0.,dot(dir,normalize(sun)));
			vec3 color=mix(horizon,zenith,sqrt(max(0.,dir.y)));
			color+=vec3(1.,.67,.29)*(.7*pow(facing,24.)+12.*smoothstep(.9978,.9982,facing));
			gl_FragColor=vec4(color,1.);
			#include <tonemapping_fragment>
			#include <colorspace_fragment>
		}`;
	const phase = Math.min(1, Math.max(0, time / 10));
	const shot = phase * phase * (3 - 2 * phase);
	const eye = [3.5 - 2.0 * shot, 2.25 - 0.47 * shot, 6 - 2.65 * shot];
	return (
		<Canvas shadows camera={{ position: eye, lookAt: [0, 1.3, 0], fov: 48, far: 90 }}>
			<color attach="background" args={["#e0b986"]} />
			<fog attach="fog" args={["#e0b986", 9, 28]} />
			<dataTexture attach="environment" args={[env,64,32,RGBAFormat,FloatType]}
				mapping={EquirectangularReflectionMapping} needsUpdate />
			<mesh name="Sky" position={eye}>
				<sphereGeometry args={[55, 48, 24]} />
				<shaderMaterial side={BackSide} fog={false} depthWrite={false} vertexShader={vertex} fragmentShader={fragment}
					uniforms={{ sun: { value: sun }, zenith: { value: sky }, horizon: { value: horizon } }} />
			</mesh>
			<hemisphereLight args={["#bbdfff", "#3f382f", 0.6]} />
			<directionalLight castShadow position={sun.map((n) => n * 18)} color="#ffd29a" intensity={2.4}
				shadow-mapSize={[512,512]} shadow-camera-left={-12} shadow-camera-right={12}
				shadow-camera-top={12} shadow-camera-bottom={-12} shadow-camera-far={45} shadow-normalBias={0.025} />
			<mesh receiveShadow>
				<bufferGeometry>
					<bufferAttribute attach="attributes-position" args={[terrain,3]} />
					<bufferAttribute attach="attributes-normal" args={[terrainNormals,3]} />
					<bufferAttribute attach="attributes-color" args={[terrainTint,3]} />
				</bufferGeometry>
				<meshStandardMaterial vertexColors flatShading roughness={1} />
			</mesh>
			<mesh castShadow position={[0, 0.5, 0]}>
				<boxGeometry args={[1.5, 1, 1.1]} />
				<meshStandardMaterial color="#5a3426" />
			</mesh>
			<mesh castShadow position={[0, 1.32, 0]} rotation={[0, Math.PI / 4, 0]}>
				<coneGeometry args={[1.1, 0.7, 4]} />
				<meshStandardMaterial color="#452729" />
			</mesh>
			<instancedMesh name="Pines" castShadow args={[undefined, undefined, 48]}>
				<instancedBufferAttribute attach="instanceMatrix" args={[trees,16]} />
				<coneGeometry args={[1,1,7]} />
				<meshStandardMaterial color="#253b2e" roughness={1} />
			</instancedMesh>
			<mesh position={[1.45, 0.36, 0.7]}>
				<sphereGeometry args={[0.32,32,24]} />
				<meshStandardMaterial color="#e9e5da" metalness={1} roughness={0.13} />
			</mesh>
		</Canvas>
	);
}
```

## Interior

Keep the camera inside the room, with the wall behind it and the ceiling above it. Leave a single opening for the sun to project the window frame onto the planks. The HDR environment map puts a bright window in the same wall, so the polished globe reflects the opening. Add a warm bounce at the sunlit patch and a lamp that lights the sofa arm. Place a feathered decal just above the floor under each piece of furniture.

```tsx
import { Canvas } from "@react-three/fiber";
import { EquirectangularReflectionMapping, FloatType, LinearFilter, RepeatWrapping, RGBAFormat, SRGBColorSpace } from "three";

export default function Graphic({ time }) {
	const planks = Uint8Array.from({ length: 128 * 128 * 4 }, (_, i) => {
		const c = i % 4, x = (i >> 2) % 128, y = (i >> 2) >> 7;
		const board = y >> 4;
		const seam = y % 16 < 1 || (x + board * 53) % 128 < 2;
		const grain = 8 * Math.sin(y * 2.4 + 0.7 * Math.sin(x * 0.12)) + 15 * Math.sin(board * 7.6);
		return c === 3 ? 255 : seam ? [57,38,25][c] : [161,106,67][c] + grain;
	});
	const decal = Uint8Array.from({ length: 64 * 64 * 4 }, (_, i) => {
		const r = Math.hypot((i >> 2) % 64 - 31.5, ((i >> 2) >> 6) - 31.5) / 31.5;
		return i % 4 === 3 ? 176 * Math.max(0, 1 - r*r)**2 : 0;
	});
	const env = Float32Array.from({ length: 128 * 64 * 4 }, (_, i) => {
		const c = i % 4, p = i >> 2;
		const azimuth = ((p % 128 + 0.5) / 128 - 0.5) * 2 * Math.PI;
		const elevation = ((Math.floor(p / 128) + 0.5) / 64 - 0.5) * Math.PI;
		const rayX = Math.cos(elevation) * Math.cos(azimuth);
		const reach = -3.75 / Math.min(-0.001, rayX);
		const y = 0.91 + reach * Math.sin(elevation);
		const z = 0.58 + reach * Math.cos(elevation) * Math.sin(azimuth);
		const pane = rayX < -0.6 && y > 0.90 && y < 2.54 && z > -0.90 && z < 1.26;
		const frame = Math.abs(z - 0.18) < 0.06 || Math.abs(y - 1.65) < 0.05;
		return c === 3 ? 1 : [0.12,0.087,0.06][c] + (pane && !frame ? [8,7.1,5.4][c] : 0);
	});
	const wall = (name, position, size) => <mesh name={name} position={position} castShadow receiveShadow>
		<boxGeometry args={size} /><meshStandardMaterial color="#c9b295" />
	</mesh>;
	const contact = (name, x, z, w, d) => <mesh name={name} position={[x,0.008,z]} rotation={[-Math.PI/2,0,0]}>
		<planeGeometry args={[w,d]} />
		<meshBasicMaterial transparent depthWrite={false}>
			<dataTexture attach="map" args={[decal,64,64,RGBAFormat]} magFilter={LinearFilter} needsUpdate />
		</meshBasicMaterial>
	</mesh>;
	return (
		<Canvas shadows="percentage" gl={{ toneMappingExposure: 0.95 }}
			camera={{ position: [2.4 - 0.3 * time, 2.15, 4 - 0.07 * time], lookAt: [0, 0.78, -0.85], fov: 47 }}>
			<color attach="background" args={["#d8cab3"]} />
			<dataTexture attach="environment" args={[env,128,64,RGBAFormat,FloatType]}
				mapping={EquirectangularReflectionMapping} needsUpdate />
			<ambientLight intensity={0.55} />
			<directionalLight castShadow position={[-6, 4.5, 0.85]} intensity={2.8} color="#ffd4a4"
				shadow-mapSize={[1024,1024]} shadow-radius={3} shadow-bias={-0.0003}
				shadow-camera-left={-6} shadow-camera-right={6} shadow-camera-top={6} shadow-camera-bottom={-6} />
			<pointLight position={[-1.05,0.38,0.45]} color="#ffb879" intensity={1.5} distance={4} />
			<mesh receiveShadow rotation={[-Math.PI / 2, 0, 0]}>
				<planeGeometry args={[8, 9]} />
				<meshStandardMaterial roughness={0.86} envMapIntensity={0.35}>
					<dataTexture attach="map" args={[planks,128,128,RGBAFormat]} colorSpace={SRGBColorSpace}
						wrapS={RepeatWrapping} wrapT={RepeatWrapping} repeat={[3,2]} magFilter={LinearFilter} needsUpdate />
				</meshStandardMaterial>
			</mesh>
			{wall("Back wall",[0,1.5,-2.45],[6.8,3,0.1])}
			{wall("Wall behind camera",[0,1.5,4.28],[6.8,3,0.12])}
			{wall("Right wall",[3.35,1.5,0.93],[0.12,3,6.8])}
			{wall("Window sill",[-3.35,0.45,0.93],[0.12,0.9,6.8])}
			{wall("Window header",[-3.35,2.77,0.93],[0.12,0.46,6.8])}
			{wall("Far jamb",[-3.35,1.72,-1.65],[0.12,1.64,1.5])}
			{wall("Near jamb",[-3.35,1.72,2.8],[0.12,1.64,3.08])}
			{wall("Vertical mullion",[-3.35,1.72,0.18],[0.13,1.64,0.12])}
			{wall("Horizontal mullion",[-3.35,1.65,0.18],[0.13,0.10,2.16])}
			{wall("Ceiling",[0,3.05,0.93],[6.8,0.1,6.8])}
			{contact("Sofa contact",0,-1.25,3.4,1.7)}
			{contact("Table contact",0.4,0.58,1.75,1.45)}
			<mesh castShadow position={[0, 0.42, -1.25]}>
				<boxGeometry args={[2.6, 0.7, 0.85]} />
				<meshStandardMaterial color="#246d62" />
			</mesh>
			<mesh castShadow position={[0, 0.85, -1.52]}>
				<boxGeometry args={[2.6, 0.55, 0.29]} />
				<meshStandardMaterial color="#246d62" />
			</mesh>
			<mesh castShadow position={[0.4,0.56,0.58]}>
				<cylinderGeometry args={[0.63,0.63,0.09,32]} /><meshStandardMaterial color="#784425" />
			</mesh>
			{[0,1,2].map((i) => <mesh key={i} castShadow position={[0.4 + 0.43 * Math.cos(i * 2.1),0.26,0.58 + 0.43 * Math.sin(i * 2.1)]}>
				<cylinderGeometry args={[0.04,0.03,0.52,8]} /><meshStandardMaterial color="#513521" />
			</mesh>)}
			<mesh name="Polished globe" position={[0.4,0.91,0.58]}>
				<sphereGeometry args={[0.3,32,24]} />
				<meshStandardMaterial color="#e6ddd0" metalness={1} roughness={0.08} />
			</mesh>
			<group name="Floor lamp" position={[1.78,0,-1.43]}>
				<mesh position={[0,0.025,0]}>
					<cylinderGeometry args={[0.16,0.19,0.05,24]} /><meshStandardMaterial color="#47382b" />
				</mesh>
				<mesh position={[0,0.7,0]}>
					<cylinderGeometry args={[0.028,0.028,1.4,12]} /><meshStandardMaterial color="#47382b" />
				</mesh>
				<mesh position={[0,1.48,0]}>
					<cylinderGeometry args={[0.14,0.27,0.32,24,1,true]} />
					<meshStandardMaterial color="#835e3a" emissive="#ff8b32" emissiveIntensity={1.7} />
				</mesh>
				<pointLight position={[0,1.42,0]} color="#ff943e" intensity={2.8} distance={3.6} />
			</group>
		</Canvas>
	);
}
```

## Night city

Crane from street level to above the rooftops. Use one `instancedMesh` for the towers and derive the window grid in world units so a taller tower does not stretch its windows. Place colored point lights next to the neon signs to light the asphalt. Mirror the towers and signs below the translucent pavement. Use the same exponential fog for the windows, signs, and street.

```tsx
import { Canvas } from "@react-three/fiber";
import { Color, DoubleSide } from "three";

export default function Graphic({ time }) {
	const towers = Float32Array.from({ length: 18 * 16 }, (_, i) => {
		const building = i >> 4;
		const height = 3.8 + (building * 7 % 5) * 0.73;
		const x = building % 2 ? 3.2 : -3.2;
		const z = 0.2 - 2.9 * Math.floor(building / 2);
		return [1.8 + 0.3 * (building % 3),0,0,0, 0,height,0,0, 0,0,2.35,0, x,height/2,z,1][i % 16];
	});
	const haze = new Color("#090e21").convertLinearToSRGB();
	const density = 0.073;
	const vertex = `varying vec3 world; varying vec3 face; varying float depth;
		void main(){
			vec4 p = modelMatrix * instanceMatrix * vec4(position,1.);
			world=p.xyz; face=normal;
			vec4 view=viewMatrix*p; depth=-view.z; gl_Position=projectionMatrix*view;
		}`;
	const fragment = `uniform vec3 haze; uniform float density; varying vec3 world; varying vec3 face; varying float depth;
		float hash(vec2 p){ return fract(sin(dot(p,vec2(72.61,19.43)))*21943.7); }
		void main(){
			vec2 grid=vec2(abs(face.x)>.5 ? world.z : world.x,abs(world.y))/vec2(.49,.56);
			vec2 cell=floor(grid), uv=fract(grid);
			float pane=step(.19,uv.x)*step(uv.x,.79)*step(.23,uv.y)*step(uv.y,.73);
			float lit=abs(face.y)<.5 ? step(.34,hash(cell)) : 0.;
			vec3 tint=mix(vec3(1.,.48,.15),vec3(.14,.53,1.),step(.57,hash(cell+19.)));
			vec3 color=vec3(.014,.020,.034)+pane*lit*tint*.94;
			gl_FragColor=vec4(color,1.);
			#include <tonemapping_fragment>
			#include <colorspace_fragment>
			float fog=1.-exp(-density*density*depth*depth);
			gl_FragColor.rgb=mix(gl_FragColor.rgb,haze,fog);
		}`;
	const signs = [
		[-1.99,1.65,0.18,"#ff2192"],
		[1.78,2.05,-2.74,"#28dfff"],
		[-1.95,1.85,-5.70,"#ff9a29"],
	];
	const city = (mirror) => <group name={mirror ? "Reflection" : "Towers"} scale={[1,mirror ? -1 : 1,1]}>
		<instancedMesh args={[undefined,undefined,18]}>
			<instancedBufferAttribute attach="instanceMatrix" args={[towers,16]} />
			<boxGeometry />
			<shaderMaterial vertexShader={vertex} fragmentShader={fragment} side={DoubleSide}
				uniforms={{ haze: { value: haze }, density: { value: density } }} />
		</instancedMesh>
		{signs.map(([x,y,z,color]) => <mesh key={z} position={[x,y,z]}>
			<boxGeometry args={[0.14,0.94,0.52]} />
			<meshBasicMaterial color={color} toneMapped={false} />
		</mesh>)}
	</group>;
	const phase = Math.min(1, Math.max(0, time / 8));
	const shot = phase * phase * (3 - 2 * phase);
	return (
		<Canvas camera={{ position: [0.32 * (1 - shot), 2.1 + 5.45 * shot, 5 - 4.2 * shot],
			lookAt: [0, 1.25 + 2.35 * shot, -15], fov: 52 }}>
			<color attach="background" args={["#090e21"]} />
			<fogExp2 attach="fog" args={["#090e21", density]} />
			{signs.map(([x,y,z,color]) => <pointLight key={z} position={[x * 0.74,y * 0.55,z]}
				color={color} intensity={9} distance={6} />)}
			{city(false)}
			{city(true)}
			<mesh rotation={[-Math.PI / 2, 0, 0]} position={[0, 0, -10]}>
				<planeGeometry args={[11, 38]} />
				<meshStandardMaterial color="#141927" roughness={0.31} transparent opacity={0.74} />
			</mesh>
			<ambientLight intensity={0.7} />
		</Canvas>
	);
}
```

## Space

Keep the near plane inside the camera distance and set the far plane beyond the stars. Compute the stars from their indices so their locations do not change between frames.
Shade the surface with a fixed sun direction. The camera moves from the dark side toward the light. Use an enlarged, back-face shell for the atmosphere so the surface remains visible.

```tsx
import { Canvas } from "@react-three/fiber";
import { AdditiveBlending, BackSide } from "three";

export default function Graphic({ time }) {
	const hash = (n) => {
		const v = Math.sin(n * 23.179) * 43587.22;
		return v - Math.floor(v);
	};
	const stars = Float32Array.from({ length: 300 * 3 }, (_, i) => (hash(i + 1) - 0.5) * 60);
	const angle = -0.85 + 0.32 * time;
	const radius = 6.2 - 0.20 * time;
	const moonAngle = 1.15 - 0.17 * time;
	const vertex = `
		varying vec3 surface;
		varying vec3 worldNormal;
		varying vec3 viewNormal;
		varying vec3 viewRay;
		void main(){
			surface=normalize(position);
			worldNormal=normalize(mat3(modelMatrix)*normal);
			vec4 view=modelViewMatrix*vec4(position,1.);
			viewNormal=normalize(normalMatrix*normal);
			viewRay=-view.xyz;
			gl_Position=projectionMatrix*view;
		}`;
	const surface = `
		varying vec3 surface;
		varying vec3 worldNormal;
		float hash3(vec3 p){return fract(sin(dot(p,vec3(41.1,73.7,127.9)))*43758.5453);}
		float noise3(vec3 p){
			vec3 i=floor(p), f=fract(p);
			f=f*f*(3.-2.*f);
			return mix(
				mix(mix(hash3(i),hash3(i+vec3(1.,0.,0.)),f.x),
				    mix(hash3(i+vec3(0.,1.,0.)),hash3(i+vec3(1.,1.,0.)),f.x),f.y),
				mix(mix(hash3(i+vec3(0.,0.,1.)),hash3(i+vec3(1.,0.,1.)),f.x),
				    mix(hash3(i+vec3(0.,1.,1.)),hash3(i+vec3(1.,1.,1.)),f.x),f.y),f.z);
		}
		float fbm(vec3 p){return 0.57*noise3(p)+0.29*noise3(2.1*p)+0.14*noise3(4.3*p);}
		void main(){
			vec3 p=normalize(surface);
			float land=smoothstep(0.45,0.54,fbm(p*5.));
			float clouds=smoothstep(0.59,0.72,fbm(p*11.+8.));
			float ice=smoothstep(0.76,0.94,abs(p.y)+0.07*land);
			float day=smoothstep(-0.28,0.72,dot(normalize(worldNormal),normalize(vec3(1.,0.18,0.34))));
			float cities=step(0.73,noise3(p*73.))*land*(1.-day)*(1.-ice);
			vec3 color=mix(vec3(0.015,0.06,0.22), vec3(0.13,0.30,0.08),land);
			color=mix(color,vec3(0.67,0.8,1.),ice);
			color=mix(color,vec3(0.65,0.72,0.8),clouds*0.66);
			gl_FragColor=vec4(color*(0.12+1.2*day)+cities*vec3(0.9,0.40,0.08),1.);
			#include <tonemapping_fragment>
			#include <colorspace_fragment>
		}`;
	const atmosphere = `
		varying vec3 viewNormal;
		varying vec3 viewRay;
		void main(){
			float rim=pow(1.-abs(dot(normalize(viewNormal),normalize(viewRay))),3.);
			gl_FragColor=vec4(0.11,0.45,1.,0.6*rim);
			#include <colorspace_fragment>
		}`;
	return (
		<Canvas camera={{ position: [radius*Math.sin(angle),1.2,radius*Math.cos(angle)], near:0.2, far:80, lookAt:[0,0,0], fov:43 }}>
			<color attach="background" args={["#070b17"]} />
			<points>
				<bufferGeometry>
					<bufferAttribute attach="attributes-position" args={[stars, 3]} />
				</bufferGeometry>
				<pointsMaterial size={0.066} color="#dfebff" />
			</points>
			<group rotation={[0.24,time*0.18,-0.2]}>
				<mesh>
					<sphereGeometry args={[1.25,64,48]} />
					<shaderMaterial vertexShader={vertex} fragmentShader={surface} />
				</mesh>
				<mesh name="Atmosphere">
					<sphereGeometry args={[1.35,64,48]} />
					<shaderMaterial vertexShader={vertex} fragmentShader={atmosphere}
						side={BackSide} blending={AdditiveBlending} transparent depthWrite={false} />
				</mesh>
			</group>
			<mesh name="Moon" position={[2.25*Math.sin(moonAngle),0.52,-2.25*Math.cos(moonAngle)]}>
				<sphereGeometry args={[0.22,24,16]} />
				<meshBasicMaterial color="#938a7d" toneMapped={false} />
			</mesh>
		</Canvas>
	);
}
```
