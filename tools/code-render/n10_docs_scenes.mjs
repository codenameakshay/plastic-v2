import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { PerspectiveCamera, Vector3 } from "three";
import { sceneTemplate } from "./scene-templates.mjs";
import { changed, count, edit, full, height, luma, more, renderer, width } from "./n10_docs_scene_support.mjs";

const brighter = (a, b) => luma(a) - luma(b) > 18;
const warmLift = (a, b) => a[0] - b[0] > 12 && a[0] - b[0] > a[2] - b[2] + 8;
const subject = name => process.env.N10_DOCS_MUTANT_SCENE
  ? readFile(process.env.N10_DOCS_MUTANT_SCENE, "utf8")
  : sceneTemplate(name);

test("interior enclosure and lamp", { timeout: 260_000 }, async t => {
  const source = await subject("interior");
  await renderer(t, async (draw, drawTemplate) => {
    const [base] = await drawTemplate(source);
    const [unlitShade] = await draw(source.replace('emissiveIntensity={1.7}', 'emissiveIntensity={0}'));
    const [noLampLight] = await draw(source.replace('color="#ff943e" intensity={2.8}', 'color="#ff943e" intensity={0}'));
    more(count(base, unlitShade, full, (a, b) => a[0] - b[0] > 60), 50, "visible lit lamp shade");
    more(count(base, noLampLight, [190, 74, 223, 115], warmLift), 20, "lamp throws warm light onto the sofa arm");
    assert.equal(changed(base, noLampLight, [0, 0, 32, 45], 8), 0, "lamp pool stays local");

    const floorEdge = edit(edit(source,
      "position: [2.4 - 0.3 * time, 2.15, 4 - 0.07 * time], lookAt: [0, 0.78, -0.85], fov: 47",
      "position: [0,0.35,4.11], lookAt: [0,0,4.109], fov: 16"), 'args={["#d8cab3"]}', 'args={["#ff00ff"]}');
    const [edge] = await draw(floorEdge);
    assert.equal(count(edge, edge, full, ([r,g,b]) => r > 240 && g < 15 && b > 240), 0,
      "floor meets the wall behind the camera without exposing the background");

    const surfaces = ["Right wall", "Wall behind camera", "Ceiling"];
    const probe = edit(edit(edit(edit(source, "function Graphic({ time }) {",
      `function Graphic({ time: sample }) {
        const time = 0;
        const wallToOpen = ${JSON.stringify(surfaces)}[Math.floor(sample / 3)];
        const sun = [[7,2.4,0],[0,2.8,8],[0,7,0]][Math.floor(sample / 3)];`),
      "position={[-6, 4.5, 0.85]}", "position={sun}"),
      "intensity={2.8} color=", "intensity={sample % 3 === 2 ? 0 : 2.8} color="),
      "position={position} castShadow receiveShadow",
      "position={position} castShadow={sample % 3 !== 1 || name !== wallToOpen} receiveShadow");
    const frames = await draw(probe, ...Array.from({length: 9}, (_, i) => i));
    for (const [i, name] of surfaces.entries()) {
      // Keep the surface visible. Make only its shadow transparent.
      const [closed, open, unlit] = frames.slice(i * 3, i * 3 + 3);
      const floor = [70, 127, 250, 179];
      const blocked = count(open, closed, floor, brighter);
      const leak = count(closed, unlit, floor, brighter);
      t.diagnostic(`${name}: ${blocked} blocked, ${leak} lit`);
      more(blocked, 500, `${name} blocks direct light from outside`);
      assert(leak < blocked / 8, `${name} does not leave a sunlit floor leak`);
    }
  });
});

test("interior window environment", { timeout: 100_000 }, async t => {
  const source = await subject("interior");
  await renderer(t, async draw => {
    const [room] = await draw(source);
    const [darkWindow] = await draw(source.replace("[8,7.1,5.4][c]", "0"));
    const globe = [100, 60, 240, 145];
    more(count(room, darkWindow, globe, (a, b) => luma(a) - luma(b) > 80), 12, "bright window reflected in the globe");
    assert(count(room, darkWindow, [80, 147, 250, 179], (a, b) => luma(a) - luma(b) > 80) < 12,
      "the diffuse floor does not get a second window highlight");
  });
});

