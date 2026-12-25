# Animate a 3D camera

Use `Canvas` for geometry, lighting, and a camera that moves around a subject. Draw text and project media in HTML above or below the canvas.

Save the scene as `orbit.tsx`. The camera moves around a stationary object. The transparent background leaves room for footage beneath the item.

```tsx orbit.tsx
import { Canvas } from "@react-three/fiber";

export default function Graphic({ time, width, height }) {
	const u = Math.min(1, Math.max(0, time / 4));
	const angle = -0.7 + 1.4 * u * u * (3 - 2 * u);
	return (
		<div style={{ width, height }}>
			<Canvas camera={{ position: [4 * Math.sin(angle), 1.8, 4 * Math.cos(angle)], fov: 38, lookAt: [0, 0.4, 0] }}>
				<ambientLight intensity={0.35} />
				<directionalLight position={[2, 4, 3]} intensity={2} />
				<mesh position={[0, 0.4, 0]} rotation={[0.25, 0.55, 0.1]}>
					<icosahedronGeometry args={[0.8, 1]} />
					<meshStandardMaterial color="#4ac8ae" roughness={0.42} />
				</mesh>
			</Canvas>
		</div>
	);
}
```

## Check and place the scene

Check the scene on its own. Look for a stationary subject and a changing view. If objects vanish at the edge of the scene, widen `fov` or move the camera farther back.

```sh
plastic code check orbit.tsx --duration 4 --width 320 --height 180 --out orbit-frames --sheet orbit.png
plastic graphic ./demo.plastic orbit.tsx --at 0.5 --duration 2
plastic look ./demo.plastic --at 0.25,0.5,1.5,2.25,2.75 --width 320 --out orbit-in-edit
```

Compare frames before, during, and after the graphic. The footage must remain visible around the 3D object.

Use Three.js when the editor needs to change a shape, material, or camera move. Use recorded footage for organic motion that does not need those controls. You can place the 3D scene over either kind of footage.

Plastic applies camera props on each frame. Use `lookAt` to point the camera at a position. Without `lookAt` or `rotation`, the camera faces the origin. Put all motion in props derived from `time`. Plastic owns `frameloop` and `dpr`; do not set them or use `useFrame`.

If many meshes share geometry and material, use an `instancedMesh` with a column-major matrix per instance. Make each data array inside the graphic. Use `dataTexture` with a typed array for procedural textures. Use `TypedArray.from` to build a fresh array for each frame. Set `frustumCulled={false}` on it: Three.js measures only the base mesh, so all instances vanish when the origin leaves the picture.

Start with a [scene template](3d-scene-templates.md) if the shot needs a full set or a lighting rig.

## Light

