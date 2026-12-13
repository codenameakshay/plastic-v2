// Shutter motion blur: average `samples` renders of the scene over the shutter interval.
// Copies are added with mix-blend-mode plus-lighter inside isolated groups. Plus-lighter sums
// premultiplied colour and alpha, so weights that add to 1 give the exact average, also for
// transparent graphics over video. Chromium keeps each group in 8 bits, so one flat group of n
// copies at opacity 1/n can be off by n/2 levels (4 levels for 8 copies). Instead the copies are
// averaged in pairs: halves of the list are nested groups weighted by their share of the samples.
// Identical copies then come out within 1 level of a plain render at any sample count.
// Sub-times come from `time` alone, so a frame never depends on the frames drawn before it.

import { createElement as h } from "react";
import { allowed } from "../runtime/core.js";

export const MIN_SAMPLES = 2;
export const MAX_SAMPLES = 64;

// Times to draw for the frame at `time`. The interval is centred on `time`, so the
// blurred scene keeps the sharp scene's centre. Times before 0 clamp to 0.
export function blurTimes(time, fps = 30, shutter = 180, samples = 8) {
  const raw = Math.round(Number(samples));
  const n = Number.isNaN(raw) ? 8 : Math.min(MAX_SAMPLES, Math.max(MIN_SAMPLES, raw));
  const interval = Math.max(0, Math.min(360, shutter)) / 360 / fps;
  if (!(interval > 0) || !Number.isFinite(interval)) return [time];
  return Array.from({ length: n }, (_, k) => Math.max(0, time + interval * ((k + 0.5) / n - 0.5)));
}

// <MotionBlur time={time} render={t => <Scene time={t} />} /> (fps 30, shutter 180 degrees, 8 samples).
// Cost is `samples` times the DOM and paint work of one render. Shutter 0 draws one plain frame.
// The wrapper fills its positioned parent; wrap only the layer that moves.
export function MotionBlur({ time, render, fps = 30, shutter = 180, samples = 8 }) {
  const times = blurTimes(time, fps, shutter, samples);
  return times.length === 1 ? render(times[0]) : average(times, render, 1, 0);
}

function average(times, render, weight, key) {
  const style = { position: "absolute", inset: 0, isolation: "isolate",
    ...(weight < 1 && { opacity: weight, mixBlendMode: "plus-lighter" }) };
  if (times.length === 1) return h("div", { key, style }, render(times[0]));
  const half = times.length >> 1;
  return h("div", { key, style },
    average(times.slice(0, half), render, half / times.length, 0),
    average(times.slice(half), render, (times.length - half) / times.length, 1));
}

allowed.add(MotionBlur);