const facadeCamera = "position: [0.32 * (1 - shot), 2.1 + 5.45 * shot, 5 - 4.2 * shot],\n\t\t\tlookAt: [0, 1.25 + 2.35 * shot, -15], fov: 52";

test("city signs, lights, fog and rooftop crane", { timeout: 170_000 }, async t => {
  const source = await subject("night-city");
  await renderer(t, async (draw, drawTemplate) => {
    const [street] = await drawTemplate(source, 0, 4, 8);
    const [noSign] = await draw(source.replace('toneMapped={false}', 'toneMapped={false} visible={false}'));
    const [noLight] = await draw(source.replace("intensity={9}", "intensity={0}"));
    for (const [label, select] of [
      ["pink", (a, b) => a[0] - b[0] > 35 && a[2] - b[2] > 18 && a[1] < a[2]],
      ["cyan", (a, b) => a[1] - b[1] > 30 && a[2] - b[2] > 40 && a[2] - a[0] > 45],
    ]) {
      more(count(street, noSign, [0, 0, 320, 104], select), 10, `${label} neon sign geometry`);
      more(count(street, noLight, [31, 104, 295, 179], select), 15, `${label} light falls on the wet pavement`);
    }
    // Mark only the existing roof faces. The camera must cross above them.
    const markedSource = edit(source, "{city(true)}", "");
    const marked = edit(markedSource, "#include <colorspace_fragment>",
      "#include <colorspace_fragment>\nif(face.y>.5){ gl_FragColor=vec4(0.,1.,0.,1.); return; }");
    const [below, above] = await draw(marked, 0, 8);
    const roof = ([r,g,b]) => g === 255 && r === 0 && b === 0;
    const skyline = [0, 0, 320, 108];
    assert.equal(count(below, below, skyline, roof), 0, "street eye cannot see real rooftop faces");
    more(count(above, above, skyline, roof), 170, "crane reaches above real rooftop faces");

    // Fixed view of the same lit facade at two distances. Exponential fog blends in output RGB.
    const fogProbe = edit(edit(edit(source, facadeCamera,
      "position: [-3.2, 2, time], lookAt: [-3.2, 2, 0], fov: 35"),
      "vec3 color=vec3(.014,.020,.034)+pane*lit*tint*.94;", "vec3 color=vec3(0.55);"),
      "{city(true)}", "");
    const clearProbe = edit(fogProbe, "const density = 0.073;", "const density = 0;");
    const [clear] = await draw(clearProbe, 7);
    const center = frame => rgb(frame, 160, 90);
    const [near, far] = await draw(fogProbe, 7, 16);
    for (const [distance, frame] of [[7, near], [16, far]]) {
      const fog = 1 - Math.exp(-((0.073 * (distance - 1.375)) ** 2));
      center(frame).forEach((channel, i) => {
        const expected = center(clear)[i] * (1 - fog) + [9,14,33][i] * fog;
        assert(Math.abs(channel - expected) < 5, `facade output follows exponential fog at ${distance}m: got ${channel}, expected ${expected}`);
      });
    }
    const [clearStreet] = await draw(source.replace('<fogExp2 attach="fog" args={["#090e21", density]} />', ""));
    more(changed(street, clearStreet, [5, 102, 315, 179], 6), 120, "the street also receives scene fog");
  });
});

function rgb(frame, x, y) {
  const i = 3 * (x + width * y);
  return Array.from(frame.subarray(i, i + 3));
}

function screen(camera, point) {
  const v = new Vector3(...point).project(camera);
  return [Math.round(width * (v.x + 1) / 2), Math.round(height * (1 - v.y) / 2)];
}

function projection(eye, aim, fov) {
  const camera = new PerspectiveCamera(fov, width / height);
  camera.position.set(...eye);
  camera.lookAt(...aim);
  camera.updateMatrixWorld();
  return camera;
}

