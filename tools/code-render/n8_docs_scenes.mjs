import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { sceneSnippet, sceneTemplate } from "./scene-templates.mjs";
import { changed, count, edit, full, luma, more, renderer, width } from "./n10_docs_scene_support.mjs";

const guide = name => readFile(new URL(`../../skills/plastic/techniques/${name}.md`, import.meta.url), "utf8");

test("interior", { timeout: 150_000 }, async t => {
  const source = await sceneTemplate("interior");
  await renderer(t, async (draw, drawTemplate) => {
    const [base, middle, end] = await drawTemplate(source);
    more(changed(base, middle, full), 1500, "dolly midpoint");
    more(changed(middle, end, full), 1500, "dolly endpoint");
    const [clearWindow] = await draw(edit(source, "castShadow receiveShadow>\n\t\t<boxGeometry args={size}",
      'castShadow={!name.endsWith("mullion")} receiveShadow>\n\t\t<boxGeometry args={size}'));
    more(count(base, clearWindow, [35, 97, 270, 179], (a, b) => luma(b) - luma(a) > 20), 25,
      "the mullions interrupt the sunlit floor patch");
    const [flatFloor] = await draw(edit(source, "seam ? [57,38,25][c] : [161,106,67][c] + grain", "[161,106,67][c]"));
    more(count(base, flatFloor, [25, 132, 293, 179], (a, b) => luma(b) - luma(a) > 24), 120,
      "plank seams darken the floor");
    assert.equal(changed(base, flatFloor, [0, 0, 320, 45], 8), 0, "floor map must not repaint the walls");
    const [bare] = await draw(edit(source, "176 * Math.max", "0 * Math.max"));
    more(count(base, bare, [65, 88, 260, 165], (a, b) => luma(b) - luma(a) > 8), 50,
      "contact decals ground the furniture");
    assert.equal(changed(base, bare, [0, 0, 320, 65], 8), 0, "decal stays on the floor");
  });
});

test("night city", { timeout: 150_000 }, async t => {
  const source = await sceneTemplate("night-city");
  await renderer(t, async (draw, drawTemplate) => {
    const [base, middle, end] = await drawTemplate(source);
    more(changed(base, middle, full), 2300, "street crane midpoint");
    more(changed(middle, end, full), 2300, "street crane endpoint");
    const [alone] = await draw(edit(source, "undefined,undefined,18", "undefined,undefined,1"));
    for (const rect of [[0, 0, 140, 94], [180, 0, 320, 94]]) {
      more(changed(base, alone, rect), 400, "additional tower instances on each side of the street");
    }
    const [dark] = await draw(edit(source, "pane*lit*tint*.94", "pane*lit*tint*0."));
    more(count(base, dark, [0, 0, 320, 92], (a, b) => a[0] - a[2] > 45 && luma(a) - luma(b) > 40), 250,
      "warm shader windows above street level");
    more(count(base, dark, [0, 0, 320, 92], (a, b) => a[2] - a[0] > 45 && luma(a) - luma(b) > 40), 250,
      "cool shader windows above street level");
    let mostRows = 0;
    for (let x = 10; x < 310; ++x) {
      let rows = 0, wasLit = false;
      for (let y = 5; y < 90; ++y) {
        const i = 3 * (x + width * y);
        const lit = luma(base.subarray(i, i + 3)) - luma(dark.subarray(i, i + 3)) > 40;
        if (lit && !wasLit) ++rows;
        wasLit = lit;
      }
      mostRows = Math.max(mostRows, rows);
    }
    more(mostRows, 3, "the facades have repeated rows of bright and dark panes");
    const [dry] = await draw(edit(source, "{city(true)}", ""));
    more(count(base, dry, [25, 105, 296, 180], (a, b) => luma(a) - luma(b) > 13), 160,
      "reflected facade visible through pavement");
    assert.equal(changed(base, dry, [0, 0, 320, 85], 8), 0, "reflection must stay below street level");
  });
});

