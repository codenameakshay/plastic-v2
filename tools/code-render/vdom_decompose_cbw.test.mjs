import assert from "node:assert/strict";
import test from "node:test";
import { canonicalizeVdom, extractFrame, jsx } from "./vdom-decompose.mjs";

const W = 1280, H = 720;

const root = (...children) => jsx("div", { style: { position: "absolute", inset: 0 } }, ...children);
const card = (...children) =>
  jsx("div", { style: { position: "absolute", left: 100, top: 50, width: 600, height: 300 } }, ...children);

function layersOf(tree, w = W, h = H) {
  const res = extractFrame(tree, w, h);
  assert.equal(res.ok, true, res.reason);
  return res.layers;
}

test("explicit auto and intrinsic widths stamp remaining containing-block width", () => {
  for (const width of ["auto", "fit-content", null, ""]) {
    const [layer] = layersOf(root(
      jsx("div", { style: { position: "absolute", left: 32, top: 18, width } }, "hello"),
    ));
    assert.equal(layer.posX, 32, `width=${JSON.stringify(width)}`);
    assert.equal(layer.posY, 18, `width=${JSON.stringify(width)}`);
    assert.equal(layer.vdom.p["data-plastic-cbw"], W - 32, `width=${JSON.stringify(width)}`);
  }
});

test("non-zero and string inset preserves inset and records containing-block size", () => {
  for (const inset of ["18px auto auto 32px", 20, "0px"]) {
    const [topLevel] = layersOf(root(
      jsx("div", { style: { position: "absolute", inset } }, "hello"),
    ));
    assert.equal(topLevel.vdom.p.style.inset, inset);
    assert.equal(topLevel.vdom.p.style.left, undefined);
    assert.equal(topLevel.vdom.p.style.top, undefined);
    assert.equal(topLevel.posX, 0);
    assert.equal(topLevel.posY, 0);
    assert.equal(topLevel.vdom.p["data-plastic-cbw"], W);

    const [nested] = layersOf(root(card(
      jsx("div", { style: { position: "absolute", inset } }, "hello"),
    )));
    assert.equal(nested.vdom.p.style.inset, inset);
    assert.equal(nested.vdom.p.style.left, undefined);
    assert.equal(nested.vdom.p.style.top, undefined);
    assert.equal(nested.posX, 100);
    assert.equal(nested.posY, 50);
    assert.equal(nested.vdom.p["data-plastic-cbw"], 600);
    assert.equal(nested.vdom.p["data-plastic-cbh"], 300);
  }
});

test("logical insets are not overwritten by left/top normalization", () => {
  for (const style of [
    { position: "absolute", insetInlineStart: 32 },
    { position: "absolute", insetInlineEnd: 40 },
    { position: "absolute", insetBlockStart: 20 },
  ]) {
    const [layer] = layersOf(root(jsx("div", { style }, "hello")));
    assert.equal(layer.vdom.p.style.left, undefined);
    assert.equal(layer.vdom.p.style.top, undefined);
    assert.equal(layer.posX, 0);
    assert.equal(layer.posY, 0);
    assert.equal(layer.vdom.p["data-plastic-cbw"], W);
  }

  const [nested] = layersOf(root(card(
    jsx("div", { style: { position: "absolute", insetBlockEnd: 20 } }, "hello"),
  )));
  assert.equal(nested.vdom.p.style.left, undefined);
  assert.equal(nested.vdom.p.style.top, undefined);
  assert.equal(nested.posX, 100);
  assert.equal(nested.posY, 50);
  assert.equal(nested.vdom.p["data-plastic-cbw"], 600);
  assert.equal(nested.vdom.p["data-plastic-cbh"], 300);
});

test("plain percentage minWidth and maxWidth resolve against parentW while keeping cbw", () => {
  const [layer] = layersOf(root(
    jsx("div", { style: { position: "absolute", left: 400, top: 20, maxWidth: "50%", minWidth: "25%" } }, "hello"),
  ));
  assert.equal(layer.posX, 400);
  assert.equal(layer.posY, 20);
  assert.equal(layer.vdom.p.style.maxWidth, 640);
  assert.equal(layer.vdom.p.style.minWidth, 320);
  assert.equal(layer.vdom.p["data-plastic-cbw"], 880);
});

