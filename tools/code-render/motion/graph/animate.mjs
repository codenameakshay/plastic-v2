import { Create as createShape } from "../animations.mjs";

const reveals = new WeakMap();

export function withCreate(target, reveal) {
  reveals.set(target, reveal);
  return target;
}

export const Create = target => reveals.get(target)?.() ?? createShape(target);

export const lerp = (a, b, u) => (1 - u) * a + u * b;

export const track = (from, to, sample = lerp) =>
  (u, progress) => progress === 0 ? from : progress === 1 ? to : sample(from, to, u);

export const animate = (target, prepare, incoming = false) => Object.freeze({ target, prepare, incoming });