test("outdoor golden hour", { timeout: 260_000 }, async t => {
  const source = await sceneTemplate("outdoor-golden-hour");
  await renderer(t, async (draw, drawTemplate) => {
    const [base, middle, end] = await drawTemplate(source);
    more(changed(base, middle, full), 1200, "clearing dolly midpoint");
    more(changed(middle, end, full), 1200, "clearing dolly endpoint");
    const [level] = await draw(edit(source, "[x, ground(x, z), z][i % 3]", "[x, 0, z][i % 3]"));
    more(changed(base, level, [0, 122, 320, 180], 8), 400, "rolling terrain below the clearing");
    const [alone] = await draw(edit(source, "undefined, undefined, 48", "undefined, undefined, 1"));
    more(count(base, alone, [0, 25, 320, 116], (a, b) => luma(b) - luma(a) > 28), 500,
      "instanced trees break the skyline");
    const [noSun] = await draw(edit(source, "12.*smoothstep(.9978,.9982,facing)", "0."));
    more(count(base, noSun, [0, 0, 320, 85], (a, b) => luma(a) - luma(b) > 15), 20,
      "a distinct sun disc in the sky shader");
    const [flatSky] = await draw(edit(source, "mix(horizon,zenith,sqrt(max(0.,dir.y)))", "horizon"));
    more(count(base, flatSky, [0, 0, 320, 35], (a, b) => a[2] - b[2] > 12 && b[0] - a[0] > 8), 500,
      "cooler zenith over the warm horizon");
    const [noEnv] = await draw(edit(source,
      '<dataTexture attach="environment" args={[env,64,32,RGBAFormat,FloatType]}\n\t\t\t\tmapping={EquirectangularReflectionMapping} needsUpdate />', ""));
    const reflected = count(base, noEnv, [165, 80, 230, 160], (a, b) => luma(a) - luma(b) > 30);
    more(reflected, 50, "HDR sky reflected by the polished marker");
    assert.equal(changed(base, noEnv, [0, 0, 320, 30], 8), 0, "removing reflections does not change the drawn sky");

    const atmosphere = edit(edit(edit(source,
      "function Graphic({ time }) {", "function Graphic({ time: comparison }) { const time = 0;"),
      '<fog attach="fog" args={["#e0b986", 9, 28]} />',
      '{comparison === 1 ? <fogExp2 attach="fog" args={["#e0b986", 0.07]} /> : null}'),
      '<hemisphereLight args={["#bbdfff", "#3f382f", 0.6]} />',
      '<hemisphereLight args={["#bbdfff", "#3f382f", comparison === 2 ? 0 : 0.6]} />');
    const [clear, haze, noHemisphere] = await draw(atmosphere, 0, 1, 2);
    const warmsHorizon = (p, q) => p[0] - q[0] > 18;
    const far = [5, 45, 315, 115];
    more(count(base, clear, far, warmsHorizon), 150, "linear fog warms distant trees");
    more(count(haze, clear, far, warmsHorizon), 150, "exponential fog warms distant trees");
    assert.equal(changed(haze, clear, [0, 0, 320, 30], 8), 0, "fog does not recolor the sky shader");
    more(count(clear, noHemisphere, [5, 130, 315, 180], (a, b) => luma(a) - luma(b) > 8),
      200, "hemisphere fill lifts the foreground outside direct sun");
  });
});

