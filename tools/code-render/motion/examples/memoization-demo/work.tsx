import { FadeIn, FadeOut, Scene, Tex, Transform, TransformMatchingTex, Write, easings, parallel, step, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }: { time: number; width: number; height: number }) {
  const paper = "#f6f1e7", muted = "#aebdd0", rule = "#36465b";
  const repeat = "#ffc985", reuse = "#82e2c4";
  const style = { x: 960, y: 525, size: 109, fill: paper };
  const recurrence = Tex(String.raw`{{T(n)}}\;{{=}}\;{{T(n-1)}} + {{T(n-2)}} + 1`, style);
  const linear = Tex(String.raw`{{T(n)}}\;{{=}}\;{{O(n)}}`, { ...style, fill: reuse });
  const condition = Tex("n>1", { x: style.x, y: 630, size: 44, fill: muted });
  const scene = timeline(t => {
    t.wait(0.35);
    t.play(Write(recurrence), 2.05, { ease: "smooth" });
    t.play(FadeIn(condition), 0.4, { ease: "outCubic" });
    t.wait(2.1);
    t.play(parallel(
      step(TransformMatchingTex(recurrence, linear), 1.75, { ease: "inOutCubic" }),
      step(FadeOut(condition), 0.6, { ease: "outCubic" }),
    ));
    t.play(Transform(recurrence, { ...linear, scale: 1.45 }), 0.6, { ease: "outCubic" });
  });
  const reveal = (at: number, duration: number) => easings.outCubic(Math.max(0, Math.min(1, (time - at) / duration)));
  const naiveOpacity = 1 - reveal(4.9, 0.55);
  const cachedOpacity = reveal(5.95, 0.7);
  const close = reveal(7.25, 0.78);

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
      <text x="1808" y="105" textAnchor="end">04 / 04</text>
      <text x="112" y="1010">THE COST OF COMPUTING FIBONACCI</text>
    </g>
    <path d="M1616 1002h36 m16 0h36 m16 0h36 m16 0h36" stroke={reuse} strokeWidth="4" />
    <text x="108" y="240" fontSize="72" letterSpacing="-2" fill={paper}>Why does the cost change?</text>
    <text x="112" y="307" fontSize="35" fill={muted}>Let T(n) count the calls made to compute fib(n).</text>
    <g textAnchor="middle" fontSize="24" fontWeight="500" letterSpacing="3">
      <text x="960" y="406" fill={repeat} opacity={naiveOpacity}>WITHOUT A CACHE</text>
      <text x="960" y="406" fill={reuse} opacity={cachedOpacity}>WITH MEMOIZATION</text>
    </g>
    <Scene scene={scene} time={time} width={1920} height={1080} />
    <g textAnchor="middle">
      <text x="960" y="735" fill={muted} fontSize="34" opacity={reveal(0.8, 0.65) * naiveOpacity}>
        Two recursive branches, plus the current call.
      </text>
      <text x="960" y="735" fill={muted} fontSize="34" opacity={cachedOpacity}>
        Only the first call for each input can branch.
      </text>
      <path d="M926 795h68" stroke={reuse} strokeWidth="3" opacity={close} />
      <text x="960" y="881" fill={paper} fontSize="55" letterSpacing="-1" opacity={close}
        transform={`translate(0 ${12 * (1 - close)})`}>Compute once. Reuse the result.</text>
    </g>
  </svg>;
}
