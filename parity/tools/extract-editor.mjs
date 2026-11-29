import { join } from "node:path";
import { isGenericCopy } from "./editor-copy.mjs";
import { add, ast, entries, literalLocation, obligation, read, save, slug, walk } from "./inventory-lib.mjs";

const [asar, output] = process.argv.slice(2);
if (!output) throw new Error("Usage: node extract-editor.mjs ASAR_DIR OUTPUT_DIR");
const preview = "crates/plastic-preview";
const cli = "crates/plastic-cli";
const ui = new Map();
const ipc = new Map();
const wire = new Set(["main:request", "main:response", "main:event"]);

const key = (node) => node?.name ?? node?.value;
const props = (node) => new Map(node?.type === "ObjectExpression"
  ? node.properties.filter((p) => p.type === "ObjectProperty").map((p) => [key(p.key), p.value]) : []);
function strings(node) {
  if (node?.type === "StringLiteral") return [node];
  if (node?.type === "ConditionalExpression") return [...strings(node.consequent), ...strings(node.alternate)];
  return [];
}
function slice(text, n) { return text.slice(n.start, n.end); }
function reason(value, label, chunk) {
  if (/^(account[.:]|auth[.:]|local-agent:log(?:in|out)|editor:get-more-credits)/i.test(value)
      || /\b(?:sign[ -]?(?:in|out)|signed in|log out)\b/i.test(label)
      || chunk === "index" && /^(account|billing|choose a plan|compare plans|keep my plan|see plans.*|start plan now|.*credits|upgrade(?: plan| to pro)?|verification code|paste the code from your browser|open the code page again|open browser again|browser not finishing.*|submit code|update payment|payment received|your plan will renew|waiting for (?:your )?browser…|change account.*)$/i.test(label)
      || chunk === "ExportDialog" && /^(annual|billing cycle|monthly|plan|upgrade to unlock|final cut, davinci and premiere export come with starter and up)$/i.test(label))
    return "auth, sign-in and account entitlements";
  if (/^local-agent:director-advisory/.test(value)
      || /\b(?:ask |toggle )?director\b/i.test(label)) return "Director";
  if (/^export[.:](?:cloud|startCloud)/i.test(value)
      || chunk === "ExportDialog" && /^(checking uploaded media|preparing source media|retry failed uploads|source media upload failed|uploading media for export)$/i.test(label))
    return "cloud export";
  if (chunk === "VoiceoverPanel" && /^(generate|generating…|regenerate|enhance|enhancing…|start with a warm welcome…|add to timeline|play preview|pause preview)$/i.test(label)
      || /^(video model|enter voiceover text\.{3})$/i.test(label))
    return "hosted video or ElevenLabs voice generation";
  if (chunk === "VoiceoverPanel" || /^(voice[.:]|elevenlabs[.:]|search[. -]voices|clone[. -](?:your[. -]|a[. -])?voice)/i.test(label || value)
      || chunk === "EditorRoute" && /^(voice|voice name|what to call this voice|under 10 seconds, so it is left out of the clone)$/i.test(label))
    return "ElevenLabs voices and cloning";
  if (chunk === "SoundsPanel" || /^(footage|music|sfx)[.:]search/i.test(value)
      || /^search (?:footage|music|sfx|sound effects)$/i.test(label)
      || chunk === "index" && /^(coverr|pexels|pixabay|internet archive|wikimedia commons)$/i.test(label))
    return "footage, music and SFX library search";
  if (/^(generate|generation)[.:](video|character|voice|music|sfx)/i.test(value))
    return "hosted video, character, ElevenLabs voice, music and SFX generation";
}
const menuMapping = new Map([
  ["split-at-playhead", "split-at-playhead"], ["cut", "cut"], ["duplicate", "duplicate"],
  ["duplicate-selected", "duplicate"], ["export", "export-path-finished"],
  ["play-pause", "app-play-and-pause"], ["delete-selected", "delete"],
]);
function details(value, label, step, chunk) {
  const excluded = reason(value, label, chunk);
  return excluded ? { status: "excluded", notes: "Owner excluded " + excluded + "." }
    : step ? { status: "partial", notes: "Existing proof checks the action; source binding and menu parity remain unproved.",
      verifiers: [{ kind: "workflow", id: "gui-proof:" + step }] } : {};
}
function uiRow(kind, name, title, refs, label = "", proof, chunk) {
  add(ui, obligation("ui.reference." + kind + "." + name, "ui", title, preview, refs,
    details(name, label, proof, chunk)));
}