test("light controls", { timeout: 290_000 }, async t => {
  const source = sceneSnippet(await guide("3d-scenes"), "Light");
  const room = await sceneTemplate("interior");
  const studio = await sceneTemplate("studio-product");
  await renderer(t, async draw => {
    const [base] = await draw(source);
    const [narrow] = await draw(edit(source, "shadow-camera-right={10}", "shadow-camera-right={5}"));
    const [unshadowed] = await draw(edit(source, "directionalLight castShadow", "directionalLight"));
    const hardSource = edit(source, "shadow-radius={5}", "shadow-radius={0.01}");
    const [hard] = await draw(hardSource);
    const [lowExposure] = await draw(edit(source, "toneMappingExposure: 1", "toneMappingExposure: 0.55"));
    const [noFill] = await draw(edit(source, "intensity={0.48}", "intensity={0}"));
    const [roomLit] = await draw(room);
    const [noBounce] = await draw(edit(room, 'color="#ffb879" intensity={1.5}', 'color="#ffb879" intensity={0}'));
    const [rim] = await draw(studio);
    const [noRim] = await draw(edit(studio, 'color="#92d9f1" intensity={2}', 'color="#92d9f1" intensity={0}'));
    const [hardSpot] = await draw(edit(studio, "penumbra={0.55}", "penumbra={0}"));
    const right = [170, 55, 310, 167], left = [10, 55, 150, 167];
    const floor = [125, 130, 195, 180];
    const brighter = (a, b) => luma(b) - luma(a) > 10;
    const evidence = {
      fitsFarBlocker: count(base, narrow, right, brighter),
      affectsNearBlocker: count(base, narrow, left, brighter),
      castsNearShadow: count(base, unshadowed, left, brighter),
      softensOuterEdge: count(base, hard, right, brighter),
      softensInnerEdge: count(hard, base, right, brighter),
      dimsUnobstructedFloor: changed(base, hard, floor, 8),
      liftsExposure: count(lowExposure, base, floor, brighter),
      liftsFill: count(noFill, base, right, brighter),
      liftsWarmBounce: count(roomLit, noBounce, [18, 93, 300, 179], (p, q) => p[0] - q[0] > 10 && p[0] - q[0] > p[2] - q[2] + 4),
      liftsCoolRim: count(rim, noRim, [120, 35, 204, 125], (p, q) => p[2] - q[2] > 8 && p[2] - q[2] > p[0] - q[0] + 3),
      feathersSpot: count(rim, hardSpot, [15, 118, 305, 180], brighter),
    };
    t.diagnostic(JSON.stringify(evidence));
    more(evidence.fitsFarBlocker, 70, "the fitted camera reaches the far blocker");
    more(evidence.castsNearShadow, 1000, "the key casts a shadow at the near blocker");
    // Changing the frustum can resample the near shadow edge, but must not remove that shadow.
    assert(evidence.affectsNearBlocker < evidence.castsNearShadow / 10, "the near blocker remains inside both frusta");
    more(evidence.softensOuterEdge, 250, "the soft edge spreads beyond the hard shadow");
    more(evidence.softensInnerEdge, 250, "the soft edge admits light inside the hard shadow");
    assert(evidence.dimsUnobstructedFloor < 30, "shadow radius must not dim the unobstructed floor");
    more(evidence.liftsExposure, 2500, "exposure brightens the already-lit floor");
    more(evidence.liftsFill, 1000, "ambient fill lifts the areas in shadow");
    more(evidence.liftsWarmBounce, 500, "bounced light lifts warm tones around the patch");
    more(evidence.liftsCoolRim, 300, "the cool rim brightens the edge of the product");
    more(evidence.feathersSpot, 80, "spot penumbra dims the outer pool compared with a hard cone");

    const [coarse] = await draw(edit(hardSource, "shadow-mapSize={[128,128]}", "shadow-mapSize={[32,32]}"));
    more(count(coarse, hard, right, brighter), 250, "higher map resolution trims coarse shadow-edge steps");
    more(count(hard, coarse, right, brighter), 150, "higher map resolution also fills missed shadow-edge pixels");
    assert.equal(changed(hard, coarse, floor, 12), 0, "map resolution does not dim the distant floor");

    const [variance] = await draw(edit(source, 'shadows="percentage"', 'shadows="variance"'));
    more(count(hard, variance, right, brighter), 300, "variance filtering lightens pixels inside the hard edge");
    more(count(variance, hard, right, brighter), 600, "variance filtering softens into the lit side of the edge");

    const [noReceive] = await draw(edit(hardSource, " receiveShadow", ""));
    more(count(hard, noReceive, right, brighter), 600, "a non-receiving floor ignores a cast shadow");

    // Force self-shadowing on the receiving blockers to make both offsets measurable.
    const receiver = edit(hardSource, "position={[x,1.15,0]} castShadow>", "position={[x,1.15,0]} castShadow receiveShadow>");
    const acne = edit(receiver, "shadow-bias={-0.0003}", "shadow-bias={0.02}");
    const [biased] = await draw(acne);
    const [depthOffset] = await draw(receiver);
    const [normalOffset] = await draw(edit(acne, "shadow-bias={0.02}", "shadow-bias={0.02} shadow-normalBias={0.6}"));
    more(count(biased, depthOffset, right, brighter), 100, "depth bias removes false shadow pixels from the receiver");
    more(count(biased, normalOffset, right, brighter), 300, "normal bias also removes false shadow pixels");
  });
});

