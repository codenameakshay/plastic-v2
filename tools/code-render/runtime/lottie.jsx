import { useLayoutEffect, useRef } from "react";
import lottie from "lottie-web";
import { allowed, errors } from "./core.js";

let mounts = 0;

const check = (data) => {
  if (!data || typeof data !== "object" || Array.isArray(data)) throw new Error("Lottie animationData must be the exported animation object");
  const { fr, ip, op } = data;
  if (!(fr > 0)) throw new Error("Lottie animationData needs a positive frame rate 'fr'");
  if (typeof ip !== "number" || typeof op !== "number") throw new Error("Lottie animationData needs numeric in and out frames 'ip' and 'op'");
  if (Math.floor(op - ip) <= 0) throw new Error("Lottie animationData needs 'op' to be at least one frame after 'ip'");
  const scan = (v) => {
    if (Array.isArray(v)) return v.forEach(scan);
    if (!v || typeof v !== "object") return;
    if (typeof v.x === "string") throw new Error("Lottie property expressions are unavailable: bake expressions to keyframes before export.");
    if (v.rn === 1) throw new Error("Lottie text animators with randomized order ('rn': 1) draw their letter order from unseeded randomness.");
    Object.values(v).forEach(scan);
  };
  scan(data);
  return { fr, total: Math.floor(op - ip) };
};

// The animation is rebuilt and parked on one frame every render, so a frame depends only on `time`.
export function Lottie({ animationData, className, id, loop = false, style, time }) {
  const host = useRef(null);
  const anim = useRef(null);
  useLayoutEffect(() => {
    anim.current?.destroy();
    anim.current = null;
    try {
      if (typeof time !== "number" || !Number.isFinite(time)) throw new Error("Lottie time must be a finite number of seconds");
      const { fr, total } = check(animationData);
      lottie.setIDPrefix(`plastic_lottie_${++mounts}_`);
      anim.current = lottie.loadAnimation({
        container: host.current,
        renderer: "svg",
        loop: false,
        autoplay: false,
        animationData,
        rendererSettings: { progressiveLoad: false, hideOnTransparent: false },
      });
      if (!anim.current.isLoaded) throw new Error("Lottie animation data did not load; provide a complete exported animation object");
      const f = time * fr;
      anim.current.goToAndStop(loop ? ((f % total) + total) % total : Math.min(total - 1, Math.max(0, f)), true);
    } catch (e) {
      errors.push(e instanceof Error ? e.message : String(e));
    }
  });
  useLayoutEffect(() => () => anim.current?.destroy(), []);
  return <div ref={host} className={className} id={id} style={{ display: "block", width: "100%", height: "100%", ...style }} />;
}
allowed.add(Lottie);