for (const ref of ["dist/preload.js", "dist/main.js"]) {
  const text = read(join(asar, ref));
  const tree = ast(text);
  const menuStart = text.lastIndexOf('platform==="darwin"', text.indexOf("Menu.buildFromTemplate"));
  const menuEnd = text.indexOf("Menu.buildFromTemplate");
  const transport = new Set();
  const rpcObject = /([\w$]+)\.emit\([^,]+,"menu:action"/.exec(text)?.[1];
  const menuActionHelper = /([\w$]+)\("Undo","undo","CmdOrCtrl\+Z"/.exec(text)?.[1];
  const menuAcceleratorHelper = /([\w$]+)\("Zoom In","CmdOrCtrl\+=?"/.exec(text)?.[1];
  const menuHelpers = new Set([menuActionHelper, menuAcceleratorHelper].filter(Boolean));
  if (ref === "dist/main.js" && (!rpcObject || menuHelpers.size !== 2 || menuStart < 0 || menuEnd < 0))
    throw new Error("Menu/RPC AST anchors changed in " + ref);
  walk(tree, (n) => {
    function evidence(kind, node) { return literalLocation(kind, ref, text, node); }
    if (n.type === "ObjectProperty" && wire.has(n.value?.value) && ["REQUEST", "RESPONSE", "EVENT"].includes(key(n.key))) {
      const channel = n.value.value;
      transport.add(channel);
      add(ipc, obligation("ipc.wire." + channel.replace(":", "."), "ipc", channel, preview,
        [evidence("ipc-channel", n.value)],
        { notes: "Electron transport; compare the corresponding behavior, not the wire string." }));
    }
    if (ref !== "dist/main.js") return;
    if (n.type === "CallExpression" && ["handle", "emit"].includes(key(n.callee?.property))) {
      const mode = key(n.callee.property);
      const argument = n.arguments[mode === "handle" ? 0 : 1];
      if (argument?.type === "StringLiteral" && /^[a-z][\w-]*(?:[.:][\w.-]+)+$/i.test(argument.value)) {
        const name = argument.value;
        // The app registers methods/events on the same RPC object as its
        // menu bridge. This is deliberately distinct from Electron channels.
        if (slice(text, n.callee.object) === rpcObject)
          add(ipc, obligation("ipc." + mode + "." + name.replaceAll(":", "."), "ipc", name,
            name.startsWith("mcp:") ? cli + "/src/mcp_tools.rs" : preview,
            [evidence("ipc-channel", argument)], details(name, "")));
      }
    }
    if (n.start < menuStart || n.end > menuEnd) return;
    if (n.type === "CallExpression" && menuHelpers.has(n.callee?.name) && n.arguments[0]?.type === "StringLiteral") {
      const [label, second, third] = n.arguments;
      const action = n.callee.name === menuActionHelper ? second?.value : undefined;
      const name = action ?? slug(label.value);
      menuItem(label, name, n.callee.name === menuActionHelper ? third : second);
    }
    if (n.type !== "ObjectExpression") return;
    const p = props(n);
    const label = p.get("label");
    const role = p.get("role");
    for (const value of strings(label)) menuItem(value, slug(value.value), p.get("accelerator"));
    if (role?.type === "StringLiteral")
      uiRow("menu-role", slug(role.value), "Menu role: " + role.value, [evidence("ui-string", role)], role.value);
    if (label?.type === "TemplateLiteral" && /^About /.test(label.quasis[0].value.raw))
      uiRow("menu", "about", "Menu: About the reference editor", [evidence("ui-string", label)]);
    if (label?.type === "MemberExpression" && slice(text, label).endsWith(".app.name") && p.has("submenu"))
      uiRow("menu", "application", "Menu: the reference editor application", [evidence("ui-string", label)]);
    if (label?.type === "ConditionalExpression" && label.alternate?.type === "TemplateLiteral"
        && label.alternate.quasis[0].value.raw === "Show Tab ") {
      for (let i = 2; i <= 9; i++) {
        uiRow("menu", "show-tab-" + i, "Menu: Show Tab " + i, [evidence("ui-string", label.alternate)]);
        uiRow("accelerator", "show-tab-" + i, "Menu accelerator: Show Tab " + i + " (CmdOrCtrl+" + i + ")",
          [evidence("ui-string", p.get("accelerator"))]);
      }
      const first = strings(label)[0];
      if (first) uiRow("accelerator", "show-dashboard", "Menu accelerator: Show Dashboard (CmdOrCtrl+1)",
        [evidence("ui-string", p.get("accelerator"))]);
    }

    function menuItem(label, name, accelerators) {
      if (!name) return;
      const cleanLabel = label.value.replace(/…$/, "");
      const step = menuMapping.get(name);
      uiRow("menu", name, "Menu: " + cleanLabel, [evidence("ui-string", label)], cleanLabel, step);
      for (const accel of strings(accelerators)) {
        const suffix = Buffer.from(accel.value.toLowerCase()).toString("hex");
        uiRow("accelerator", name + "." + suffix, "Menu accelerator: " + cleanLabel + " (" + accel.value + ")",
          [evidence("ui-string", accel)], cleanLabel);
      }
    }
  });
  if (transport.size !== wire.size) throw new Error("Incomplete IPC transport extraction from " + ref);

}

const assetRoot = "dist/renderer/assets";
const relevant = /^(EditorRoute|index|ExportDialog|CaptionPresetsTab|CaptionsPanel|EditorPanelChrome|EditorPanelHeaders|EffectsPanel|LayoutsPanel|PropertiesPanel|SoundsPanel|TextPanel|TextPresetSections|TransitionPropertiesPanel|TransitionsPanel|VoiceoverPanel|layout|transitionPresets)-.*\.js$/;
let shortcutCount = 0;
let exportPresets = 0;
// These labels are copy for a surrounding action, not additional actions.
function sourceStyling(label) {
  return /^#?[a-f0-9]{6}$/i.test(label)
    || (/(?:^|\s)[\w:-]+-\[[^\]\s]+\](?=\s|$)/.test(label)
      && /^(?:[a-z0-9_:./%[\]-]+\s+)+[a-z0-9_:./%[\]-]+$/.test(label));
}
for (const file of entries(join(asar, assetRoot)).filter((entry) => relevant.test(entry.name))) {
  const ref = assetRoot + "/" + file.name;
  const context = file.name.replace(/-[^.]+\.js$/, "");
  const text = read(join(asar, ref));
  const tree = ast(text);
  const used = new Set();
  const ev = (node) => literalLocation("ui-string", ref, text, node);
  function control(node, raw) {
    const label = raw.trim();
    if (used.has(node.start) || (label.length < 2 && !/[xywhr%]/i.test(label))
      || label.length > 88 || !slug(label) || /^(https?:|data:)|[\n{}<>]/.test(label)
      || /^-?\d+(?:\.\d+)?%?$/.test(label)
      || isGenericCopy(label) || sourceStyling(label)
      || /^(?:[a-z][\w-]*:)+[\w-]+$/.test(label)) return;
    used.add(node.start);
    const group = context === "ExportDialog" ? "export"
      : /PropertiesPanel/.test(context) ? "inspector" : "control";
    const id = slug(context) + "." + slug(label);
    // Capitalization variants are UI evidence for the same label.
    const existing = ui.get("ui.reference." + group + "." + id);
    uiRow(group, id, existing?.title ?? context + ": " + label, [ev(node)], label, undefined, context);
  }

  walk(tree, (n, parents) => {
    if (n.type !== "ObjectExpression") return;
    const p = props(n);
    if (p.has("defaultBinding") && p.has("displayName")) {
      const name = p.get("displayName");
      const binding = p.get("defaultBinding");
      const description = p.get("description");
      const id = p.get("id")?.property?.name?.toLowerCase().replaceAll("_", "-") ?? slug(name.value);
      const args = props(binding);
      const chord = ["meta", "ctrl", "alt", "shift"].filter((field) => args.has(field))
        .map((field) => ({ meta: "Meta", ctrl: "Ctrl", alt: "Alt", shift: "Shift" })[field]);
      const primary = args.get("key")?.value;
      if (primary === undefined) throw new Error("Keyboard binding shape changed in " + ref);
      const label = name.value + " (" + [...chord, primary === " " ? "Space" : primary].join("+") + ")";
      uiRow("shortcut", id, "Keyboard shortcut: " + label, [
        ev(name), ev(binding), ...(description?.type === "StringLiteral" ? [ev(description)] : []),
      ], name.value, menuMapping.get(id));
      shortcutCount++;
      return;
    }

    if (context === "ExportDialog") {
      const label = p.get("label");
      for (const name of strings(label)) {
        const type = p.has("width") && p.has("height") ? "resolution"
          : p.has("qualityLevel") ? "quality"
          : /^\d+ fps(?: \(.+\))?$/.test(name.value) ? "fps"
          : /^\d+ colors$/.test(name.value) ? "palette"
          : /^(?:mp4|webm|mov|mkv|png|jpeg|jpg|wav|gif)$/i.test(name.value) ? "format" : null;
        if (type) {
          used.add(name.start);
          exportPresets++;
          uiRow("export-preset", type + "." + slug(name.value), "Export " + type + ": " + name.value, [ev(name)]);
        }
      }
    }
    for (const prop of ["label", "title", "aria-label", "placeholder", "tooltip", "displayName", "aria-description"])
      for (const label of strings(p.get(prop))) control(label, label.value);
    const parent = parents.at(-1);
    if (parent?.type === "CallExpression" && /^(jsx|jsxs)$/.test(key(parent.callee?.property))) {
      const widget = key(parent.arguments[0]);
      if (/^(button|label|option|legend|summary|h[1-6])$/.test(widget) ||
          ["onClick", "onSelect", "htmlFor"].some((prop) => p.has(prop))) {
        const children = p.get("children");
        const labels = children?.type === "ArrayExpression" ? children.elements.flatMap(strings) : strings(children);
        for (const label of labels) control(label, label.value);
      }
    }
  });
}
if (!shortcutCount || !exportPresets || ipc.size <= wire.size)
  throw new Error("An editor surface extraction pass found no obligations");
save(output, "editor-surface.json", ui);
save(output, "ipc.json", ipc);
console.log("Extracted default keyboard bindings:", shortcutCount, "; export preset expressions:", exportPresets);
