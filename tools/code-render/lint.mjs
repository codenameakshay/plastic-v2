import { readFileSync, realpathSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { parse } from "@babel/parser";
import { exactHostProps, exactHostTags } from "./runtime/core.js";
import { LEGACY_SCOPE } from "../format-ids.mjs";

// Static lint for code graphics, following the reference editor's `docs code` rule table.
// lint(source) returns formatted findings: "[<rule>] <message> (<line>:<col>)".

const IMPORTS = {
  three: { rule: null },
  react: { rule: "unsupported-react-api", allow: ["Fragment"] },
  "@react-three/fiber": { rule: "unsupported-r3f-api", allow: ["Canvas"] },
  "@plastic/lottie": { rule: "unsupported-lottie-api", allow: ["Lottie"] },
  "@plastic/p5": { rule: "unsupported-p5-api", allow: ["Sketch"] },
  // Graphics imported from bundles keep their original package scope.
  [`${LEGACY_SCOPE}/lottie`]: { rule: "unsupported-lottie-api", allow: ["Lottie"] },
  [`${LEGACY_SCOPE}/p5`]: { rule: "unsupported-p5-api", allow: ["Sketch"] },
  "plastic/motion": {
    rule: "unsupported-motion-api",
    allow: ["Circle", "Rect", "Line", "Arrow", "Path", "Dot", "Text", "camera",
      "Axes", "Plot", "LineChart", "BarChart", "AreaChart", "BarRace", "ChartTo", "Counter", "CountTo",
      "CurveDot", "MoveAlongPath", "TangentLine", "SecantLine", "SecantToTangent",
      "Create", "FadeIn", "FadeOut", "GrowFrom", "Indicate", "MoveTo", "Rotate", "Transform",
      "timeline", "step", "seq", "parallel", "together", "stagger", "easings", "Scene",
      "CodeBlock", "codeBlock", "TypeOn", "Focus", "Dim", "ScrollTo", "Callout", "MorphCode",
      "Tex", "Write", "TransformMatchingTex", "Morph", "MotionBlur", "WriteOn", "writeOnPen"],
  },
};

const ALLOWED_GLOBALS = new Set(
  (
    "Math Number String Boolean BigInt Object Array JSON RegExp Map Set WeakMap WeakSet Symbol Error TypeError RangeError " +
    "parseInt parseFloat isFinite isNaN ArrayBuffer DataView Int8Array Uint8Array Uint8ClampedArray Int16Array Uint16Array " +
    "Int32Array Uint32Array Float16Array Float32Array Float64Array BigInt64Array BigUint64Array undefined NaN Infinity"
  ).split(" "),
);
const BLOCKED_GLOBALS = new Set(
  (
    "Date window document performance setTimeout setInterval setImmediate clearTimeout clearInterval clearImmediate " +
    "requestAnimationFrame cancelAnimationFrame queueMicrotask fetch crypto Function eval require globalThis self"
  ).split(" "),
);
const OS_FONTS = /^(-apple-system|system-ui|blinkmacsystemfont|segoe ui|helvetica neue|ui-[a-z-]+)$/;
const GENERIC_FONTS = /^(serif|sans-serif|monospace|cursive|fantasy|emoji|math|fangsong)$/;
const TIMED_KEYS = /^(animation|transition)([A-Z]\w*|-[\w-]+)?$/;
const FORBIDDEN_POOLS = ["constructor", "prototype", "__proto__"];
const MUTATORS = new Set(["assign", "defineProperty", "defineProperties", "setPrototypeOf"]);
const SKIP_KEYS = new Set([
  "loc", "start", "end", "range", "extra", "leadingComments", "trailingComments", "innerComments",
  "typeAnnotation", "returnType", "typeParameters", "typeArguments", "superTypeParameters", "implements",
]);
const TS_EXPR = new Set(["TSAsExpression", "TSSatisfiesExpression", "TSNonNullExpression", "TSTypeAssertion", "TSInstantiationExpression"]);

const nameOf = (n) => (!n ? undefined : n.type === "Identifier" || n.type === "JSXIdentifier" ? n.name : n.type === "StringLiteral" ? n.value : undefined);
const propName = (m) => (m.computed ? (m.property.type === "StringLiteral" ? m.property.value : undefined) : nameOf(m.property));
const isNode = (v) => v && typeof v === "object" && typeof v.type === "string";
const isFn = (n) => n.type === "FunctionDeclaration" || n.type === "FunctionExpression" || n.type === "ArrowFunctionExpression" || n.type === "ObjectMethod" || n.type === "ClassMethod";

function* kids(node) {
  if (TS_EXPR.has(node.type)) return void (yield ["expression", node.expression]);
  if (node.type.startsWith("TS")) return;
  for (const key of Object.keys(node)) {
    if (SKIP_KEYS.has(key)) continue;
    const v = node[key];
    if (Array.isArray(v)) for (const c of v) if (isNode(c)) yield [key, c];
    if (isNode(v)) yield [key, v];
  }
}

function walk(node, parent, key, fn) {
  if (fn(node, parent, key) === false) return;
  for (const [k, c] of kids(node)) walk(c, node, k, fn);
}

function patternNames(p, out) {
  if (!p) return;
  switch (p.type) {
    case "Identifier": out.add(p.name); break;
    case "ObjectPattern": p.properties.forEach((q) => patternNames(q.type === "RestElement" ? q.argument : q.value, out)); break;
    case "ArrayPattern": p.elements.forEach((q) => patternNames(q, out)); break;
    case "AssignmentPattern": patternNames(p.left, out); break;
    case "RestElement": patternNames(p.argument, out); break;
    case "TSParameterProperty": patternNames(p.parameter, out); break;
  }
}

// A positive proof for inert DOM graphics, not a list of known animation APIs.
// Imports, calls, unknown props, arbitrary CSS, and any way to observe the
// whole input object stay on the frame-by-frame path.
const STATIC_TAGS = new Set("div span p strong em b i small br".split(" "));
const STATIC_STYLES = new Set((
  "width height minWidth minHeight maxWidth maxHeight position top right bottom left inset zIndex " +
  "display boxSizing overflow opacity color background backgroundColor border borderColor borderWidth " +
  "borderStyle borderRadius margin marginTop marginRight marginBottom marginLeft padding paddingTop " +
  "paddingRight paddingBottom paddingLeft gap alignItems justifyContent flexDirection flex flexWrap " +
  "fontFamily fontSize fontWeight fontStyle lineHeight letterSpacing textAlign whiteSpace"
).split(" "));
// Excludes CSS functions (including url(), var(), and random()), escapes, and declarations.
const STATIC_CSS = /^[a-z0-9 #.,%+-]*$/i;

function provesTimeInvariant(program) {
  const bindings = new Set();
  const code = program.body.filter((n) => n.type !== "TSTypeAliasDeclaration" && n.type !== "TSInterfaceDeclaration");
  if (code.length !== 1 || code[0].type !== "ExportDefaultDeclaration") return false;
  const { params, body } = code[0].declaration;
  const input = params?.[0];
  if (!input) return false;
  if (input.type === "ObjectPattern") {
    for (const p of input.properties) {
      if (p.type !== "ObjectProperty" || p.computed || !["width", "height"].includes(nameOf(p.key)) || p.value.type !== "Identifier") return false;
      bindings.add(p.value.name);
    }
  } else if (input.type !== "Identifier") {
    return false;
  }
  const value = (n) => {
    if (!n) return false;
    if (TS_EXPR.has(n.type)) return value(n.expression);
    switch (n.type) {
      case "StringLiteral": return STATIC_CSS.test(n.value);
      case "NumericLiteral": case "BooleanLiteral": case "NullLiteral": return true;
      case "Identifier": return bindings.has(n.name);
      case "MemberExpression": return input.type === "Identifier" && !bindings.has(input.name)
        && n.object.type === "Identifier" && n.object.name === input.name && ["width", "height"].includes(propName(n));
      default: return false;
    }
  };
  const tree = (n) => {
    if (!n) return false;
    if (TS_EXPR.has(n.type)) return tree(n.expression);
    switch (n.type) {
      case "JSXFragment": return n.children.every(tree);
      case "JSXElement":
        return STATIC_TAGS.has(nameOf(n.openingElement.name)) &&
          n.openingElement.attributes.every((a) =>
            a.type === "JSXAttribute" && nameOf(a.name) === "style" &&
            a.value?.type === "JSXExpressionContainer" && a.value.expression.type === "ObjectExpression" &&
            a.value.expression.properties.every((p) =>
              p.type === "ObjectProperty" && !p.computed && STATIC_STYLES.has(nameOf(p.key)) && value(p.value))) &&
          n.children.every(tree);
      case "JSXText": case "JSXEmptyExpression": return true;
      case "JSXExpressionContainer": return tree(n.expression);
      case "StringLiteral": return true; // React escapes text.
      default: return value(n);
    }
  };
  if (body.type !== "BlockStatement") return tree(body);
  for (const [i, stmt] of body.body.entries()) {
    if (stmt.type === "ReturnStatement") return i === body.body.length - 1 && tree(stmt.argument);
    if (stmt.type !== "VariableDeclaration" || stmt.kind !== "const") return false;
    for (const { id, init } of stmt.declarations) {
      if (id.type !== "Identifier" || id.name === input.name || !value(init)) return false;
      bindings.add(id.name);
    }
  }
  return false;
}

const EXACT_METHODS = new Set((
  "abs acos asin atan atan2 ceil cos exp floor hypot log log10 max min pow round sign sin sqrt tan trunc " +
  "at concat every filter find findIndex flatMap forEach from includes indexOf isArray join map padEnd padStart " +
  "pop push reduce replace replaceAll reverse shift slice some sort split toFixed toLowerCase toString toUpperCase unshift"
).split(" "));

// The time-varying case needs both this source proof and exact comparison of
// two resolved trees. For example, an opaque input object or a custom JSX
// factory cannot use this path just because one sampled tree looks static.
function canCompareDrawInputs(program) {
  const code = program.body.filter((n) => n.type !== "TSTypeAliasDeclaration" && n.type !== "TSInterfaceDeclaration");
  if (code.length !== 1 || code[0].type !== "ExportDefaultDeclaration") return false;
  const [input] = code[0].declaration.params ?? [];
  if (input?.type !== "ObjectPattern" || !input.properties.some((p) => ["time", "frame"].includes(nameOf(p.key))) ||
      !input.properties.every((p) => p.type === "ObjectProperty" && !p.computed &&
        ["time", "frame", "fps", "width", "height"].includes(nameOf(p.key)) && p.value.type === "Identifier")) return false;
  let safe = true;
  walk(code[0].declaration.body, null, null, (node) => {
    // The generic walker skips TS declaration internals. Some declarations
    // still emit JavaScript (for example, enum initializers).
    if (node.type.startsWith("TS") && !TS_EXPR.has(node.type)) {
      safe = false;
      return false;
    }
    switch (node.type) {
      case "JSXOpeningElement":
        safe &&= exactHostTags.has(nameOf(node.name)) && node.attributes.every((a) =>
          a.type === "JSXAttribute" && exactHostProps.has(nameOf(a.name)));
        break;
      case "ThisExpression": case "MetaProperty": case "TaggedTemplateExpression":
      case "NewExpression": case "ObjectMethod": case "ClassExpression": case "ClassDeclaration":
        safe = false;
        break;
      case "Identifier":
        if (["arguments", "Object", "Symbol"].includes(node.name) || node.name.startsWith("__plastic")) safe = false;
        break;
      case "OptionalCallExpression": case "CallExpression": {
        const callee = node.callee;
        safe &&= callee.type === "Identifier" || callee.type === "ArrowFunctionExpression" ||
          ((callee.type === "MemberExpression" || callee.type === "OptionalMemberExpression") && EXACT_METHODS.has(propName(callee)));
        break;
      }
    }
    return safe;
  });
  return safe;
}

export function lint(source) {
  return analyze(source).findings;
}

export function analyze(source, { proveDrawInputs = false } = {}) {
  const findings = [];
  const add = (rule, message, node) => {
    const at = node?.loc?.start ?? { line: 1, column: 0 };
    findings.push({ rule, message, line: at.line, col: at.column + 1 });
  };

  let ast;
  try {
    ast = parse(source, { sourceType: "module", plugins: ["jsx", "typescript"] });
  } catch (err) {
    const at = err.loc ?? { line: 1, column: 0 };
    return { findings: [`[syntax-error] ${String(err.message).replace(/\s*\(\d+:\d+\)\s*$/, "")} (${at.line}:${at.column + 1})`], timeInvariant: false };
  }
  const program = ast.program;

  // Imports and module scope.
  const jsxOk = new Set();
  const typeOnly = new Set();
  const threeLocals = new Map();
  let defaults = 0;
  for (const stmt of program.body) {
    switch (stmt.type) {
      case "ImportDeclaration": {
        const mod = IMPORTS[stmt.source.value];
        if (!mod) { add("unsupported-import", `import of '${stmt.source.value}' is not allowed; use ${Object.keys(IMPORTS).join(", ")}`, stmt); break; }
        const motion = stmt.source.value === "plastic/motion";
        const unsupported = (imported, node) => add(mod.rule, `'${imported}' from '${stmt.source.value}' is not available; only ${mod.allow.join(", ")} can be imported`, node);
        if (motion && !stmt.specifiers.length) unsupported("side-effect import", stmt);
        for (const s of stmt.specifiers) {
          const typed = stmt.importKind === "type" || s.importKind === "type";
          const imported = s.type === "ImportSpecifier" ? nameOf(s.imported) : s.type === "ImportDefaultSpecifier" ? "default" : "*";
          if ((motion || !typed) && mod.rule && !mod.allow.includes(imported)) {
            unsupported(imported, s);
          } else if (typed) {
            typeOnly.add(s.local.name);
          } else if (mod.rule) {
            jsxOk.add(s.local.name);
          } else threeLocals.set(s.local.name, imported);
        }
        break;
      }
      case "ExportDefaultDeclaration": {
        defaults++;
        const d = stmt.declaration;
        const fn = d.type === "FunctionDeclaration" || d.type === "FunctionExpression" || d.type === "ArrowFunctionExpression";
        if (!fn) add("composition-contract", "the default export must be a function taking one input object", stmt);
        else if (d.params.length !== 1 || d.params[0].type === "RestElement") add("composition-contract", "the default function must take a single input object", d);
        else if (d.generator) add("composition-contract", "the default function cannot be a generator", d);
        break;
      }
      case "TSTypeAliasDeclaration":
      case "TSInterfaceDeclaration": break;
      case "ExportNamedDeclaration":
        if (stmt.exportKind !== "type") add("composition-contract", "named exports are not allowed; export only the default function", stmt);
        break;
      case "VariableDeclaration":
        add("persistent-state", `module-scope ${stmt.kind} persists between frames; move it inside the function`, stmt);
        break;
      default:
        add("composition-contract", "module scope holds only imports, type declarations and the default export", stmt);
    }
  }
  if (defaults !== 1) add("composition-contract", `expected exactly one default export, found ${defaults}`, program.body[0]);

  // Every name bound anywhere; scoping is deliberately flat.
  const declared = new Set([...jsxOk, ...typeOnly, ...threeLocals.keys()]);
  walk(program, null, null, (n) => {
    if (n.type === "VariableDeclarator") patternNames(n.id, declared);
    else if (isFn(n)) { n.params.forEach((p) => patternNames(p, declared)); if (n.id) declared.add(n.id.name); }
    else if ((n.type === "ClassDeclaration" || n.type === "ClassExpression") && n.id) declared.add(n.id.name);
    else if (n.type === "CatchClause") patternNames(n.param, declared);
  });

  const skipIds = new Set();
  const threeMember = (node) => {
    while (node?.type === "MemberExpression" || node?.type === "OptionalMemberExpression") node = node.object;
    return node?.type === "Identifier" && threeLocals.has(node.name);
  };
  const scopes = new WeakMap();
  const arrayGlobals = new Set([...ALLOWED_GLOBALS].filter((g) => /^([A-Z][A-Za-z0-9]*)?Array$/.test(g)));
  const isBuiltinArray = (node) => node?.type === "Identifier" && arrayGlobals.has(node.name) && !declared.has(node.name);
  const buildsArray = (node) => {
    if (node?.type === "ArrayExpression") return true;
    if (node?.type === "NewExpression") return isBuiltinArray(node.callee);
    const callee = node?.type === "CallExpression" && node.callee.type === "MemberExpression" && !node.callee.computed ? node.callee : null;
    if (callee?.property.name === "fill") return buildsArray(callee.object);
    return callee?.property.name === "from" && isBuiltinArray(callee.object);
  };
  // A literal, `new X()`, `new Array(n).fill(v)` and `Array.from(...)` each give a new value.
  const buildsValue = (node) =>
    ["ObjectExpression", "ArrayExpression", "NewExpression"].includes(node?.type) || buildsArray(node);
  const bindScopes = (node, scope = null) => {
    if (isFn(node) || node.type === "BlockStatement" || node.type === "CatchClause") {
      scope = { parent: scope, fresh: new Set(), bound: new Set() };
      if (isFn(node)) node.params.forEach((p) => patternNames(p, scope.bound));
      if (node.type === "CatchClause") patternNames(node.param, scope.bound);
    }
    scopes.set(node, scope);
    if (node.type === "VariableDeclaration" && scope) {
      for (const {id, init} of node.declarations) {
        patternNames(id, scope.bound);
        if (node.kind === "const" && id.type === "Identifier" && buildsValue(init)) scope.fresh.add(id.name);
      }
    }
    for (const [, child] of kids(node)) bindScopes(child, scope);
  };
  bindScopes(program);
  // Only mutate values constructed in this invocation, not input properties or aliases.
  const freshObject = (node) => {
    if (!node) return false;
    if (buildsValue(node)) return true;
    if (node.type !== "Identifier") return false;
    for (let scope = scopes.get(node); scope; scope = scope.parent) {
      if (scope.bound.has(node.name)) return scope.fresh.has(node.name);
    }
    return false;
  };
  const checkKey = (fnNode) => {
    // Elements returned from a list callback need a key.
    const out = [];
    const body = fnNode.body;
    const collect = (e) => {
      if (!e) return;
      if (e.type === "ConditionalExpression") { collect(e.consequent); collect(e.alternate); }
      else if (e.type === "LogicalExpression") collect(e.right);
      else if (e.type === "JSXElement" || e.type === "JSXFragment") out.push(e);
    };
    if (body.type !== "BlockStatement") collect(body);
    else walk(body, null, null, (n) => {
      if (n !== body && isFn(n)) return false;
      if (n.type === "ReturnStatement") collect(n.argument);
    });
    out.forEach(unkeyed);
  };
  const unkeyed = (e) => {
    if (e.type === "JSXFragment") return add("unstable-object-identity", "a shorthand fragment in a list cannot take a key; use <Fragment key={...}>", e);
    if (!e.openingElement.attributes.some((a) => a.type === "JSXAttribute" && nameOf(a.name) === "key")) {
      add("unstable-object-identity", "elements built in an array need a key (key={i} or a key from the data)", e);
    }
  };
  const fontCheck = (value, node) => {
    if (!value) return;
    const str = value.type === "StringLiteral" ? value.value : value.type === "TemplateLiteral" && !value.expressions.length ? value.quasis[0].value.cooked : null;
    if (str == null) return;
    const families = str.split(",").map((f) => f.trim().replace(/^['"]|['"]$/g, "").toLowerCase());
    if (families.some((f) => OS_FONTS.test(f))) add("nondeterministic-font", `font stack '${str}' uses an OS font that draws differently on every machine; use 'Inter, sans-serif'`, node);
    else if (GENERIC_FONTS.test(families[0] ?? "")) add("nondeterministic-font", `font stack '${str}' leads with a generic family; lead with 'Inter'`, node);
  };
  const initializers = new Map();
  const resourceStrings = new WeakSet();
  walk(program, null, null, (n) => {
    if (n.type === "VariableDeclarator" && n.id.type === "Identifier") initializers.set(n.id.name, n.init);
  });
  const markResource = (node, seen = new Set()) => {
    if (!node || seen.has(node)) return;
    seen.add(node);
    if (node.type === "Identifier") markResource(initializers.get(node.name), seen);
    if (node.type === "StringLiteral" || node.type === "TemplateLiteral") resourceStrings.add(node);
    for (const [, child] of kids(node)) markResource(child, seen);
  };
  walk(program, null, null, (n) => {
    if (n.type === "JSXAttribute" && ["src", "srcSet", "href", "xlinkHref", "poster", "style"].includes(nameOf(n.name))) markResource(n.value);
  });
  const stringCheck = (n, parent) => {
    let text;
    if (n.type === "StringLiteral") text = n.value;
    else if (n.type === "TemplateLiteral") text = n.quasis.map((q) => q.value.cooked ?? "").join("");
    else return;
    const whole = n.type === "StringLiteral" || !n.expressions.length;
    if (/@keyframes/.test(text)) add("self-timed-animation", "@keyframes animates by itself; interpolate the style from time", n);
    if (!whole) return;
    const attr = parent?.type === "JSXAttribute" ? nameOf(parent.name) : null;
    if (attr && /^xmlns/.test(attr)) return;
    if (resourceStrings.has(n) && (/^\s*(https?:\/\/|blob:|data:)\S*\s*$/i.test(text) || /url\(\s*(?!['"]?#)/i.test(text))) {
      add("external-asset", "external URLs are unavailable; declare project media in assets and use assets.name.url", n);
    }
  };

  walk(program, null, null, (n, parent, key) => {
    if (n.type === "ImportDeclaration" || n.type === "TSTypeAliasDeclaration" || n.type === "TSInterfaceDeclaration") return false;

    if (isFn(n) && n.async) add("async-code", "async functions are not allowed; compute synchronously", n);
    if (n.type === "AwaitExpression" || (n.type === "ForOfStatement" && n.await)) add("async-code", "await is not allowed; compute synchronously", n);

    if (n.type === "Identifier" || n.type === "JSXIdentifier") {
      if (n.name.startsWith("__plastic")) add("runtime-owned-name", `'${n.name}' is reserved by the renderer; rename it`, n);
    }

    if (n.type === "Identifier") {
      const nonRef =
        ((parent?.type === "MemberExpression" || parent?.type === "OptionalMemberExpression") && key === "property" && !parent.computed) ||
        ((parent?.type === "ObjectProperty" || parent?.type === "ObjectMethod" || parent?.type === "ClassMethod" || parent?.type === "ClassProperty") && key === "key" && !parent.computed) ||
        ((parent?.type === "LabeledStatement" || parent?.type === "BreakStatement" || parent?.type === "ContinueStatement") && key === "label") ||
        parent?.type === "MetaProperty";
      if (!nonRef && !skipIds.has(n) && !declared.has(n.name) && !ALLOWED_GLOBALS.has(n.name)) {
        if (BLOCKED_GLOBALS.has(n.name)) add("blocked-global", `'${n.name}' is not available; derive the value from time`, n);
        else add("unsupported-global", `'${n.name}' is not defined in a code graphic; compute it yourself or drop it`, n);
      }
      const imported = threeLocals.get(n.name);
      if (!nonRef && !skipIds.has(n) && imported && (imported === "Clock" || imported === "AnimationMixer" || /Loader$/.test(imported))) {
        add("nondeterministic-three-api", `THREE.${imported} is nondeterministic; derive motion from time`, n);
      }
    }

    if (n.type === "NewExpression") {
      const c = n.callee;
      const cname = c.type === "Identifier" ? threeLocals.get(c.name) : c.type === "MemberExpression" && threeMember(c) ? propName(c) : undefined;
      if (c.type === "Identifier" && (c.name === "Date" || c.name === "Function")) {
        add("blocked-constructor", `new ${c.name}() is not available; derive the value from time`, n);
        skipIds.add(c);
      } else if (cname === "Clock" || /Loader$/.test(cname ?? "")) {
        add("blocked-constructor", `new ${cname}() is not available; derive the value from time`, n);
        skipIds.add(c);
        if (c.type === "MemberExpression") skipIds.add(c.property);
      }
    }

    if (n.type === "MemberExpression" || n.type === "OptionalMemberExpression") {
      const p = propName(n);
      if (FORBIDDEN_POOLS.includes(p)) add("escape-hatch", `access to '${p}' is not allowed`, n.property);
      else if (p === "random" && n.object.type === "Identifier" && n.object.name === "Math") add("nondeterministic-random", "Math.random() is nondeterministic; use THREE.MathUtils.seededRandom(seed) with a literal seed", n);
      else if (threeMember(n) && (p === "generateUUID" || /^rand(Int|Float|FloatSpread)$/.test(p ?? "") || p === "AnimationMixer")) add("nondeterministic-three-api", `${p} is nondeterministic; derive motion from time`, n.property);
      else if (threeMember(n) && (p === "Clock" || /Loader$/.test(p ?? "")) && !skipIds.has(n.property)) add("nondeterministic-three-api", `THREE.${p} is nondeterministic; derive motion from time`, n.property);
    }

    if (n.type === "CallExpression" || n.type === "OptionalCallExpression") {
      const c = n.callee;
      const cname = c.type === "Identifier" ? c.name : c.type === "MemberExpression" ? propName(c) : undefined;
      if (c.type === "Import") add("unsupported-import", "dynamic import() is not allowed", n);
      if (cname === "seededRandom" && n.arguments.length === 0) add("nondeterministic-random", "seededRandom() needs a literal seed", n);
      if (/^use[A-Z0-9]/.test(cname ?? "")) add("persistent-state", `hook '${cname}' keeps state between frames; build every value inside the function`, n);
      if (c.type === "MemberExpression" && c.object.type === "Identifier" && c.object.name === "Object" && MUTATORS.has(cname) && !freshObject(n.arguments[0])) {
        add("persistent-state", `Object.${cname} mutates shared state; build every value fresh`, n);
      }
      if (c.type === "MemberExpression" && (cname === "map" || cname === "flatMap") && n.arguments[0] && isFn(n.arguments[0])) checkKey(n.arguments[0]);
      if (c.type === "MemberExpression" && c.object.name === "Array" && cname === "from" && n.arguments[1] && isFn(n.arguments[1])) checkKey(n.arguments[1]);
    }
    if (n.type === "ImportExpression") add("unsupported-import", "dynamic import() is not allowed", n);

    if (n.type === "AssignmentExpression" && (n.left.type === "MemberExpression" || n.left.type === "OptionalMemberExpression") && !freshObject(n.left.object)) add("persistent-state", "property assignment mutates shared state; build every value fresh", n);
    if (n.type === "UpdateExpression" && n.argument.type === "MemberExpression" && !freshObject(n.argument.object)) add("persistent-state", "property update mutates shared state; build every value fresh", n);
    if (n.type === "UnaryExpression" && n.operator === "delete" && !(n.argument.type === "MemberExpression" && freshObject(n.argument.object))) add("persistent-state", "delete mutates shared state; build every value fresh", n);

    if (n.type === "ArrayExpression") n.elements.forEach((e) => e && (e.type === "JSXElement" || e.type === "JSXFragment") && unkeyed(e));

    if (n.type === "ObjectProperty" || n.type === "ObjectMethod") {
      const k = nameOf(n.key);
      if (k && !n.computed) {
        if (TIMED_KEYS.test(k)) add("self-timed-animation", `CSS '${k}' runs on its own clock; interpolate the style from time`, n.key);
        if (k === "fontFamily" || k === "font-family") fontCheck(n.value, n.value);
      }
    }

    if (n.type === "JSXAttribute") {
      const a = nameOf(n.name) ?? "";
      if (a === "ref" || /^on[A-Z]/.test(a)) add("persistent-state", `'${a}' attaches runtime behavior; graphics are pure functions of time`, n);
      if (a === "__plasticSourceIdentity") add("runtime-owned-prop", `'${a}' is owned by the renderer; remove it`, n);
      if (a === "fontFamily") fontCheck(n.value?.type === "JSXExpressionContainer" ? n.value.expression : n.value, n);
    }

    if (n.type === "JSXOpeningElement") {
      const nm = n.name;
      if (nm.type === "JSXIdentifier") {
        if (/^[A-Z]/.test(nm.name)) {
          if (typeOnly.has(nm.name)) add("composition-contract", `<${nm.name}> is imported type-only and cannot be used as a component`, nm);
          else if (!jsxOk.has(nm.name)) add("composition-contract", `unknown component <${nm.name}>; only Canvas, Lottie, Sketch and Fragment are available`, nm);
        }
        if (nm.name === "primitive") add("unstable-object-identity", "<primitive> shares object identity between frames", nm);
        if (nm.name === "Canvas" || jsxOk.has(nm.name)) {
          for (const a of n.attributes) {
            const an = a.type === "JSXAttribute" ? nameOf(a.name) : null;
            if (an === "frameloop" || an === "dpr") add("runtime-owned-prop", `'${an}' on Canvas is owned by the renderer; remove it`, a);
          }
        }
      } else if (nm.type === "JSXMemberExpression") add("composition-contract", "member-expression components are not available", nm);
    }

    if (n.type === "StringLiteral" || n.type === "TemplateLiteral") stringCheck(n, parent);
  });

  const seen = new Set();
  const formatted = findings
    .sort((a, b) => a.line - b.line || a.col - b.col)
    .filter((f) => !seen.has((f.k = `${f.rule}|${f.line}|${f.col}`)) && seen.add(f.k))
    .map((f) => `[${f.rule}] ${f.message} (${f.line}:${f.col})`);
  // esbuild can replace JSX with a different factory or runtime via comments,
  // even when every node in the parsed tree looks inert.
  const customJsx = ast.comments.some((comment) => comment.value.includes("@jsx"));
  const proofAllowed = formatted.length === 0 && !customJsx;
  return {
    findings: formatted,
    timeInvariant: proofAllowed && provesTimeInvariant(program),
    ...(proveDrawInputs && { drawInputsComparable: proofAllowed && canCompareDrawInputs(program) }),
  };
}

// Compare real paths: run through a symlink (e.g. /tmp -> /private/tmp) the two spellings differ and the lint would
// silently never run.
const isMain = (() => {
  try {
    return realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url));
  } catch {
    return false;
  }
})();
if (isMain && process.argv[2] === "--time-invariant") {
  const sources = JSON.parse(readFileSync(0, "utf8"));
  console.log(JSON.stringify(sources.map((source) => analyze(source).timeInvariant)));
} else if (isMain) {
  const out = lint(readFileSync(process.argv[2], "utf8"));
  console.log(out.join("\n") || "ok");
  process.exit(out.length ? 1 : 0);
}