test("material controls", { timeout: 260_000 }, async t => {
  const source = sceneSnippet(await guide("3d-scenes"), "Materials");
  const studio = await sceneTemplate("studio-product");
  await renderer(t, async draw => {
    const [base] = await draw(source);
    const [off] = await draw([
      ["roughness={0.13}", "roughness={0.8}"],
      ["metalness={1}", "metalness={0}"],
      ["clearcoat={1}", "clearcoat={0}"],
      ["sheen={1}", "sheen={0}"],
      ["flatShading", ""],
      ["toneMapped={false}", "toneMapped={true}"],
    ].reduce((s, [from, to]) => edit(s, from, to), source));
    const roughness = [20, 10, 100, 85];
    more(count(base, off, roughness, (p, q) => luma(p) - luma(q) > 32), 14, "smooth finish has a sharper bright peak");
    more(count(base, off, roughness, (p, q) => luma(q) - luma(p) > 8), 35, "rough finish spreads light outside the peak");
    more(changed(base, off, [121, 10, 200, 84], 22), 280, "metal changes diffuse and reflected light");
    more(count(base, off, [222, 10, 300, 85], (p, q) => luma(p) - luma(q) > 24), 15, "clearcoat adds a second highlight");
    more(count(base, off, [20, 95, 100, 170], (p, q) => p[0] - q[0] > 7 && p[0] - q[0] > p[2] - q[2]), 65,
      "sheen adds grazing fabric color");
    more(changed(base, off, [123, 97, 198, 165], 12), 200, "facets change the low-poly object's shading");
    more(count(base, off, [228, 102, 297, 164], (p, q) => p[0] >= 250 && p[1] <= 25 && p[0] - q[0] > 8), 600,
      "untone-mapped neon keeps the authored hot pink");
    const [dull] = await draw(edit(source, "envMapIntensity={1}", "envMapIntensity={0.3}"));
    more(count(base, dull, [125, 10, 200, 85], (p, q) => luma(p) - luma(q) > 12), 150, "environment intensity attenuates the reflection");
    assert.equal(changed(base, dull, [20, 10, 100, 170], 5), 0, "the other swatches keep their environment intensity");
    const [opaqueLiquid] = await draw(studio);
    const [transmissiveLiquid] = await draw(edit(studio, 'color="#e56a24" roughness', 'color="#e56a24" transmission={1} roughness'));
    more(count(opaqueLiquid, transmissiveLiquid, [139, 58, 184, 107], (p, q) => p[0] - p[1] > q[0] - q[1] + 30),
      140, "making the inner liquid transmissive loses the orange seen through the outer glass");
    for (const [from, to, label] of [["thickness={0.2}", "thickness={0}", "glass thickness"], ["ior={1.45}", "ior={1}", "glass IOR"]]) {
      const [glass] = await draw(edit(studio, from, to));
      more(changed(opaqueLiquid, glass, [136, 60, 184, 109], 10), 45, `${label} shifts the refracted interior`);
    }
  });
});

test("space shaders", { timeout: 150_000 }, async t => {
  const source = await sceneTemplate("space");
  await renderer(t, async draw => {
    const [planet] = await draw(source, 5);
    const [ocean] = await draw(edit(source, "smoothstep(0.45,0.54,fbm(p*5.))", "0."), 5);
    more(count(planet, ocean, [115, 42, 205, 138], (p, q) => p[1] > p[2] && q[2] > q[1] + 12),
      100, "layered noise draws green continents over the ocean");
    const [clear] = await draw(edit(source, "smoothstep(0.59,0.72,fbm(p*11.+8.))", "0."), 5);
    more(count(planet, clear, [118, 45, 202, 137], (p, q) => luma(p) - luma(q) > 20),
      80, "the finer noise adds bright clouds");
  });
});
