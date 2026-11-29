export const codeInk = Object.freeze({
  plain: "#c4cad2",
  keyword: "#f9b5c5",
  callable: "#cfafff",
  name: "#25beff",
  string: "#84c149",
  constant: "#fb9b31",
  comment: "#38bb92",
  gutter: "#a4adb6",
  marker: "#e1e3e5",
});

// TextMate scopes keep v2 roles separate even when a legacy theme assigns
// them the same colour. More specific scopes win over their parent scopes.
const scopes = {
  keyword: ["keyword", "storage", "storage.type.function"],
  name: ["entity.name", "entity.other.attribute-name", "support.type", "support.class",
    "storage.type.primitive", "storage.type.built-in", "storage.type.annotation",
    "source.go storage.type", "keyword.type", "variable", "support.variable", "meta.property-name",
    "variable.parameter.function.swift entity.name.function.swift"],
  callable: ["entity.name.function", "entity.name.method", "support.function", "variable.function",
    "meta.function-call.generic"],
  constant: ["constant", "support.constant", "entity.name.constant", "variable.other.enummember"],
  string: ["string", "punctuation.definition.string", "constant.character.escape"],
  comment: ["comment", "string.comment", "punctuation.definition.comment"],
};

export const editorialSyntaxTheme = {
  name: "plastic-editorial-code",
  type: "dark",
  colors: { "editor.foreground": codeInk.plain, "editor.background": "#24292e" },
  tokenColors: Object.entries(scopes).map(([role, scope]) => ({
    scope, settings: { foreground: codeInk[role] },
  })),
};
