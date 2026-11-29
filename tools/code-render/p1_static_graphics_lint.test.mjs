import assert from "node:assert/strict";
import test from "node:test";
import { analyze } from "./lint.mjs";
import { LEGACY_SCOPE } from "../format-ids.mjs";

test("time-invariant proof covers plain graphics with fixed inputs", () => {
  for (const source of [
    "export default function Graphic({ width, height }) { return <div style={{ width, height, background: '#0b0d11' }} />; }",
    "export default function Graphic({ width: w, height }) { const top = 918; return <><div style={{ width: w, height, top }} />text</>; }",
    "export default (input: { width: number }) => <span style={{ width: input.width }}>hello</span>",
    "export default (unused) => <div>time</div>",
    "export default ({}) => <div>@jsx is text here</div>",
  ]) assert.deepEqual(analyze(source), { findings: [], timeInvariant: true }, source);
});

test("JSX compiler directives are not covered by the static proof", async (t) => {
  for (const [label, directive, tree] of [
    ["clock factory", "/** @jsxRuntime classic */\n/** @jsx Date */", "<div />"],
    ["random factory", "// @jsxRuntime classic\n// @jsx Math.random", "<div />"],
    ["alternate automatic runtime", "/** @jsxImportSource preact */", "<div />"],
    ["alternate fragment constructor", "/** @jsxRuntime classic */\n/** @jsxFrag customFragment */", "<>text</>"],
  ]) await t.test(label, () => {
    const source = `${directive}\nexport default ({}) => ${tree}`;
    assert.deepEqual(analyze(source), { findings: [], timeInvariant: false });
  });
});

test("indirect reads and independent clocks stay on the timed path", async (t) => {
  for (const [label, source] of [
    ["object alias", "export default (props) => { const alias = props; return <div>{alias.time}</div>; }"],
    ["destructured from alias", "export default (props) => { const { time: t } = props; return <div>{t}</div>; }"],
    ["spread into another object", "export default (props) => <span>{({...props}).time}</span>"],
    ["arguments", "export default function Graphic(props) { return <div>{arguments[0].time}</div>; }"],
    ["parameter default", "export default ({time: t = 0}) => <div>{t}</div>"],
    ["closure", "export default (props) => <div>{(() => props.time)()}</div>"],
    ["helper", "export default (props) => { function read(it) { return it.time; } return <div>{read(props)}</div>; }"],
    ["this", "export default function Graphic(props) { return <div>{this.time}</div>; }"],
    ["context", "export default (props, ctx) => <div>{ctx.time}</div>"],
    ["getter", "export default (props) => <div>{({get x() { return props.time; }}).x}</div>"],
    ["Date", "export default ({}) => <div>{Date.now()}</div>"],
    ["performance", "export default ({}) => <div>{performance.now()}</div>"],
    ["animation frame callback", "export default ({}) => <div>{requestAnimationFrame(() => {})}</div>"],
    ["timer", "export default ({}) => <div>{setTimeout(() => {}, 0)}</div>"],
    ["CSS transition", "export default ({}) => <div style={{transition: 'all 1s'}} />"],
    ["CSS stylesheet", "export default ({}) => <style>{'.x { animation: slide 1s }'}</style>"],
    ["audio", "export default ({}) => <audio autoPlay />"],
    ["animated image", "export default ({assets}) => <img src={assets.loop.url} />"],
    ["canvas", "export default ({}) => <canvas />"],
    ["three WebGL", "import { Canvas } from '@react-three/fiber'; export default ({}) => <Canvas />"],
    ["p5", "import { Sketch } from '@plastic/p5'; export default ({}) => <Sketch />"],
    ["frame-seeded random", "export default (p) => <div>{Math.sin(p.time * 999) % 1}</div>"],
    ["state from an effect", "import { useEffect, useState } from 'react'; export default (p) => { const [n, setN] = useState(0); useEffect(() => setN(n + 1)); return <div>{n}</div>; }"],
    ["font load", "export default ({}) => <style>{'@font-face {font-family: Late; src: url(late.woff2)}'}</style>"],
  ]) await t.test(label, () => assert.equal(analyze(source).timeInvariant, false));
});

test("unknown or animated behavior stays on the per-frame path", () => {
  for (const source of [
    "export default ({ time }) => <div>{time}</div>",
    "export default ({ frame: n }) => <div>{n}</div>",
    "export default ({ progress, fps }) => <div>{progress / fps}</div>",
    "export default (input) => <div>{input['ti' + 'me']}</div>",
    "export default (input) => <div>{JSON.stringify(input)}</div>",
    "export default (input) => <div {...input} />",
    "export default ({ width = 10 }) => <div>{width}</div>",
    "export default ({ assets }) => <img src={assets.video.url} />",
    "export default ({}) => <video />",
    "export default ({}) => <svg><animate attributeName='x' dur='2s' /></svg>",
    "export default ({}) => <div style={{ ['animation']: 'slide 1s' }} />",
    "export default ({}) => <div style={{ width: 'random(10px, 20px)' }} />",
    "export default ({}) => <div style={{ background: 'url(data:image/gif;base64,...)' }} />",
    "export default ({}) => <div>{Math.random()}</div>",
    "export default ({}) => <div>{useFrame()}</div>",
    "import { Lottie as Player } from '@plastic/lottie'; export default ({}) => <Player />",
    "import { Counter } from 'plastic/motion'; export default ({}) => <Counter />",
    "export default ({}) => <div",
  ]) assert.equal(analyze(source).timeInvariant, false, source);
});

test("legacy bundle graphics imports stay on the per-frame path", () => {
  for (const [name, symbol] of [["p5", "Sketch"], ["lottie", "Lottie"]]) {
    const source = `import { ${symbol} } from "${LEGACY_SCOPE}/${name}"; export default ({}) => <div/>`;
    assert.deepEqual(analyze(source), { findings: [], timeInvariant: false }, source);
  }
});