test("window pitch survives tower scaling", { timeout: 90_000 }, async t => {
  const source = await subject("night-city");
  let probe = edit(source, facadeCamera, "position: [0, 2, 11], lookAt: [0, 2, 0], fov: 47");
  probe = edit(probe, "return [1.8 + 0.3 * (building % 3),0,0,0, 0,height,0,0, 0,0,2.35,0, x,height/2,z,1][i % 16];",
    "return (building ? [3.99,0,0,0,0,5.72,0,0,0,0,1,0,2.4,2.86,0,1] : [2.69,0,0,0,0,2.69,0,0,0,0,1,0,-2.4,1.345,0,1])[i % 16];");
  probe = edit(probe, "undefined,undefined,18", "undefined,undefined,2");
  probe = edit(probe, "step(.34,hash(cell))", "1.");
  probe = edit(probe, "const density = 0.073;", "const density = 0;");
  await renderer(t, async draw => {
    const [frame] = await draw(probe);
    const camera = projection([0,2,11], [0,2,0], 47);
    for (const y of [0.83, 1.40, 1.95, 2.52]) {
      const widths = [-2.205, 2.205].map(x => {
        const [column, row] = screen(camera, [x, y, 0.5]);
        const lit = (dx, dy) => luma(rgb(frame, column + dx, row + dy)) > 95;
        assert(lit(0,0) && lit(0,1) && lit(0,-1), `both towers have a pane at world height ${y} (x=${x}, pixel=${rgb(frame,column,row)})`);
        assert(!lit(0,-5) && !lit(0,5), `both towers have the same vertical pane height at ${y}`);
        const edge = direction => {
          for (let step = 1; step <= 9; ++step) if (!lit(direction * step, 0)) return step;
          return 10;
        };
        return edge(-1) + edge(1) - 1;
      });
      assert(widths.every(w => w >= 4 && w <= 8) && Math.abs(widths[0] - widths[1]) <= 1,
        `both towers have the same horizontal pane width at ${y}: ${widths} px`);
    }
  });
});

const goldenCamera = "position: eye, lookAt: [0, 1.3, 0], fov: 48, far: 90";
const goldenEye = "const eye = [3.5 - 2.0 * shot, 2.25 - 0.47 * shot, 6 - 2.65 * shot];";
const goldenKey = "position={sun.map((n) => n * 18)}";

function marker(color, at, radius) {
  return `<mesh position={${JSON.stringify(at)}}><sphereGeometry args={[${radius},24,16]} />
    <meshBasicMaterial color="${color}" fog={false} toneMapped={false} /></mesh>`;
}

function bounds(frame, matches) {
  const result = { minX: width, minY: height, maxX: -1, maxY: -1 };
  for (let y = 0; y < height; ++y) for (let x = 0; x < width; ++x) {
    if (!matches(rgb(frame, x, y))) continue;
    result.minX = Math.min(x, result.minX);
    result.minY = Math.min(y, result.minY);
    result.maxX = Math.max(x, result.maxX);
    result.maxY = Math.max(y, result.maxY);
  }
  assert(result.maxX >= 0, "the marker is in frame");
  return result;
}

