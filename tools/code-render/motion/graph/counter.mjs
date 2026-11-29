import { clamp } from "../easing.mjs";
import { Text } from "../shapes.mjs";
import { animate, lerp, track } from "./animate.mjs";
import { groupDigits, valueStyle } from "./style.mjs";

const formatters = new WeakMap();

function count(value) {
  if (!Number.isFinite(value) || Math.abs(value) >= 1e21) throw new RangeError("counter value must be finite and smaller than 1e21 in magnitude");
  return value;
}

export function Counter({ value = 0, decimals = 0, prefix = "", suffix = "", ...style } = {}) {
  if (!Number.isInteger(decimals) || decimals < 0 || decimals > 100) throw new RangeError("decimals must be an integer from 0 to 100");
  const before = String(prefix);
  const after = String(suffix);
  const format = value => {
    const text = value.toFixed(decimals);
    return before + groupDigits(Number(text) === 0 && text.startsWith("-") ? text.slice(1) : text) + after;
  };
  const counter = Object.freeze({ ...Text({ ...valueStyle, ...style, text: format(count(value)) }), value });
  formatters.set(counter, format);
  return counter;
}

export function CountTo(counter, value) {
  const format = formatters.get(counter);
  if (!format) throw new TypeError("CountTo requires a Counter");
  count(value);
  return animate(counter, state => {
    const at = track(state.value, value, (a, b, u) => lerp(a, b, clamp(u)));
    return { value: at, text: (u, p) => format(at(u, p)) };
  });
}
