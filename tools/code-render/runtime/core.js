import { cloneElement, createElement, Fragment, isValidElement } from "react";

// Shared by the virtual modules: which components the entry accepts, and the 3D canvases that must be
// committed and rendered synchronously before a screenshot.
export const allowed = new Set();
export const errors = [];
export const canvases = new Set();
export const warmComponents = new Set();

export const exactHostTags = new Set((
  "div span p strong em b i small br svg g path rect circle ellipse line polyline polygon " +
  "defs clipPath filter feGaussianBlur linearGradient radialGradient stop"
).split(" "));
export const exactHostProps = new Set((
  "key children style id width height viewBox preserveAspectRatio x y x1 x2 y1 y2 cx cy r rx ry " +
  "d points pathLength opacity fill fillOpacity fillRule stroke strokeWidth strokeOpacity " +
  "strokeLinecap strokeLinejoin strokeDasharray strokeDashoffset clipPath clipPathUnits " +
  "clipRule filter filterUnits primitiveUnits stdDeviation in result transform " +
  "gradientUnits gradientTransform offset stopColor stopOpacity"
).split(" "));
const exactStyles = new Set((
  "width height minWidth minHeight maxWidth maxHeight position top right bottom left inset zIndex " +
  "display boxSizing overflow opacity color background backgroundColor backgroundImage backgroundSize " +
  "border borderColor borderWidth borderStyle borderRadius borderTop borderRight borderBottom borderLeft " +
  "margin marginTop marginRight marginBottom marginLeft padding paddingTop paddingRight paddingBottom paddingLeft " +
  "gap alignItems alignSelf justifyContent placeItems flexDirection flex flexWrap flexGrow flexShrink " +
  "fontFamily fontSize fontWeight fontStyle fontVariantNumeric lineHeight letterSpacing textAlign whiteSpace " +
  "textTransform verticalAlign textShadow boxShadow transform transformOrigin filter maskImage"
).split(" "));
const cssFunctions = new Set((
  "rgb rgba hsl hsla calc min max clamp linear-gradient radial-gradient repeating-linear-gradient " +
  "repeating-radial-gradient translate translatex translatey translate3d scale scalex scaley scale3d " +
  "rotate rotatex rotatey rotatez skew skewx skewy matrix matrix3d blur drop-shadow"
).split(" "));
const inertCss = (value) => /^[a-z0-9 _#.,%+*/()'"-]*$/i.test(value) &&
  !value.includes("/*") && [...value.matchAll(/([a-z_][\w-]*)\(/gi)].every(([, name]) => cssFunctions.has(name.toLowerCase()));
const localPaint = /^url\(#[a-z0-9_-]+\)$/i;
const paintRefs = new Set(["clipPath", "filter", "fill", "stroke"]);
const incomparable = Symbol("incomparable draw inputs");

// Encode ordered, typed inputs, not pixels or a probabilistic hash. Only inert
// host elements can participate: no components, resources, CSS clocks, custom
// properties, event handlers, or coercions through arbitrary JS objects.
export function exactDrawInputs(tree) {
  let budget = 20_000;
  let characters = 2_000_000;
  function pairs(value, encode) {
    if (!value || ![null, Object.prototype].includes(Object.getPrototypeOf(value))) throw incomparable;
    return Reflect.ownKeys(value).map((name) => {
      const prop = Object.getOwnPropertyDescriptor(value, name);
      if (typeof name !== "string" || !prop.enumerable || !Object.hasOwn(prop, "value")) throw incomparable;
      return [name, encode(name, prop.value)];
    });
  }
  function atom(value, stringOk) {
    if (value === undefined) return ["undefined"];
    if (value === null || typeof value === "boolean") return value;
    if (typeof value === "number" && Number.isFinite(value)) return Object.is(value, -0) ? ["-0"] : value;
    if (typeof value === "string" && (characters -= value.length) >= 0 && stringOk(value)) return value;
    throw incomparable;
  }
  function node(value) {
    if (--budget < 0) throw incomparable;
    if (Array.isArray(value)) {
      if (value.length > budget || Object.getPrototypeOf(value) !== Array.prototype) throw incomparable;
      const children = [];
      for (let i = 0; i < value.length; i++) {
        const child = Object.getOwnPropertyDescriptor(value, i);
        if (!child || !Object.hasOwn(child, "value")) throw incomparable;
        children.push(node(child.value));
      }
      return ["array", children];
    }
    if (!isValidElement(value)) return ["text", atom(value, () => true)];
    const fragment = value.type === Fragment;
    if (!fragment && !exactHostTags.has(value.type)) throw incomparable;
    return [fragment ? "fragment" : value.type, value.key, pairs(value.props, (name, input) => {
      if (!exactHostProps.has(name) || (fragment && name !== "children")) throw incomparable;
      if (name === "children") return node(input);
      if (name === "style") {
        if (input == null) return atom(input, inertCss);
        return pairs(input, (property, style) => {
          if (!exactStyles.has(property)) throw incomparable;
          return atom(style, inertCss);
        });
      }
      return atom(input, (str) => inertCss(str) || (paintRefs.has(name) && localPaint.test(str)));
    })];
  }
  try {
    return JSON.stringify(node(tree));
  } catch (error) {
    if (error === incomparable || error instanceof RangeError) return null;
    throw error;
  }
}

export function prepareFrame(tree, frameKey) {
  const warm = warmComponents.size ? new Set() : null;
  function validate(node) {
    const kind = typeof node;
    if (node == null || kind === "string" || kind === "number" || kind === "bigint" || kind === "boolean") return false;
    const array = Array.isArray(node);
    if (!array && (!isValidElement(node) ||
        (typeof node.type !== "string" && node.type !== Fragment && !allowed.has(node.type)))) {
      throw new Error("code clips support only native elements and fragments");
    }
    let keep = !array && warmComponents.has(node.type);
    if (array) {
      for (const child of node) if (validate(child)) keep = true;
    } else if (validate(node.props.children)) {
      keep = true;
    }
    if (keep) warm.add(node);
    return keep;
  }
  // Chromium retains some state on native nodes, but recreating Canvas loses
  // its WebGL context. Only Canvas and its ancestors need to stay mounted.
  if (!validate(tree)) return createElement(Fragment, { key: frameKey }, tree);
  function refresh(node) {
    if (!warm.has(node)) {
      if (!isValidElement(node)) return node;
      // Passing a null key makes the key "null". Siblings then share it, and React leaves some on the page.
      return createElement(Fragment, node.key === null ? null : { key: node.key }, cloneElement(node, { key: frameKey }));
    }
    if (Array.isArray(node)) return node.map(refresh);
    if (warmComponents.has(node.type)) return node;
    return cloneElement(node, undefined, refresh(node.props.children));
  }
  return createElement(Fragment, null, refresh(tree));
}

const TIMEOUT_MS = 15000;

// R3F measures its container and commits asynchronously, so poll until this render's props are in the scene.
const waitCommitted = async (entry) => {
  const deadline = Date.now() + TIMEOUT_MS;
  while (!(entry.committed >= entry.token && entry.state?.get().size.width > 0)) {
    if (Date.now() > deadline) throw new Error("Canvas scene did not commit a frame");
    await new Promise((r) => setTimeout(r, 4));
  }
};

const aim = (camera, target) => (Array.isArray(target) ? camera.lookAt(target[0], target[1], target[2]) : camera.lookAt(target));

function applyCamera(entry) {
  const { camera, size } = entry.state.get();
  const { position, fov, near, far, zoom, lookAt, rotation } = entry.camera;
  if (Array.isArray(position)) camera.position.set(position[0], position[1], position[2]);
  else camera.position.set(0, 0, 5);
  if (camera.isPerspectiveCamera) camera.fov = fov ?? 75;
  camera.near = near ?? 0.1;
  camera.far = far ?? 1000;
  camera.zoom = zoom ?? 1;
  if (camera.isPerspectiveCamera) camera.aspect = size.width / size.height;
  if (lookAt) aim(camera, lookAt);
  else if (Array.isArray(rotation)) camera.rotation.set(rotation[0], rotation[1], rotation[2]);
  else camera.lookAt(0, 0, 0);
  camera.updateProjectionMatrix();
  camera.updateMatrixWorld(true);
}

// Wait for every canvas to commit this frame's props, then render each one once, synchronously.
export async function settle() {
  const live = [...canvases];
  await Promise.all(live.map(waitCommitted));
  for (const entry of live) {
    applyCamera(entry);
    entry.state.get().advance(0, true);
  }
}