The [studio product example](3d-scene-templates.md#studio-product) gives glass and metal an environment map to reflect. Its spot light uses `penumbra` for a soft edge to the light cone; a rim light behind the subject separates it from the background. Use a directional key for sun, a hemisphere fill outdoors, or weak ambient fill indoors.

The [interior template](3d-scene-templates.md#interior) puts a bright window in the HDR environment map so glossy objects reflect the opening. Close the room with shadow-casting walls and a ceiling, including the wall behind the camera. Leave only the window open to the directional light. The environment map controls the reflection; the room geometry blocks direct light.

Set `castShadow` on the light and blockers, and `receiveShadow` on the floor. Fit the directional shadow camera (`shadow-camera-left/right/top/bottom/far`) to the set: objects outside it cannot cast shadows. With `shadows="percentage"`, raise `shadow-radius` for a softer edge. Use `shadow-bias` or `shadow-normalBias` to counter self-shadowing, and keep the shadow map as tight as the shot allows. A soft contact decal can ground an object even when the shadow map cannot resolve its feet. A weak warm point light just above the bright patch fakes bounce; both are shown in the interior template.

Set `gl={{ toneMappingExposure }}` to adjust exposure without readjusting the lights. Use the outdoor template for distance fog. Match linear `fog` (near and far) or `fogExp2` (density) to the horizon rather than stacking translucent planes.

This lighting example has two blockers. The second sits past the default shadow camera boundary but inside the fitted one. The key's shadow edge widens with `shadow-radius`; the floor away from the edge stays lit.

```tsx light.tsx
import { Canvas } from "@react-three/fiber";

export default function Graphic({ time }) {
	return <Canvas orthographic shadows="percentage" gl={{ toneMappingExposure: 1 }}
		camera={{ position: [3.5 + 0.08*time, 12, 0.05], lookAt: [3.5 + 0.08*time, 0, 0], zoom: 18 }}>
		<color attach="background" args={["#3b3c44"]} />
		<ambientLight intensity={0.48} />
		<directionalLight castShadow position={[0,6,-4]} intensity={2.8} shadow-mapSize={[128,128]}
			shadow-camera-left={-10} shadow-camera-right={10} shadow-camera-top={10} shadow-camera-bottom={-10}
			shadow-camera-far={22} shadow-bias={-0.0003} shadow-radius={5} />
		<mesh rotation={[-Math.PI / 2,0,0]} receiveShadow>
			<planeGeometry args={[30,30]} /><meshStandardMaterial color="#9b9b9b" roughness={1} />
		</mesh>
		{[0,7].map(x => <mesh key={x} position={[x,1.15,0]} castShadow>
			<boxGeometry args={[1.65,2.3,1.65]} /><meshStandardMaterial color="#5356ae" />
		</mesh>)}
	</Canvas>;
}
```

## Materials

Use `meshStandardMaterial` for rough or polished surfaces. Its `roughness` spreads highlights, `metalness` favors reflection over diffuse light, and `flatShading` exposes the faces of low-poly geometry. Use `meshPhysicalMaterial` for transmission, thickness, and clearcoat. `ior` and `thickness` change the way glass bends light behind it. Clearcoat adds a separate glossy highlight over the base; `sheen` adds a soft grazing highlight for fabric.

Keep the liquid inside a transmissive vessel opaque. Transmissive surfaces are not drawn in the scene buffer that the outer glass samples. Add `emissive` and tune `emissiveIntensity` for a surface that stays visible in shadow. For saturated neon, use `meshBasicMaterial` with `toneMapped={false}`. If the reflection overwhelms a glossy floor, give it a material `envMap` and lower `envMapIntensity`. A material that inherits the scene map instead uses the scene's environment intensity.

The top row compares roughness, metal, and lacquer; the bottom compares sheen, faceted faces, and neon. Reduce a single control at a time when comparing frames. Use the studio template for nested glass and liquid.

```tsx materials.tsx
import { Canvas } from "@react-three/fiber";
import { EquirectangularReflectionMapping, FloatType, RGBAFormat } from "three";

export default function Graphic({ time }) {
	const env = Float32Array.from({ length:64*32*4 }, (_, i) => {
		const x = (i >> 2) % 64, y = (i >> 2) >> 6;
		return i % 4 === 3 ? 1 : (x > 13 && x < 24 && y > 13 && y < 25 ? 5 : 0.025);
	});
	return <Canvas gl={{ toneMappingExposure: 0.75 }}
		camera={{ position:[0,0,6], fov:35 }}>
		<color attach="background" args={["#171923"]} />
		<dataTexture attach="environment" args={[env,64,32,RGBAFormat,FloatType]}
			mapping={EquirectangularReflectionMapping} needsUpdate />
		<directionalLight position={[1,2,3]} intensity={2.5} />
		<mesh position={[-2.05,0.9,0]}><sphereGeometry args={[0.67,40,32]} />
			<meshStandardMaterial color="#18679d" roughness={0.13} />
		</mesh>
		<mesh position={[0,0.9,0]}><sphereGeometry args={[0.67,40,32]} />
			<meshStandardMaterial color="#dcb950" roughness={0.26} metalness={1} envMapIntensity={1}>
				<dataTexture attach="envMap" args={[env,64,32,RGBAFormat,FloatType]}
					mapping={EquirectangularReflectionMapping} needsUpdate />
			</meshStandardMaterial>
		</mesh>
		<mesh position={[2.05,0.9,0]}><sphereGeometry args={[0.67,40,32]} />
			<meshPhysicalMaterial color="#512451" roughness={0.68} clearcoat={1} clearcoatRoughness={0.12} />
		</mesh>
		<mesh position={[-2.05,-0.9,0]}><sphereGeometry args={[0.67,40,32]} />
			<meshPhysicalMaterial color="#332225" roughness={0.86} sheen={1} sheenColor="#f58170" sheenRoughness={0.69} />
		</mesh>
		<mesh position={[0,-0.9,0]} rotation={[0.2,0.26+0.15*time,0]}><icosahedronGeometry args={[0.67,1]} />
			<meshStandardMaterial color="#56a772" roughness={0.78} flatShading />
		</mesh>
		<mesh position={[2.05,-0.9,0]}><sphereGeometry args={[0.67,40,32]} />
			<meshBasicMaterial color="#ff167d" toneMapped={false} />
		</mesh>
	</Canvas>;
}
```

## Shaders

Use `shaderMaterial` with a vertex shader, a fragment shader, and frame-time uniforms. Include `#include <tonemapping_fragment>` and `#include <colorspace_fragment>` when writing the final color so it agrees with lit materials.

- The outdoor sky uses a `BackSide` sphere, a horizon-to-zenith gradient, and a sun disc and glow. Share the direction with the key light and environment map.
- The night city uses `instanceMatrix` in the vertex shader, then derives window size from world position. The planar reflection repeats the city with `scale={[1,-1,1]}` behind the translucent street.
- The space template uses layered noise (fBm) for continents and clouds, and an additive Fresnel rim on a larger, back-facing sphere to draw atmosphere without covering the planet.

## Test instances, textures, and a shader

The red squares share one plane geometry and one material. Each matrix places one instance. The two-color texture uses RGBA bytes. Nearest-neighbor filtering preserves the edge between the colors.

The lower square uses a fragment shader. Its blue channel changes with time. Drive the uniform with the frame time so that a seek reaches the same color as playback.

```tsx detail.tsx
import { Canvas } from "@react-three/fiber";
import { NearestFilter, RGBAFormat } from "three";

export default function Graphic({ time, width, height }) {
	const matrices = Float32Array.from([
		1,0,0,0, 0,1,0,0, 0,0,1,0, -2.1,0.8,0,1,
		1,0,0,0, 0,1,0,0, 0,0,1,0, -0.9,0.8,0,1,
	]);
	const pixels = Uint8Array.from([0,255,0,255, 0,0,255,255]);
	const vertex = "void main(){gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.0);}";
	const fragment = "uniform float blue; void main(){gl_FragColor=vec4(0.0,0.0,blue,1.0);}";
	return <div style={{ width, height }}>
		<Canvas camera={{ position: [0, 0, 5], fov: 40 }}>
			<instancedMesh args={[undefined, undefined, 2]}>
				<instancedBufferAttribute attach="instanceMatrix" args={[matrices, 16]} />
				<planeGeometry args={[0.7, 0.7]} />
				<meshBasicMaterial color="#ff0000" toneMapped={false} />
			</instancedMesh>
			<mesh position={[1.65, 0.8, 0]}>
				<planeGeometry args={[1.4, 0.7]} />
				<meshBasicMaterial toneMapped={false}>
					<dataTexture attach="map" args={[pixels, 2, 1, RGBAFormat]}
						minFilter={NearestFilter} magFilter={NearestFilter} needsUpdate />
				</meshBasicMaterial>
			</mesh>
			<mesh position={[0, -0.8, 0]}>
				<planeGeometry args={[0.9, 0.9]} />
				<shaderMaterial vertexShader={vertex} fragmentShader={fragment}
					uniforms={{ blue: { value: 0.2 + 0.7 * time / 2 } }} />
			</mesh>
		</Canvas>
	</div>;
}
```

```sh
plastic code check detail.tsx --duration 2 --frames 6 --width 320 --height 180 --out detail-frames
```

Check that both red instances are visible. Check that the texture keeps its two colors and the lower square changes from dark to bright blue.

## Combine custom geometry, instances, and color

Use `latheGeometry` to revolve a profile into a vessel. Use `extrudeGeometry` to give a flat outline depth. Use `bufferGeometry` for a mesh defined by vertex data. For a joint, place a child mesh inside a group and set the group's origin at the pivot.

Save the example as `blocks.tsx`. The upper row shows each geometry and two instances of the same rectangle. The second instance turns 90 degrees, scales up, and uses a different tint.

```tsx blocks.tsx
import { Canvas } from "@react-three/fiber";
import { Color, NearestFilter, RepeatWrapping, RGBAFormat, Shape, SRGBColorSpace, Vector2 } from "three";

export default function Graphic({ time, width, height }) {
	const profile = [[0,-12],[10,-12],[12,-6],[7,8],[10,12],[0,12]].map(([r,y]) => new Vector2(r,y));
	const outline = new Shape([[-14,-12],[14,-12],[0,12]].map(([x,y]) => new Vector2(x,y)));
	const positions = Float32Array.from([-14,-12,0, 14,-12,0, 0,12,0]);
	const matrices = Float32Array.from([
		1,0,0,0, 0,1,0,0, 0,0,1,0, 65,42,0,1,
		0,2,0,0, -2,0,0,0, 0,0,2,0, 115,42,0,1,
	]);
	const colors = Float32Array.from([1,0,0, 0,1,0]);
	const pixels = Uint8Array.from([128,32,0,255, 0,128,0,255]);
	const vertex = "void main(){gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}";
	const fragment = `uniform vec3 tint;
void main(){
	gl_FragColor=vec4(tint,1.);
	#include <tonemapping_fragment>
	#include <colorspace_fragment>
}`;
	return <div style={{ width, height }}>
		<Canvas orthographic camera={{ position:[0,0,500], far:1000 }}>
			<color attach="background" args={["#000000"]} />
			<mesh position={[-125,42,0]}>
				<latheGeometry args={[profile,32]} />
				<meshBasicMaterial color="#ffff00" toneMapped={false} />
			</mesh>
			<mesh position={[-81,42,0]} rotation={[0,0.45,0]}>
				<extrudeGeometry args={[outline,{depth:8,bevelEnabled:false}]} />
				<meshBasicMaterial color="#00ffff" toneMapped={false} />
			</mesh>
			<mesh position={[-38,42,0]}>
				<bufferGeometry><bufferAttribute attach="attributes-position" args={[positions,3]} /></bufferGeometry>
				<meshBasicMaterial color="#ff00ff" toneMapped={false} />
			</mesh>
			<group position={[10,42,0]} rotation={[0,0,Math.min(time,1)*Math.PI/2]}>
				<mesh position={[14,0,0]}>
					<boxGeometry args={[28,5,5]} />
					<meshBasicMaterial color="#ffffff" toneMapped={false} />
				</mesh>
			</group>
			<instancedMesh args={[undefined,undefined,2]}>
				<instancedBufferAttribute attach="instanceMatrix" args={[matrices,16]} />
				<instancedBufferAttribute attach="instanceColor" args={[colors,3]} />
				<planeGeometry args={[20,8]} />
				<meshBasicMaterial toneMapped={false} />
			</instancedMesh>
			<mesh position={[-85,-36,0]}>
				<planeGeometry args={[96,24]} />
				<meshBasicMaterial toneMapped={false}>
					<dataTexture attach="map" args={[pixels,2,1,RGBAFormat]} colorSpace={SRGBColorSpace}
						wrapS={RepeatWrapping} repeat={[2,1]} minFilter={NearestFilter} magFilter={NearestFilter} needsUpdate />
				</meshBasicMaterial>
			</mesh>
			<mesh position={[70,-36,0]}>
				<planeGeometry args={[24,24]} />
				<shaderMaterial vertexShader={vertex} fragmentShader={fragment}
					uniforms={{ tint:{value:new Color(0.1,0.2,0.35+0.1*time)} }} />
			</mesh>
			<mesh position={[108,-36,0]}>
				<planeGeometry args={[24,24]} />
				<meshBasicMaterial color={new Color(0.1,0.2,0.35+0.1*time)} />
			</mesh>
		</Canvas>
	</div>;
}
```

The lower row repeats two sRGB texels across the plane. `RepeatWrapping` allows tiled sampling. `repeat` sets how often the texture tiles. Use nearest-neighbor filtering to see the texel boundaries.

The two swatches use the same animated color. End a custom fragment shader with the tone-mapping and color-space chunks so it matches a material that uses the renderer's color transforms.

```sh
plastic code check blocks.tsx --duration 2 --frames 6 --width 320 --height 180 --out blocks-frames
```

Check the three silhouettes and the two instance colors. The child bar must swing around its fixed pivot. The four texture bands must repeat in order. The swatches must match at the start and end.
