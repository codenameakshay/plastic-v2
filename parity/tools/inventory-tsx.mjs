import { createHash } from "node:crypto";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { BUNDLE_EXT } from "../../tools/format-ids.mjs";
import { add, ast, entries, location, obligation, read, save, walk } from "./inventory-lib.mjs";

const [resources, asar, accounts, output] = process.argv.slice(2);
if (!output) throw new Error("Usage: node inventory-tsx.mjs RESOURCES ASAR_DIR ACCOUNTS_DIR OUTPUT_DIR");
const owner = "crates/plastic-core/src/tsx.rs";
const rows = new Map();
const types = new Map();
const docRef = "cli/commands/source.md";
const doc = read(join(resources, docRef));
const parserFiles = ["dist/main.js", "dist/library-worker.js"].map((ref) => [ref, read(join(asar, ref))]);

const core = (name) => ({ kind: "unit", id: "cargo:plastic-core::lib::tsx::tests::" + name });
const roundtrip = core("tsx_roundtrip_every_kind_and_residual_fields");
const decoration = {
  "tsx.clip.autoReframe": { status: "partial", notes: "Round-14 slot comparison covers preserved imported framing, not every source-apply auto-reframe trigger.",
    verifiers: [{ kind: "golden", id: "cargo:plastic-core::lib::bundle::tests::auto_reframe_on_a_layout_bound_clip_keeps_the_baked_framing_without_blocking_export" },
      { kind: "contract", id: "cargo:plastic-cli::reframe_relative_paths::reframe_uses_slot_cover_and_keeps_full_canvas_cover_for_other_clips" }] },
  "tsx.timeline.aspect": { status: "verified", notes: "Checks aspect edits without losing the current frame rate.",
    verifiers: [core("tsx_aspect_edits_keep_current_frame_rate")] },
  "tsx.code.codeComposition.assets": { status: "verified", notes: "Round-trips object media references with in and loop.",
    verifiers: [core("tsx_roundtrip_code_object_asset")] },
  "tsx.shader.shaderComposition.template": { status: "verified", notes: "Loads the named shader and applies parameter overrides.",
    verifiers: [core("shader_template_applies_manifest_params_and_validates_controls")] },
  "tsx.shader.shaderComposition.params": { status: "verified", notes: "Applies manifest defaults plus authored overrides and checks the result.",
    verifiers: [core("shader_template_applies_manifest_params_and_validates_controls")] },
  "tsx.track.kind.layout": { status: "partial", notes: "Round-14 comparison and round-trip for shipped layout structure; not every editor preset.",
    verifiers: [{ kind: "golden", id: "cargo:plastic-core::lib::bundle::tests::camera_screen_layout_imports_and_round_trips_through_source" },
      { kind: "golden", id: "cargo:plastic-core::lib::bundle::tests::layout_cuts_follow_slot_geometry_and_adjacent_zoom_windows_share_a_midpoint" }] },
};
const common = new Set(["clip", "image", "audio", "text", "caption", "code", "adjustment", "shader"]);
const layoutFields = new Set(["layoutPresetId", "layoutSlots", "zoomScale", "zoomCenterX", "zoomCenterY", "zoomEaseDuration"]);

function typedMapping(id) {
  if (decoration[id]) return decoration[id];
  const [, tag, prop] = id.split(".");
  if (id === "tsx.track.locked")
    return { status: "partial", notes: "Preserves an existing lock across a concurrent edit and rejects non-boolean input; it does not prove applying a new lock from source.",
      verifiers: [core("tsx_track_flag_edits_merge_independently"), core("tsx_rejects_invalid_track_flags_and_unpreservable_track_attributes")] };
  if (id === "tsx.code.pending")
    return { status: "verified", notes: "Fills a placeholder while retaining its identity.", verifiers: [core("tsx_pending_fill_keeps_id_and_clears_hidden")] };
  if (tag === "adjustment" && layoutFields.has(prop))
    return { status: "partial", notes: "Round-14 golden covers source round-trip and geometry for the camera/screen example, not the full parameter space.",
      verifiers: [{ kind: "golden", id: "cargo:plastic-core::lib::bundle::tests::camera_screen_layout_imports_and_round_trips_through_source" }] };
  if (common.has(tag) && !prop)
    return { status: "partial", notes: "Element has a native TSX round-trip; this does not prove every attribute or rendering behavior.", verifiers: [roundtrip] };
}

function parserEvidence(name) {
  const refs = [];
  const candidates = [".props." + name, '["' + name + '"]', '==="' + name + '"'];
  for (const [ref, text] of parserFiles) {
    for (const token of candidates) {
      const match = new RegExp(token.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + "(?![\\w$])").exec(text);
      if (match) {
        refs.push(location("code", ref, text, match.index, token));
        break;
      }
    }
  }
  return refs;
}

function item(id, title, refs) {
  add(rows, obligation(id, "tsx", title, owner, refs, typedMapping(id)));
}