test("plain percentage width resolves against parentW even when normY is false", () => {
  const [topLevel] = layersOf(root(
    jsx("div", { style: { position: "absolute", left: 40, bottom: 20, width: "50%" } }, "hello"),
  ));
  assert.equal(topLevel.vdom.p.style.width, 640);

  const [nested] = layersOf(root(card(
    jsx("div", { style: { position: "absolute", left: 40, bottom: 20, width: "50%" } }, "hello"),
  )));
  assert.equal(nested.vdom.p.style.width, 300);
  assert.equal(nested.vdom.p["data-plastic-cbh"], 300);
});

test("calc width and non-absolute percentage width stamp full parentW as cbw", () => {
  const [calcLayer] = layersOf(root(
    jsx("div", { style: { position: "absolute", left: 32, top: 18, width: "calc(100% - 64px)" } }, "hello"),
  ));
  assert.equal(calcLayer.vdom.p["data-plastic-cbw"], W);

  const [flowLayer] = layersOf(root(
    jsx("div", { style: { width: "50%" } }, "hello"),
  ));
  assert.equal(flowLayer.vdom.p["data-plastic-cbw"], W);
});

test("unresolved percentage padding or maxWidth skips left normalization and stamps parentW", () => {
  for (const extra of [{ paddingLeft: "10%" }, { maxWidth: "calc(100% - 64px)" }]) {
    const [layer] = layersOf(root(
      jsx("div", { style: { position: "absolute", left: 400, top: 20, ...extra } }, "hello"),
    ));
    assert.equal(layer.posX, 0);
    assert.equal(layer.vdom.p.style.left, 400);
    assert.equal(layer.vdom.p["data-plastic-cbw"], W);
  }
});

test("isPureWrapper preserves or updates containing-block dimensions accurately", () => {
  const [staticChild] = layersOf(root(
    jsx("div", { style: { width: 300, height: 200 } },
      jsx("div", { style: { position: "absolute", left: 250, top: 20 } }, "hello")),
  ));
  assert.equal(staticChild.posX, 250);
  assert.equal(staticChild.vdom.p["data-plastic-cbw"], 1030);

  const [pctChild] = layersOf(root(
    jsx("div", { style: { position: "absolute", width: "50%", height: "100%" } },
      jsx("div", { style: { position: "absolute", left: 40, top: 20 } }, "hello")),
  ));
  assert.equal(pctChild.posX, 40);
  assert.equal(pctChild.vdom.p["data-plastic-cbw"], 600);

  const insetLayers = layersOf(root(
    jsx("div", { style: { position: "absolute", inset: 200 } },
      jsx("div", { style: { position: "absolute", left: 40, top: 20 } }, "a"),
      jsx("div", { style: { position: "absolute", left: 40, top: 60 } }, "b")),
  ));
  assert.equal(insetLayers.length, 1);
  assert.equal(insetLayers[0].posX, 0);
  assert.equal(insetLayers[0].vdom.p.style.inset, 200);
  assert.equal(insetLayers[0].vdom.p["data-plastic-cbw"], W);

  const autoAbsLayers = layersOf(root(
    jsx("div", { style: { position: "absolute", opacity: 0.5 } },
      jsx("div", { style: { position: "absolute", left: 40, top: 20 } }, "a"),
      jsx("div", { style: { position: "absolute", left: 40, top: 60, width: 300, height: 100 } }, "b")),
  ));
  assert.equal(autoAbsLayers.length, 2);
  assert.equal(autoAbsLayers[0].opacity, 0.5);
  assert.equal(autoAbsLayers[1].opacity, 0.5);
  assert.equal(autoAbsLayers[0].posX, 40);
  assert.equal(autoAbsLayers[0].vdom.p["data-plastic-cbw"], undefined);
  assert.equal(autoAbsLayers[1].posX, 40);
  assert.equal(autoAbsLayers[1].posY, 60);
  assert.equal(autoAbsLayers[1].estW, 300);
  assert.equal(autoAbsLayers[1].estH, 100);

  const inFlowAbsLayers = layersOf(root(
    jsx("div", { style: { position: "absolute", opacity: 0.5 } },
      jsx("span", null, "in-flow")),
  ));
  assert.equal(inFlowAbsLayers.length, 1);
  assert.equal(inFlowAbsLayers[0].opacity, 0.5);
});

test("canSplitAbs does not split containers with non-zero inset", () => {
  for (const extra of [{}, { background: "#222" }]) {
    const layers = layersOf(root(
      jsx("div", { style: { position: "absolute", inset: 40, width: 400, height: 200, ...extra } },
        jsx("div", { style: { position: "absolute", left: 10, top: 10 } }, "a"),
        jsx("div", { style: { position: "absolute", left: 10, top: 50 } }, "b")),
    ));
    assert.equal(layers.length, 1);
    assert.equal(layers[0].posX, 0);
    assert.equal(layers[0].posY, 0);
    assert.equal(layers[0].vdom.p.style.inset, 40);
  }
});

