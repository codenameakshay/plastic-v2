import {
  Axes, CountTo, Counter, Create, CurveDot, FadeIn, MoveAlongPath, Plot, Scene,
  easings, parallel, step, timeline,
} from "plastic/motion";

export default function Graphic({ time, width, height }: { time: number; width: number; height: number }) {
  const paper = "#f6f1e7", muted = "#aebdd0", rule = "#36465b";
  const repeat = "#ffc985", reuse = "#82e2c4";
  const axes = Axes({
    x: 234, y: 378, width: 986, height: 448, xRange: [0, 30], yRange: [0, 7],
    xTicks: [0, 5, 10, 15, 20, 25, 30], yTicks: [0, 2, 4, 6],
    tickLabels: false, grid: true, gridStroke: rule, stroke: muted,
  });
  const last = 30;
  const fib = [0, 1];
  for (let i = 2; i <= last + 1; i += 1) fib.push(fib[i - 1] + fib[i - 2]);
  const naive = (n: number) => 2 * fib[n + 1] - 1;
  const memoized = (n: number) => 2 * n - 1;
  const logCalls = (count: (n: number) => number) => (n: number) => {
    const lo = Math.floor(n), hi = Math.ceil(n);
    const start = Math.log10(count(lo));
    return start + (Math.log10(count(hi)) - start) * (n - lo);
  };
  const withoutCache = Plot(logCalls(naive), { axes, domain: [1, last], stroke: repeat, strokeWidth: 5 });
  const withCache = Plot(logCalls(memoized), { axes, domain: [1, last], stroke: reuse, strokeWidth: 5 });
  const slowDot = CurveDot(withoutCache, { x: 1, r: 10, fill: repeat, stroke: "#101722", strokeWidth: 3 });
  const fastDot = CurveDot(withCache, { x: 1, r: 10, fill: reuse, stroke: "#101722", strokeWidth: 3 });
  const input = Counter({ id: "input", x: 1565, y: 417, value: 1, prefix: "n = ", size: 46, fill: paper });
  const smooth = (...animations: Parameters<typeof step>[0][]) =>
    parallel(...animations.map(animation => step(animation, 1, { ease: "inOutCubic" })));
  const scene = timeline(t => {
    t.play(Create(axes), 0.8);
    t.wait(0.45);
    t.play(smooth(Create(withoutCache), Create(withCache)), 3.75);
    t.play(smooth(FadeIn(slowDot), FadeIn(fastDot), FadeIn(input)), 0.4);
    t.play(smooth(MoveAlongPath(slowDot, withoutCache, { to: last }),
      MoveAlongPath(fastDot, withCache, { to: last }), CountTo(input, last)), 3.25);
  });
  const reveal = (at: number, duration: number) => easings.outCubic(Math.max(0, Math.min(1, (time - at) / duration)));
  const current = scene.at(time).objects.find(object => object.id === "input")?.value ?? 1;
  const n = Math.round(current);
  const stats = timeline(t => {
    t.add(Counter({ x: 1565, y: 572, value: naive(n), size: 74, fill: repeat }),
      Counter({ x: 1565, y: 779, value: memoized(n), size: 74, fill: reuse }));
  });
  const [scanX] = axes.c2p(current, 0);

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
      <text x="1808" y="105" textAnchor="end">03 / 04</text>
      <text x="112" y="1010">COUNT EVERY CALL, INCLUDING CACHE HITS</text>
    </g>
    <path d="M1616 1002h36 m16 0h36 m16 0h36" stroke={reuse} strokeWidth="4" />
    <path d="M1772 1002h36" stroke={rule} strokeWidth="4" />
    <text x="108" y="240" fontSize="72" letterSpacing="-2" fill={paper}>Same answer. Far fewer calls.</text>
    <text x="112" y="307" fontSize="35" fill={muted}>Watch the gap widen as the input grows.</text>
    <rect x="1322" y="377" width="486" height="529" rx="18" fill="#142030" stroke={rule} strokeWidth="2" />
    <path d="M1358 459H1772 M1358 665H1772" stroke={rule} />
    <g opacity={reveal(0.15, 0.64)} fill={muted} fontSize="23">
      <text x="234" y="360" letterSpacing="1.8">CALLS (LOG SCALE)</text>
      {["1", "100", "10k", "1M"].map((label, i) =>
        <text key={label} x="207" y={axes.c2p(0, 2 * i)[1]} textAnchor="end" dominantBaseline="central">{label}</text>)}
      {[0, 5, 10, 15, 20, 25, 30].map(value =>
        <text key={value} x={axes.c2p(value, 0)[0]} y="862" textAnchor="middle">{value}</text>)}
      <text x="727" y="904" textAnchor="middle" letterSpacing="1.8">INPUT n</text>
    </g>
    <g opacity={reveal(1.25, 0.7)} fontWeight="500" textAnchor="middle">
      <text x="1565" y="518" fontSize="25" letterSpacing="1.8" fill={repeat}>NAIVE RECURSION</text>
      <text x="1565" y="638" fontSize="27" fill={muted}>Exponential growth</text>
      <text x="1565" y="726" fontSize="25" letterSpacing="1.8" fill={reuse}>WITH MEMOIZATION</text>
      <text x="1565" y="845" fontSize="27" fill={muted}>Linear growth</text>
    </g>
    <line x1={scanX} x2={scanX} y1="378" y2="826" stroke={paper} strokeDasharray="4 9" opacity={0.46 * reveal(5, 0.4)} />
    <Scene scene={scene} time={time} width={1920} height={1080} />
    <g opacity={reveal(5, 0.4)}><Scene scene={stats} time={time} width={1920} height={1080} /></g>
  </svg>;
}