const tsName = (node) => node?.name ?? node?.value;
const annotation = (item) => item?.typeAnnotation?.typeAnnotation;
const byDigest = new Map();
let files = 0;
for (const account of entries(accounts).filter((entry) => entry.isDirectory())) {
  for (const project of entries(join(accounts, account.name)).filter((entry) => entry.isDirectory() && entry.name.endsWith(BUNDLE_EXT))) {
    const file = join(accounts, account.name, project.name, "timeline.d.ts");
    if (!existsSync(file)) continue;
    const data = read(file);
    const digest = createHash("sha256").update(data).digest("hex");
    byDigest.set(digest, data);
    files++;
  }
}
if (!files) throw new Error("No bundle timeline.d.ts found");
for (const [digest, data] of byDigest) {
  const ref = "library:timeline.d.ts@sha256=" + digest;
  types.clear();
  walk(ast(data, ["typescript"]), (node) => {
    if (node.type === "TSInterfaceDeclaration" || node.type === "TSTypeAliasDeclaration") types.set(node.id.name, node);
  });
  const intrinsic = types.get("IntrinsicElements")?.body.body;
  if (!intrinsic?.length) throw new Error("No JSX.IntrinsicElements in " + ref);
  function docEvidence(name, kind = "tsx-attr") {
    const expr = new RegExp("(?<![\\w$])" + name + "(?![\\w$])");
    const m = expr.exec(doc);
    return m ? [location(kind, docRef, doc, m.index, m[0])] : [];
  }
  function members(node, parents = new Set()) {
    if (!node) return [];
    if (node.type === "TSInterfaceDeclaration") return [
      ...(node.extends ?? []).flatMap((parent) => resolve(parent.expression.name, parents)),
      ...node.body.body,
    ];
    if (node.type === "TSTypeAliasDeclaration") return members(node.typeAnnotation, parents);
    if (node.type === "TSTypeLiteral") return node.members;
    if (node.type === "TSUnionType" || node.type === "TSIntersectionType") return node.types.flatMap((part) => members(part, parents));
    if (node.type === "TSArrayType") return members(node.elementType, parents);
    if (node.type === "TSTypeReference") {
      const name = tsName(node.typeName);
      if (name === "Array" || name === "Record")
        return (node.typeArguments ?? node.typeParameters)?.params.flatMap((part) => members(part, parents)) ?? [];
      return resolve(name, parents);
    }
    return [];
  }
  function resolve(name, parents) {
    if (parents.has(name)) return [];
    return members(types.get(name), new Set([...parents, name]));
  }
  function declEvidence(p, name) {
    return location("tsx-attr", ref, data, p.key?.start ?? p.start, name);
  }
  function typedFields(prefix, tag, decls, depth) {
    if (depth > 6) throw new Error("Unexpected nesting in " + prefix);
    const props = new Map();
    for (const p of decls) {
      const name = tsName(p.key) ?? (p.type === "TSIndexSignature" ? "unknownAttributes" : null);
      if (!name) continue;
      const list = props.get(name) ?? [];
      list.push(p);
      props.set(name, list);
    }
    for (const [name, declarations] of props) {
      const id = prefix + "." + name;
      const title = "<" + tag + "> " + id.slice(5 + tag.length);
      const refs = declarations.map((p) => declEvidence(p,
        name === "unknownAttributes" ? data.slice(p.start, p.end) : name));
      if (depth === 0 && name !== "children" && name !== "unknownAttributes")
        refs.push(...docEvidence(name), ...parserEvidence(name));
      item(id, title, refs);
      const nested = declarations.flatMap((p) => members(annotation(p)));
      typedFields(id, tag, nested, depth + 1);
    }
  }
  for (const decl of intrinsic) {
    const tag = tsName(decl.key);
    const marker = "<" + tag + ">";
    const index = doc.indexOf(marker);
    item("tsx." + tag, marker, [declEvidence(decl, tag),
      ...(index === -1 ? [] : [location("doc", docRef, doc, index, marker)])]);
    typedFields("tsx." + tag, tag, members(annotation(decl)), 0);
  }
}

// These declarations are not in the bundle typings. A literal may round-trip
// through the parser without proving its renderer behavior.
for (const [id, tag, quote] of [
  ["tsx.clip.autoReframe", "clip", "autoReframe"],
  ["tsx.image.autoReframe", "image", "autoReframe"],
  ["tsx.track.kind.layout", "track", "layout"],
]) {
  const index = doc.indexOf(quote);
  item(id, "<" + tag + "> " + id.slice(5 + tag.length), [
    location("doc", docRef, doc, index, quote), ...parserEvidence(quote),
  ]);
}

// The installed JSX declarations trail the renderer's serialized item model.
// The worker's item parser copies remaining literal props with Reflect.set.
const renderer = "dist/renderer/assets";
const projectBundle = renderer + "/" + entries(join(asar, renderer)).find((file) => /^project-.*\.js$/.test(file.name)).name;
const projectText = read(join(asar, projectBundle));
const worker = parserFiles[1][1];
const passThrough = worker.indexOf("Reflect.set(l,T,k)");
if (passThrough < 0) throw new Error("Worker item pass-through anchor changed");
for (const [tag, fields] of [
  ["adjustment", ["layoutPresetId", "layoutSlots", "zoomScale", "zoomCenterX", "zoomCenterY", "zoomEaseDuration"]],
  ["caption", ["captionWordTimings"]],
  ["clip", ["backgroundRemoval", "subjectOcclusion"]],
  ["image", ["backgroundRemoval", "subjectOcclusion"]],
]) {
  for (const field of fields) {
    const index = projectText.indexOf(field + ":");
    const alternate = projectText.indexOf("." + field);
    const evidenceIndex = index < 0 ? alternate + 1 : index;
    if (evidenceIndex <= 0) throw new Error("No serializer evidence for " + field);
    item("tsx." + tag + "." + field, "<" + tag + "> " + field, [
      location("code", projectBundle, projectText, evidenceIndex, field),
      location("code", parserFiles[1][0], worker, passThrough, "Reflect.set(l,T,k)"),
    ]);
  }
}

console.log("Read", files, "bundle declarations;", byDigest.size, "distinct SHA-256 values");
save(output, "tsx.json", rows);