test("fractional cbw below 0.5 is omitted instead of rounding to 0", () => {
  const [layer] = layersOf(root(
    jsx("div", { style: { position: "absolute", left: 100, top: 50, width: 400, height: 200 } },
      jsx("div", { style: { position: "absolute", left: 399.7, top: 10 } }, "hello")),
  ));
  assert.ok(Math.abs(layer.posX - 499.7) < 1e-6);
  assert.equal(layer.vdom.p["data-plastic-cbw"], undefined);
});

test("img leaves omit data-plastic-cbw and deduplicate across x positions", () => {
  const [a] = layersOf(root(
    jsx("img", { src: "logo.png", style: { position: "absolute", left: 40, top: 20 } }),
  ));
  const [b] = layersOf(root(
    jsx("img", { src: "logo.png", style: { position: "absolute", left: 200, top: 20 } }),
  ));
  assert.equal(a.vdom.p["data-plastic-cbw"], undefined);
  assert.equal(b.vdom.p["data-plastic-cbw"], undefined);
  assert.equal(canonicalizeVdom(a.vdom), canonicalizeVdom(b.vdom));
});

test("auto-sized viewBox svg stamps cbw and cbh while explicit-size svg omits cbw", () => {
  const [autoSvg] = layersOf(root(
    jsx("svg", { viewBox: "0 0 200 100", style: { position: "absolute", left: 40, top: 20 } },
      jsx("rect", { width: 200, height: 100, fill: "#fff" })),
  ));
  assert.equal(autoSvg.vdom.p["data-plastic-cbw"], W);
  assert.equal(autoSvg.vdom.p["data-plastic-cbh"], H);

  const [sizedSvg] = layersOf(root(
    jsx("svg", { width: 200, height: 100, style: { position: "absolute", left: 40, top: 20 } },
      jsx("rect", { width: 200, height: 100, fill: "#fff" })),
  ));
  assert.equal(sizedSvg.vdom.p["data-plastic-cbw"], undefined);
});

test("vertical writing-mode auto-height leaf stamps remaining containing-block height", () => {
  const [layer] = layersOf(root(
    jsx("div", { style: { position: "absolute", left: 40, top: 100, writingMode: "vertical-rl" } }, "vertical"),
  ));
  assert.equal(layer.posX, 40);
  assert.equal(layer.posY, 100);
  assert.equal(layer.vdom.p["data-plastic-cbh"], H - 100);
});

test("baseline cbw and normalization invariants remain intact", () => {
  const [normLeft] = layersOf(root(
    jsx("div", { style: { position: "absolute", left: 32, top: 18 } }, "hi"),
  ));
  assert.equal(normLeft.posX, 32);
  assert.equal(normLeft.posY, 18);
  assert.equal(normLeft.vdom.p.style.left, 0);
  assert.equal(normLeft.vdom.p.style.top, 0);
  assert.equal(normLeft.vdom.p["data-plastic-cbw"], W - 32);

  const [undefLeft] = layersOf(root(
    jsx("div", { style: { position: "absolute", top: 18 } }, "hi"),
  ));
  assert.equal(undefLeft.posX, 0);
  assert.equal(undefLeft.vdom.p["data-plastic-cbw"], W);

  const [negLeft] = layersOf(root(
    jsx("div", { style: { position: "absolute", left: -50, top: 18 } }, "hi"),
  ));
  assert.equal(negLeft.posX, 0);
  assert.equal(negLeft.vdom.p.style.left, -50);
  assert.equal(negLeft.vdom.p["data-plastic-cbw"], W);

  const [leftChild, rightChild] = layersOf(root(card(
    jsx("div", { style: { position: "absolute", left: 40, top: 20 } }, "L"),
    jsx("div", { style: { position: "absolute", right: 40, top: 20 } }, "R"),
  )));
  assert.equal(leftChild.posX, 140);
  assert.equal(leftChild.posY, 70);
  assert.equal(leftChild.vdom.p["data-plastic-cbw"], 560);
  assert.equal(rightChild.posX, 100);
  assert.equal(rightChild.posY, 50);
  assert.equal(rightChild.vdom.p["data-plastic-cbw"], 600);

  const [scaledRootChild] = layersOf(root(
    jsx("div", { style: { position: "absolute", inset: 0, transform: "scale(0.5)" } },
      jsx("div", { style: { position: "absolute", left: 40, top: 20 } }, "scaled")),
  ));
  assert.equal(scaledRootChild.parentMat[0], 0.5);
  assert.equal(scaledRootChild.vdom.p["data-plastic-cbw"], W - 40);

  const [scaledCardChild] = layersOf(root(
    jsx("div", { style: { position: "absolute", left: 0, top: 0, width: 600, height: 300, transform: "scale(0.5)" } },
      jsx("div", { style: { position: "absolute", left: 40, top: 20 } }, "scaled")),
  ));
  assert.equal(scaledCardChild.parentMat[0], 0.5);
  assert.equal(scaledCardChild.vdom.p["data-plastic-cbw"], 560);

  for (const left of [W, W + 20]) {
    const [offscreen] = layersOf(root(
      jsx("div", { style: { position: "absolute", left, top: 18 } }, "off"),
    ));
    assert.equal(offscreen.vdom.p["data-plastic-cbw"], undefined);
  }

  const [fullInset] = layersOf(root(
    jsx("div", { style: { position: "absolute", inset: 0, background: "#111" } }),
  ));
  assert.equal(fullInset.vdom.p["data-plastic-cbw"], undefined);

  const [nestedInset] = layersOf(root(card(
    jsx("div", { style: { position: "absolute", inset: 0, background: "#111" } }),
  )));
  assert.equal(nestedInset.vdom.p["data-plastic-cbw"], undefined);
});

