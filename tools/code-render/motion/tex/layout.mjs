import { liteAdaptor } from "mathjax-full/js/adaptors/liteAdaptor.js";
import { RegisterHTMLHandler } from "mathjax-full/js/handlers/html.js";
import { TeX } from "mathjax-full/js/input/tex.js";
import { Configuration } from "mathjax-full/js/input/tex/Configuration.js";
import HtmlMethods from "mathjax-full/js/input/tex/html/HtmlMethods.js";
import { CommandMap } from "mathjax-full/js/input/tex/SymbolMap.js";
import "mathjax-full/js/input/tex/ams/AmsConfiguration.js";
import { mathjax } from "mathjax-full/js/mathjax.js";
import { SVG } from "mathjax-full/js/output/svg.js";
import { markParts } from "./isolate.mjs";
import { identity, multiply, svgMatrix, translate } from "./matrix.mjs";

const adaptor = liteAdaptor();
const cache = new Map();
let engine;

class TexSyntaxError extends TypeError {}

function convert(source, display) {
  if (!engine) {
    RegisterHTMLHandler(adaptor);
    // Only register the private marker, not the HTML package's links or styles.
    new CommandMap("plastic-parts", { plasticpart: "Class" }, HtmlMethods.default ?? HtmlMethods);
    Configuration.create("plastic-parts", { handler: { macro: ["plastic-parts"] } });
    const input = new TeX({ packages: ["base", "ams", "plastic-parts"],
      formatError: (_input, error) => { throw new TexSyntaxError(`invalid TeX: ${error.message}`); } });
    engine = { input, document: mathjax.document("", { InputJax: input, OutputJax: new SVG({ fontCache: "none" }) }) };
  }
  engine.input.reset();
  return adaptor.firstChild(engine.document.convert(source, { display }));
}

function viewBox(node) {
  const raw = adaptor.getAttribute(node, "viewBox");
  const box = raw?.trim().split(/[ ,]+/).map(Number);
  if (box?.length !== 4 || !box.every(Number.isFinite)) {
    throw new TypeError("Tex requires a fixed-size equation; use an untagged equation without full-width alignment");
  }
  return box;
}

function collect(svg, origin, labels) {
  const parts = [];
  const attr = (node, name) => adaptor.getAttribute(node, name);
  const num = (node, name) => Number(attr(node, name) ?? 0);
  function visit(node, parent, group) {
    const kind = adaptor.kind(node);
    const transform = Object.freeze(multiply(parent, svgMatrix(attr(node, "transform"))));
    if (kind === "g") {
      const marker = attr(node, "class")?.match(/(?:^|\s)plastic-part-(\d+)(?=\s|$)/);
      if (marker && labels[Number(marker[1])] !== undefined && !group) {
        group = { key: `tex:${labels[Number(marker[1])]}`, glyphs: [] };
        parts.push(group);
      }
      for (const child of adaptor.childNodes(node)) visit(child, transform, group);
      return;
    }
    let art;
    if (kind === "svg") {
      const x = num(node, "x"), y = num(node, "y"), width = num(node, "width"), height = num(node, "height");
      const children = collect(node, identity, []).flatMap(part => part.glyphs);
      art = { kind, x, y, width, height, viewBox: viewBox(node).join(" "), children: Object.freeze(children) };
    } else {
      let d;
      const tableRule = attr(node, "data-frame") || attr(node, "data-line");
      const weight = Number(attr(node, "stroke-width") ?? attr(node, "stroke-thickness") ?? (tableRule ? 70 : 0));
      if (kind === "path") d = attr(node, "d");
      else if (kind === "rect" && !attr(node, "data-hitbox")) {
        const x = num(node, "x"), y = num(node, "y"), w = num(node, "width"), h = num(node, "height");
        d = `M${x},${y}h${w}v${h}h${-w}Z`;
      } else if (kind === "line") {
        d = `M${num(node, "x1")},${num(node, "y1")}L${num(node, "x2")},${num(node, "y2")}`;
      } else if (kind === "text" && adaptor.textContent(node)) {
        throw new TypeError(`Tex glyph has no bundled outline: ${adaptor.textContent(node)}`);
      } else if (kind === "text" || kind === "title") return;
      else throw new TypeError(`unsupported MathJax SVG element: ${kind}`);
      if (!d) return;
      art = { kind: "path", d, weight };
    }
    const key = JSON.stringify(art);
    const glyph = Object.freeze({ art: Object.freeze(art), key, transform });
    if (group) group.glyphs.push(glyph);
    else parts.push({ key: `glyph:${key}`, glyphs: [glyph] });
  }
  for (const node of adaptor.childNodes(svg)) visit(node, origin, null);
  return Object.freeze(parts.filter(part => part.glyphs.length).map(({ key, glyphs }) =>
    Object.freeze({ key, glyphs: Object.freeze(glyphs) })));
}

export function equation(tex, display, isolate) {
  const key = JSON.stringify([tex, display, isolate]);
  if (cache.has(key)) return cache.get(key);
  let { source, labels } = markParts(tex, isolate);
  let svg;
  try {
    svg = convert(source, display);
  } catch (error) {
    if (!isolate.length || !(error instanceof TexSyntaxError)) throw error;
    // TeX commands such as \frac read one token unless the argument has braces.
    ({ source, labels } = markParts(tex, isolate, true));
    svg = convert(source, display);
  }
  const [x, y, width, height] = viewBox(svg);
  const parts = collect(svg, translate(-x - width / 2, -y - height / 2), labels);
  const model = Object.freeze({ width, height, parts, glyphs: Object.freeze(parts.flatMap(part => part.glyphs)) });
  if (cache.size >= 128) cache.delete(cache.keys().next().value);
  cache.set(key, model);
  return model;
}
