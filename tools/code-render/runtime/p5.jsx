import { useLayoutEffect, useRef } from "react";
import P5 from "p5";
import { allowed, errors } from "./core.js";

const BLOCKED = {
  "reads a clock; derive the value from the time the composition was given": "millis frameCount deltaTime frameRate getTargetFrameRate second minute hour day month year",
  "controls the frame loop, which the renderer owns": "loop noLoop isLooping redraw remove createCanvas resizeCanvas noCanvas",
  "reads the rendering environment, which differs between preview and export": "windowWidth windowHeight displayWidth displayHeight pixelDensity displayDensity devicePixelScaling fullscreen getURL getURLPath getURLParams",
  "reads user input, which a rendered frame cannot depend on":
    "mouseX mouseY pmouseX pmouseY winMouseX winMouseY pwinMouseX pwinMouseY movedX movedY mouseButton mouseIsPressed key keyCode keyIsPressed keyIsDown touches accelerationX accelerationY accelerationZ pAccelerationX pAccelerationY pAccelerationZ rotationX rotationY rotationZ pRotationX pRotationY pRotationZ deviceOrientation turnAxis",
  "reaches the network or the file system, which the sandbox does not provide":
    "loadImage loadFont loadJSON loadStrings loadTable loadXML loadBytes loadShader loadModel loadSound httpGet httpPost httpDo createCapture createVideo createAudio createWriter save saveCanvas saveFrames saveGif saveJSON saveStrings saveTable createFileInput storeItem getItem clearStorage removeItem",
  "creates DOM outside the sketch canvas": "createDiv createP createSpan createImg createA createSlider createButton createCheckbox createSelect createRadio createColorPicker createInput createElement select selectAll removeElements",
  "would unpin the type family; the runtime sets Inter before every frame": "textFont",
};
const reasons = new Map(Object.entries(BLOCKED).flatMap(([why, names]) => names.split(" ").map((n) => [n, why])));
const seeders = new Set(["randomSeed", "noiseSeed"]);

const guard = (p) =>
  new Proxy(p, {
    get(target, key) {
      if (typeof key === "string") {
        const why = reasons.get(key);
        if (why) throw new Error(`p5 '${key}' is unavailable in a deterministic sketch: it ${why}.`);
        if (seeders.has(key)) {
          return (seed) => {
            if (typeof seed !== "number" || !Number.isFinite(seed)) throw new Error(`p5 '${key}' needs an explicit numeric seed.`);
            return target[key](seed);
          };
        }
      }
      const v = Reflect.get(target, key);
      return typeof v === "function" ? v.bind(target) : v;
    },
    set() {
      throw new Error("The sketch instance is read-only; derive values inside the draw function");
    },
  });

// The sketch is rebuilt every render and draws exactly once, seeded, so a frame depends only on its props.
export function Sketch({ className, draw, id, style }) {
  const host = useRef(null);
  const sketch = useRef(null);
  useLayoutEffect(() => {
    const node = host.current;
    sketch.current?.remove();
    sketch.current = null;
    node.replaceChildren();
    const box = node.getBoundingClientRect();
    const w = Math.max(1, Math.round(box.width));
    const h = Math.max(1, Math.round(box.height));
    let drew = false;
    try {
      if (typeof draw !== "function") throw new Error("Sketch needs a draw function");
      sketch.current = new P5((p) => {
        p.setup = () => {
          p.createCanvas(w, h);
          p.noLoop();
          p.pixelDensity(1);
        };
        p.draw = () => {
          drew = true;
          p.randomSeed(0);
          p.noiseSeed(0);
          p.textFont("Inter");
          draw(guard(p));
        };
      }, node);
      if (!drew) sketch.current.redraw();
    } catch (e) {
      errors.push(e instanceof Error ? e.message : String(e));
    }
  });
  useLayoutEffect(() => () => sketch.current?.remove(), []);
  return <div ref={host} className={className} id={id} style={{ display: "block", width: "100%", height: "100%", ...style }} />;
}
allowed.add(Sketch);
