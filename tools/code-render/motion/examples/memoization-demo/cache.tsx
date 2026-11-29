import { Callout, CodeBlock, Focus, MorphCode, codeBlock, easings, parallel, step, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }: { time: number; width: number; height: number }) {
  const paper = "#f6f1e7", muted = "#aebdd0", rule = "#36465b";
  const repeat = "#ffc985", reuse = "#82e2c4";
  const naive = `function fib(n: number): number {
  if (n < 2) return n;
  return fib(n - 1) + fib(n - 2);
}`;
  const memoized = `const memo = new Map<number, number>();
function fib(n: number): number {
  if (n < 2) return n;
  const hit = memo.get(n);
  if (hit !== undefined) return hit;
  const value = fib(n - 1) + fib(n - 2);
  memo.set(n, value);
  return value;
}`;
  const code = codeBlock(naive, {
    x: 112, y: 390, width: 1088, fontSize: 36, padding: 26, radius: 18,
    lineNumbers: true, visibleLines: 9,
  });
  const highlight = (focus: number[], line: number, text: string | null) => parallel(
    step(Focus(code, focus), 1, { ease: "inOutCubic" }),
    step(Callout(code, line, text), 1, { ease: "inOutCubic" }),
  );
  const scene = timeline(t => {
    t.add(code);
    t.wait(2.4);
    t.play(MorphCode(code, memoized), 1.65, { ease: "inOutCubic" });
    t.wait(0.6);
    t.play(highlight([4, 5], 4, "Cache hit"), 0.5);
    t.wait(3.05);
    t.play(highlight([6, 7, 8], 7, "Save result"), 0.6);
    t.wait(2.9);
    t.play(highlight([], 7, null), 0.5);
  });
  const reveal = (at: number, duration: number) => easings.outCubic(Math.max(0, Math.min(1, (time - at) / duration)));
  const lookup = reveal(4.65, 0.55);
  const save = reveal(8.2, 0.6);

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
      <text x="1808" y="105" textAnchor="end">02 / 04</text>
      <text x="112" y="1010">THE CACHE</text>
    </g>
    <path d="M1616 1002h36 m16 0h36" stroke={reuse} strokeWidth="4" />
    <path d="M1720 1002h36 m16 0h36" stroke={rule} strokeWidth="4" />
    <text x="108" y="240" fontSize="72" letterSpacing="-2" fill={paper}>Remember the answer.</text>
    <text x="112" y="307" fontSize="35" fill={muted}>Give the function a place to keep results it already calculated.</text>
    <rect x="111" y="389" width="1090" height="540" fill="none" stroke={rule} strokeWidth="2" rx="19" />
    <CodeBlock block={code} scene={scene} time={time} />
    <g fontSize="24" fontWeight="500" letterSpacing="2">
      <text x="112" y="368" fill={repeat} opacity={1 - reveal(3.25, 0.8)}>FIB.TS / NAIVE RECURSION</text>
      <text x="112" y="368" fill={reuse} opacity={reveal(3.65, 0.6)}>FIB.TS / WITH A CACHE</text>
    </g>
    <path d="M1262 390V928" stroke={rule} />
    <g opacity={1 - reveal(2.6, 0.7)}>
      <text x="1310" y="482" fontSize="24" letterSpacing="2" fill={repeat}>WITHOUT A CACHE</text>
      <text x="1310" y="556" fontSize="50" fill={paper}>Each branch</text>
      <text x="1310" y="616" fontSize="50" fill={paper}>starts over.</text>
      <text x="1310" y="694" fontSize="32" fill={muted}>Even for the same n.</text>
    </g>
    <g opacity={lookup} transform={`translate(0 ${14 * (1 - lookup)})`}>
      <text x="1310" y="483" fontSize="24" letterSpacing="2" fill={reuse}>01 / LOOK UP</text>
      <text x="1310" y="552" fontSize="46" fill={paper}>Already solved?</text>
      <text x="1310" y="606" fontSize="32" fill={muted}>Return the saved answer.</text>
    </g>
    <g opacity={save} transform={`translate(0 ${14 * (1 - save)})`}>
      <path d="M1310 668H1808" stroke={rule} />
      <text x="1310" y="730" fontSize="24" letterSpacing="2" fill={reuse}>02 / STORE</text>
      <text x="1310" y="799" fontSize="46" fill={paper}>First time?</text>
      <text x="1310" y="853" fontSize="32" fill={muted}>Solve it, then save it.</text>
    </g>
  </svg>;
}
