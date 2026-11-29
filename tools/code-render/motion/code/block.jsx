import { allowed } from "../../runtime/core.js";
import mono from "./font.mjs";
import { identity, mix } from "./model.mjs";

const fontFamily = "Plastic Code Mono";
const textStyle = { whiteSpace: "pre", fontVariantLigatures: "none" };
const accent = doc => doc.theme === "github-light" ? "#0550ae" : "#79b8ff";
const paint = (from, to, u) => from === to ? from : `color-mix(in srgb, ${from} ${(1 - u) * 100}%, ${to})`;
const glyphLength = (text, pixels) => /[^\x20-\x7E]/.test(text) ? pixels : undefined;
let registered = false;

function registerFont() {
  if (registered) return;
  // A binary FontFace loads synchronously, even on the first rendered frame.
  const bytes = Uint8Array.from(atob(mono.slice("data:font/woff2;base64,".length)), c => c.charCodeAt(0));
  const font = new FontFace(fontFamily, bytes);
  if (font.status !== "loaded") throw new Error("could not load bundled CodeBlock font");
  document.fonts.add(font);
  registered = true;
}

function metrics(doc, s) {
  const cell = s.fontSize * 0.6; // JetBrains Mono advance: 600 units per 1000 em.
  const row = s.fontSize * 1.5;
  const total = doc.lines.length;
  const visible = s.visibleLines ?? total;
  const scroll = Math.min(s.scroll, Math.max(0, total - visible));
  const gutter = s.lineNumbers ? cell * (String(total).length + 2) : 0;
  const innerWidth = Math.max(doc.columns * cell + cell, cell * 2) + gutter;
  return {
    cell, row, scroll, gutter, total,
    width: Math.max(s.width, 2 * s.padding + innerWidth),
    height: visible * row,
  };
}

function reveal(content) {
  const { doc, typing } = content;
  if (!typing) return { lines: doc.lines.length, chars: Infinity, cursor: null };
  const { by, progress } = typing;
  const lines = by === "line" ? Math.floor(doc.lines.length * progress) : doc.lines.length;
  const chars = by === "char" ? Math.floor(doc.count * progress) : Infinity;
  const line = by === "line" ? Math.max(0, lines - 1) :
    doc.lines.findLastIndex(row => row.start <= chars);
  const row = doc.lines[line];
  const end = by === "line" && lines > 0 ? row.length : Math.min(row.length, chars - row.start);
  return { lines, chars, cursor: { line, column: row.stops[by === "line" && lines === 0 ? 0 : end] } };
}

function LineText({ row, limit, x, y, cell, opacity }) {
  return (
    <text y={y} fillOpacity={opacity}>
      {row.pieces.map(piece => {
        const end = Math.min(piece.end, limit);
        if (end <= piece.start) return null;
        const text = end === piece.end ? piece.text : row.cells.slice(piece.start, end).join("");
        const length = glyphLength(text, (row.stops[end] - piece.column) * cell);
        return <tspan key={piece.start} x={x + piece.column * cell} fill={piece.color} textLength={length}
          lengthAdjust={length === undefined ? undefined : "spacingAndGlyphs"}>{text}</tspan>;
      })}
    </text>
  );
}

function MorphText({ tokens, progress: u, a, b, emphasis, baseline }) {
  return <text>
    {tokens.map(({ from, to }, i) => {
      const first = from ?? to, last = to ?? from;
      const start = from ? a : b, end = to ? b : a;
      const x = mix(start.gutter + first.column * start.cell, end.gutter + last.column * end.cell, u);
      const y = mix((first.line - start.scroll) * start.row, (last.line - end.scroll) * end.row, u);
      const opacity = mix(from ? emphasis(from.line + 1) : 0, to ? emphasis(to.line + 1) : 0, u);
      const length = glyphLength(first.text, mix(first.width * start.cell, last.width * end.cell, u));
      return <tspan key={i} x={x} y={y + baseline} fillOpacity={opacity}
        fill={paint(first.color, last.color, u)} textLength={length}
        lengthAdjust={length === undefined ? undefined : "spacingAndGlyphs"}>{first.text}</tspan>;
    })}
  </text>;
}

