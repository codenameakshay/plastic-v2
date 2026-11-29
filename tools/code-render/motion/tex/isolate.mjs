const tokens = tex => [...tex.matchAll(/%[^\n]*|\\(?:[a-zA-Z]+|[\s\S])|[\s\S]/gu)];
const textCommands = new Set(["\\text", "\\mbox"]);
const balanced = parts => {
  let depth = 0;
  for (const [token] of parts) {
    if (token === "{") depth++;
    if (token === "}" && --depth < 0) return false;
  }
  return depth === 0;
};

export function markParts(tex, isolate, braceIsolates = false) {
  if (!isolate.length && !tex.includes("{{") && !tex.includes("\\plasticpart")) return { source: tex, labels: [] };
  const parts = tokens(tex);
  if (parts.some(([token]) => token === "\\plasticpart")) throw new TypeError("plasticpart is reserved for Tex grouping");
  const byOffset = new Map(parts.map((match, i) => [match.index, i]));
  byOffset.set(tex.length, parts.length);
  const stack = [], close = new Map();
  for (const [i, [token]] of parts.entries()) {
    if (token === "{") stack.push(i);
    if (token === "}") close.set(stack.pop(), i);
  }
  const needles = isolate.filter(s => balanced(tokens(s))).sort((a, b) => b.length - a.length);
  const labels = [], source = [];
  const mark = (body, braces) => {
    const tagged = `\\plasticpart{plastic-part-${labels.push(body.trim()) - 1}}{${body}}`;
    return braces ? `{${tagged}}` : tagged;
  };
  let depth = 0;
  for (let i = 0; i < parts.length;) {
    const { 0: token, index } = parts[i];
    const outerEnd = close.get(i), innerEnd = close.get(i + 1);
    // The third brace can open the marker inside a normal TeX argument.
    const extraGroup = parts[i + 2]?.[0] === "{" && close.get(i + 2) === innerEnd - 1;
    if (token === "{" && parts[i + 1]?.[0] === "{" && outerEnd === innerEnd + 1 && !extraGroup) {
      source.push(mark(tex.slice(index + 2, parts[innerEnd].index), true));
      i = outerEnd + 1;
      continue;
    }
    // Match the longest substring at this token boundary. Never split a control word.
    const needle = depth || token.startsWith("%") ? undefined : needles.find(s =>
      tex.startsWith(s, index) && byOffset.has(index + s.length));
    if (needle) {
      source.push(mark(needle, braceIsolates));
      i = byOffset.get(index + needle.length);
      continue;
    }
    if (textCommands.has(token)) {
      let arg = i + 1;
      while (/^\s$/u.test(parts[arg]?.[0] ?? "") || parts[arg]?.[0].startsWith("%")) arg++;
      i = Math.min(parts.length, (close.get(arg) ?? arg) + 1);
      source.push(tex.slice(index, parts[i]?.index ?? tex.length));
      continue;
    }
    if (token === "{") depth++;
    if (token === "}") depth--;
    source.push(token);
    i++;
  }
  return { source: source.join(""), labels };
}
