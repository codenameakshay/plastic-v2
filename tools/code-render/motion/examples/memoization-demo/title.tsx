import {
  Create, FadeIn, FadeOut, Morph, MoveTo, Path, Rect, Scene, Text, Transform,
  parallel, stagger, step, timeline,
} from "plastic/motion";

export default function Graphic({ time, width, height }: { time: number; width: number; height: number }) {
  const paper = "#f6f1e7", muted = "#aebdd0", rule = "#36465b";
  const repeat = "#ffc985", reuse = "#82e2c4";
  const branch = (d: string, stroke = rule) => Path({ d, stroke, strokeWidth: 3 });
  const node = (x: number, y: number, stroke: string, fill = "#192637") =>
    Rect({ x, y, width: 158, height: 65, rx: 13, fill, stroke, strokeWidth: 2 });
  const label = (x: number, y: number, text: string, fill = paper) =>
    Text({ x, y, text, fill, size: 31, weight: 500 });
  const enter = (...animations: Parameters<typeof step>[0][]) =>
    parallel(...animations.map(animation => step(animation, 1, { ease: "outCubic" })));
  const merge = (...animations: Parameters<typeof step>[0][]) =>
    parallel(...animations.map(animation => step(animation, 1, { ease: "inOutCubic" })));

  const root = node(1450, 324, rule);
  const left = node(1260, 502, rule);
  const right = node(1640, 502, rule);
  const rootLinks = branch("M1450,357 V412 H1260 V469 M1450,412 H1640 V469");
  const leftLink = branch("M1260,535 V600 H1316 V665", repeat);
  const rightLink = branch("M1640,535 V600 H1584 V665", repeat);
  const first = node(1316, 698, repeat);
  const second = node(1584, 698, repeat);
  const firstValue = label(1316, 698, "fib(3)", repeat);
  const secondValue = label(1584, 698, "fib(3)", repeat);
  const duplicate = Text({ x: 1450, y: 820, text: "SAME INPUT, TWICE", size: 23, fill: repeat });
  const cached = Text({ x: 1450, y: 820, text: "ONE RESULT TO KEEP", size: 23, fill: reuse });
  const scene = timeline(t => {
    t.add(root, label(1450, 324, "fib(6)"));
    t.play(Create(rootLinks), 0.42, { ease: "outCubic" });
    t.play(stagger(0.08, enter(FadeIn(left), FadeIn(label(1260, 502, "fib(5)"))),
      enter(FadeIn(right), FadeIn(label(1640, 502, "fib(4)")))), 0.38);
    t.play(enter(Create(leftLink), Create(rightLink)), 0.38);
    t.play(parallel(FadeIn(first), FadeIn(second), FadeIn(firstValue), FadeIn(secondValue), FadeIn(duplicate)), 0.26);
    t.wait(0.82);
    t.play(merge(
      Morph(leftLink, branch("M1260,535 V600 H1450 V665", reuse)),
      Morph(rightLink, branch("M1640,535 V600 H1450 V665", reuse)),
      Transform(first, node(1450, 698, reuse, "#193532")),
      Transform(firstValue, label(1450, 698, "fib(3)", reuse)),
      MoveTo(second, [1450, 698]), MoveTo(secondValue, [1450, 698]),
      FadeOut(second), FadeOut(secondValue), FadeOut(duplicate), FadeIn(cached),
    ), 0.92);
  });

  return <svg width={width} height={height} viewBox="0 0 1920 1080" fontFamily="Inter, sans-serif">
    <defs>
      <radialGradient id="light" cx="72%" cy="44%" r="72%">
        <stop stopColor="#192638" /><stop offset="1" stopColor="#101722" />
      </radialGradient>
    </defs>
    <rect width="1920" height="1080" fill="url(#light)" />
    <path d="M112 137H1808 M112 955H1808" stroke={rule} />
    <g fill={muted} fontSize="23" fontWeight="500" letterSpacing="3">
      <text x="112" y="105">ALGORITHMS / FIBONACCI</text>
      <text x="1808" y="105" textAnchor="end">01 / 04</text>
      <text x="112" y="1010">THE REPEATED CALL</text>
    </g>
    <path d="M1616 1002h36" stroke={reuse} strokeWidth="4" />
    <path d="M1668 1002h36 m16 0h36 m16 0h36" stroke={rule} strokeWidth="4" />
    <text x="112" y="310" fontSize="26" fontWeight="500" letterSpacing="2" fill={reuse}>A VISUAL EXPLAINER</text>
    <text x="104" y="435" fontSize="104" fontWeight="500" letterSpacing="-4" fill={paper}>Why memoization</text>
    <text x="104" y="546" fontSize="104" fontWeight="500" letterSpacing="-4" fill={paper}>works</text>
    <text x="112" y="649" fontSize="38" fill={muted}>A small cache changes the cost</text>
    <text x="112" y="701" fontSize="38" fill={muted}>of computing Fibonacci numbers.</text>
    <Scene scene={scene} time={time} width={1920} height={1080} />
  </svg>;
}