test("golden hour terrain, inward and downward dolly, and long shadows", { timeout: 170_000 }, async t => {
  const source = await subject("outdoor-golden-hour");
  await renderer(t, async (draw, drawTemplate) => {
    const [base] = await drawTemplate(source, 0, 5, 10);
    const [untinted] = await draw(source.replace("vertexColors flatShading", "color=\"#8f8f8f\" flatShading"));
    const foreground = [0, 111, 320, 180];
    more(count(base, untinted, foreground, ([r,g], [rr,gg]) => r - g > rr - gg + 15), 250, "bare ground has warm dirt vertices");
    more(count(base, untinted, foreground, ([r,g], [rr,gg]) => g - r > gg - rr + 12), 250, "outer ground has green grass vertices");

    // Level the view but leave the template's tracked eye alone. A fixed marker at
    // the starting eye height grows on approach and rises in frame as the eye descends.
    const level = edit(edit(source, "lookAt: [0, 1.3, 0]", "lookAt: [0, eye[1], 0]"), "</Canvas>",
      `${marker("#00ffff", [0,2.25,0.82], 0.19)}</Canvas>`);
    const [start, end] = await draw(level, 0, 10);
    const cyan = ([r,g,b]) => r < 25 && g > 225 && b > 225;
    const a = bounds(start, cyan), b = bounds(end, cyan);
    more(b.maxX - b.minX, (a.maxX - a.minX) * 1.5, "fixed world object grows as the camera dollies inward");
    more((a.minY + a.maxY - b.minY - b.maxY) / 2, 12, "level eye moves downward past the fixed object");

    // An overhead view removes foreshortening. Keep the cabin, sun and fitted
    // shadow camera; flatten terrain and omit trees to isolate the cabin shadow.
    const overhead = edit(edit(edit(source, goldenCamera,
      "position: [0,12,2.7], lookAt: [0,0,2.6], fov: 48, far: 90"),
      "const relief = 1;", "const relief = 0;"),
      '<instancedMesh name="Pines" castShadow', '<instancedMesh name="Pines" visible={false} castShadow');
    const [low] = await draw(overhead);
    const [clear] = await draw(edit(overhead, "<directionalLight castShadow", "<directionalLight"));
    const camera = projection([0,12,2.7], [0,0,2.6], 48);
    const disk = world => {
      const [x,y] = screen(camera, world);
      return [x - 5, y - 5, x + 5, y + 5];
    };
    const [sx,sy] = screen(camera, [2.5,0,4.25]);
    t.diagnostic(`down-sun ground: shadow RGB ${rgb(low,sx,sy)}, unshadowed RGB ${rgb(clear,sx,sy)}`);
    const directSun = (a,b) => luma(a) - luma(b) > 7;
    more(count(clear, low, disk([2.5,0,4.25]), directSun), 65, "sun shadow reaches five metres down-sun from the one-metre wall");
    assert.equal(count(clear, low, disk([-2.5,0,4.25]), directSun), 0, "sun shadow does not reach across the solar axis");
    assert.equal(count(clear, low, disk([-2.5,0,-4.25]), directSun), 0, "sun shadow does not extend toward the light");
  });
});

test("sky disk and HDR highlight share the key direction", { timeout: 120_000 }, async t => {
  const source = await subject("outdoor-golden-hour");
  const west = [-0.50, 0.16, -0.851];
  const away = [0.50, 0.16, -0.851];
  await renderer(t, async draw => {
    const sky = edit(edit(source, goldenEye, "const eye = [0,65,0];"), goldenCamera,
      `position: eye, lookAt: time < 1 ? [${west[0]},65+${west[1]},${west[2]}] : [${away[0]},65+${away[1]},${away[2]}], fov: 25, far: 90`);
    const [sun, otherSky] = await draw(sky, 0, 1);
    const center = [151, 81, 169, 99];
    more(count(sun, otherSky, center, (a,b) => luma(a) - luma(b) > 65), 200, "solar disk lies at the westward key direction");

    const observer = new Vector3(0, 0, 1);
    function mirror(direction) {
      const normal = new Vector3(...direction).normalize().add(observer).normalize();
      const yaw = Math.atan2(normal.x, normal.z);
      const pitch = -Math.asin(normal.y);
      return `<mesh position={[0,65,0]} rotation={[${pitch},${yaw},0,"YXZ"]}>
        <planeGeometry args={[2,2]} />
        <meshStandardMaterial color="#ffffff" metalness={1} roughness={0.05} fog={false} />
      </mesh>`;
    }
    const reflection = edit(edit(edit(source, goldenEye, "const eye = [0,65,5];"), goldenCamera,
      "position: eye, lookAt: [0,65,0], fov: 25, far: 90"), goldenKey, 'position={[0,0,-18]} visible={false}');
    const [aligned] = await draw(edit(reflection, "</Canvas>", `${mirror(west)}</Canvas>`));
    const [rotated] = await draw(edit(reflection, "</Canvas>", `${mirror(away)}</Canvas>`));
    more(count(aligned, rotated, center, (a,b) => luma(a) - luma(b) > 40), 200,
      "polished mirror sees the HDR sun at the same westward key direction");
  });
});