function Annotation({ callout, width, height, scroll, row, gutter, accent, panel, ink, fontSize }) {
  const y = (callout.line - 0.5 - scroll) * row;
  if (y < 0 || y > height) return null;
  const size = fontSize * 0.72;
  const badgeHeight = size * 1.6;
  const badgeWidth = Math.min(width - gutter, Array.from(callout.text).length * size * 0.6 + size);
  const x = width - badgeWidth;
  const top = y + row / 2 + 2 + badgeHeight <= height
    ? y + row / 2 + 2 : Math.max(0, y - row / 2 - badgeHeight - 2);
  return (
    <g opacity={callout.opacity}>
      <rect x={Math.max(0, gutter - 4)} y={y - row * 0.36} width={2} height={row * 0.72} rx={1} fill={accent} />
      <svg x={x} y={top} width={badgeWidth} height={badgeHeight} overflow="hidden">
        <rect x={0.5} y={0.5} width={badgeWidth - 1} height={badgeHeight - 1} rx={4} fill={panel} stroke={accent} />
        <text x={size / 2} y={size * 1.13} fontSize={size} fill={ink}>{callout.text}</text>
      </svg>
    </g>
  );
}

// An SVG layer; the same timeline can drive other code layers by object identity.
export function CodeBlock({ block, scene, time = 0 }) {
  if (!block?.[identity]) throw new TypeError("CodeBlock requires a block from codeBlock()");
  const s = scene ? scene.at(time).objects.find(state => state[identity] === block[identity]) : block;
  if (!s || s.visible === false || s.fade === 0) return null;
  registerFont();
  const { content, emphasis, fontSize, padding, radius, lineNumbers } = s;
  const { doc, morph } = content;
  const a = metrics(doc, s);
  const b = morph ? metrics(morph.to, s) : a;
  const u = morph?.progress ?? 0;
  const { cell, row } = a;
  const width = mix(a.width, b.width, u);
  const height = mix(a.height, b.height, u);
  const innerWidth = width - 2 * padding;
  const scroll = mix(a.scroll, b.scroll, u);
  const gutter = mix(a.gutter, b.gutter, u);
  const baseline = fontSize * 1.05;
  const { lines, chars, cursor } = reveal(content);
  const first = Math.max(0, Math.floor(scroll));
  const last = Math.ceil(scroll + height / row);
  const count = morph ? Math.max(a.total, b.total) : Math.min(a.total, lines);
  const dest = morph?.to ?? doc;
  const indicator = paint(accent(doc), accent(dest), u);
  const panel = paint(doc.bg, dest.bg, u);
  const ink = paint(doc.fg, dest.fg, u);
  return (
    <g opacity={s.fade} transform={`translate(${s.x + (s.shift?.x ?? 0)} ${s.y + (s.shift?.y ?? 0)})`}>
      <rect width={width} height={height + 2 * padding} rx={radius} fill={panel} />
      <svg x={padding} y={padding} width={innerWidth} height={height} overflow="hidden"
        fontFamily={fontFamily} fontSize={fontSize} fill={ink} style={textStyle}>
        {lineNumbers && Array.from({ length: Math.max(0, Math.min(last, count) - first) }, (_, i) => {
          const line = first + i;
          const opacity = mix(line < a.total ? 1 : 0, line < b.total ? 1 : 0, u);
          return <text key={line} x={gutter - cell * 2} y={(line - scroll) * row + baseline}
            textAnchor="end" fillOpacity={0.48 * opacity * emphasis(line + 1)}>{line + 1}</text>;
        })}
        {morph
          ? <MorphText {...morph} a={a} b={b} emphasis={emphasis} baseline={baseline} />
          : <g>
            {doc.lines.slice(first, Math.min(last, lines)).map((line, i) => (
              <LineText key={first + i} row={line} limit={Math.max(0, chars - line.start)}
                x={gutter} y={(first + i - scroll) * row + baseline} cell={cell} opacity={emphasis(first + i + 1)} />
            ))}
            {s.cursor && cursor && <rect x={gutter + cursor.column * cell} y={(cursor.line - scroll) * row + row * 0.13}
              width={Math.max(1, cell / 7)} height={row * 0.74} fill={indicator} />}
          </g>}
        {s.callout && s.callout.line <= count && <Annotation callout={s.callout}
          width={innerWidth} height={height} scroll={scroll} row={row} gutter={gutter}
          accent={indicator} panel={panel} ink={ink} fontSize={fontSize} />}
      </svg>
    </g>
  );
}

allowed.add(CodeBlock);