test("percentage left/top with explicit or resolved width still stamps containing block", () => {
  const [centeredBox] = layersOf(root(
    jsx("div", { style: { position: "absolute", left: "50%", top: "50%", width: 200, height: 60 } }),
  ));
  assert.equal(centeredBox.vdom.p["data-plastic-cbw"], W);
  assert.equal(centeredBox.vdom.p["data-plastic-cbh"], H);

  const [fullWidthOffset] = layersOf(root(
    jsx("div", { style: { position: "absolute", left: "50%", top: 40, width: "100%" } }, "hello"),
  ));
  assert.equal(fullWidthOffset.vdom.p.style.width, W);
  assert.equal(fullWidthOffset.vdom.p["data-plastic-cbw"], W);
});

test("static full-canvas div nested inside a smaller card does not split", () => {
  const layers = layersOf(root(card(
    jsx("div", { style: { width: W, height: H, background: "#222" } },
      jsx("div", { style: { position: "absolute", left: 20, top: 20 } }, "a")),
  )));
  assert.equal(layers.length, 1);
});

test("negative percentage width is not converted to a negative pixel length", () => {
  const [layer] = layersOf(root(
    jsx("div", { style: { position: "absolute", left: 40, top: 20, width: "-50%" } }, "hello"),
  ));
  assert.equal(layer.vdom.p.style.width, "-50%");
});

// Splitting used to keep a root's background and drop its layout, so centered content moved to the top left in the export.
test("a root or wrapper whose layout places its children stays in one piece", () => {
  const box = (style = {}) => jsx("div", { style: { width: 200, height: 80, background: "#f00", ...style } });
  const page = (style, ...children) => jsx("div", { style: { width: W, height: H, background: "#000", ...style } }, ...children);
  for (const [name, tree] of [
    ["flex", page({ display: "flex", alignItems: "center", justifyContent: "center" }, box())],
    ["padding", page({ padding: 40, boxSizing: "border-box" }, box())],
    ["perspective", page({ perspective: 800 }, box({ position: "absolute", transform: "translateX(10px)" }))],
    ["uppercase", page({ textTransform: "uppercase" }, jsx("div", { style: { position: "absolute" } }, "hello"))],
    ["stacked", page({}, box(), box())],
    ["margin", page({}, box({ marginTop: 30 }))],
  ]) {
    const layers = layersOf(tree);
    assert.equal(layers.length, 1, name);
    assert.equal(layers[0].fullScreen, true, name);
  }
  const stack = layersOf(page({ overflow: "hidden" }, jsx("div", {}, box(), box())));
  assert.equal(stack.length, 1, "two boxes in a plain wrapper keep their order");

  const split = layersOf(page({ fontFamily: "Inter", overflow: "hidden" }, box({ position: "absolute", left: 40, top: 20 }), box({ position: "absolute", left: 90, top: 60 })));
  assert.deepEqual(split.map((l) => [l.posX, l.posY]), [[40, 20], [90, 60]], "absolute children still split for speed");
});
