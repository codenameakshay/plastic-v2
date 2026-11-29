import { timelineEasing } from "./easing.mjs";

function positiveDuration(n, name = "cue duration") {
  if (!Number.isFinite(n) || n <= 0) throw new RangeError(`${name} must be positive and finite`);
  return n;
}

function nonnegativeTime(n, name) {
  if (!Number.isFinite(n) || n < 0) throw new RangeError(`${name} must be finite and nonnegative`);
  return n;
}

function checkSpan(start, end) {
  if (!Number.isFinite(end)) throw new RangeError("timeline duration must be finite");
  if (end <= start) throw new RangeError("duration is too small at this position on the timeline");
}

export function step(animation, duration = 1, { ease = "linear" } = {}) {
  if (typeof animation?.prepare !== "function") throw new TypeError("step requires an animation");
  if (!timelineEasing(ease)) throw new RangeError(`unknown easing: ${ease}`);
  return group(positiveDuration(duration), [{ animation, start: 0, end: duration, ease }]);
}

function group(duration, events) {
  return Object.freeze({ duration, events: Object.freeze(events.map(Object.freeze)) });
}

const asGroup = value => Array.isArray(value?.events) ? value : step(value);

function combine(values, startAt) {
  if (!values.length) throw new RangeError("a cue group needs at least one cue");
  const events = [];
  let duration = 0;
  for (const [i, value] of values.entries()) {
    const child = asGroup(value);
    const start = startAt(i, duration);
    const end = start + child.duration;
    checkSpan(start, end);
    duration = Math.max(duration, end);
    for (const e of child.events) events.push(offsetEvent(e, time => start + time));
  }
  return group(duration, events);
}

// Map both endpoints so adjacent cues keep the same boundary after rescaling.
function offsetEvent(event, position) {
  const start = position(event.start);
  const end = position(event.end);
  checkSpan(start, end);
  return { ...event, start, end };
}

export const seq = (...values) => combine(values, (_, duration) => duration);
export const parallel = (...values) => combine(values, () => 0);
export const together = parallel;
export function stagger(delay, ...values) {
  nonnegativeTime(delay, "stagger delay");
  return combine(values, i => i * delay);
}

function valueAt(keyframes, time, initial) {
  if (!keyframes) return initial;
  for (let i = keyframes.length - 1; i >= 0; i--) {
    const { start, end, ease, sample } = keyframes[i];
    if (time < start) continue;
    const progress = time >= end ? 1 : (time - start) / (end - start);
    return sample(ease(progress), progress);
  }
  return initial;
}

function stateAt({ target, tracks, visible }, time) {
  const state = target.kind === "camera" ? { ...target } : { ...target, visible };
  for (const [key, keyframes] of tracks) state[key] = valueAt(keyframes, time, state[key]);
  return state;
}

export function timeline(build) {
  const objects = new Map();
  const ids = new Set();
  const events = [];
  let view = null;
  let duration = 0;
  let sealed = false;

  function register(target, start = null) {
    const record = objects.get(target);
    if (record) return record;
    const next = { target, start, visible: true, tracks: new Map() };
    if (target.kind === "camera") {
      if (view) throw new TypeError("a timeline can have only one camera");
      view = next;
    } else {
      if (target.id != null && ids.has(target.id)) throw new TypeError(`duplicate shape id: ${target.id}`);
      ids.add(target.id);
    }
    objects.set(target, next);
    return next;
  }

  function open() {
    if (sealed) throw new TypeError("timeline builder is closed");
  }

  build(Object.freeze({
    add(...targets) {
      open();
      for (const target of targets) register(target);
    },
    wait(durationToWait) {
      open();
      const end = duration + positiveDuration(durationToWait, "wait duration");
      checkSpan(duration, end);
      duration = end;
    },
    play(value, length, options) {
      open();
      const isGroup = Array.isArray(value?.events);
      if (isGroup && options !== undefined) throw new TypeError("set the easing on each step in a group");
      const cue = isGroup ? value : step(value, length, options);
      const span = length === undefined ? cue.duration : positiveDuration(length);
      const end = duration + span;
      checkSpan(duration, end);
      const position = cue.duration === span ? n => duration + n : n => duration + n / cue.duration * span;
      const scheduled = cue.events.map(e => offsetEvent(e, position));
      for (const e of scheduled) events.push(e);
      duration = end;
    },
  }));
  sealed = true;

  // Stable sort preserves declaration order for simultaneous starts.
  events.sort((a, b) => a.start - b.start);
  for (const { animation: { target, incoming }, start } of events) {
    const record = register(target, start);
    if (incoming && record.start === start) record.visible = false;
  }
  for (const { animation: { target, prepare }, start, end, ease } of events) {
    const record = objects.get(target);
    const base = stateAt(record, start);
    for (const [key, sample] of Object.entries(prepare(base))) {
      const keyframes = record.tracks.get(key) ?? [];
      if (keyframes.length && start < keyframes.at(-1).end) {
        throw new RangeError(`overlapping ${key} animations on ${target.id ?? target.kind}`);
      }
      keyframes.push({ start, end, ease: timelineEasing(ease), sample });
      record.tracks.set(key, keyframes);
    }
  }

  const shapes = [...objects.values()].filter(record => record !== view);
  return Object.freeze({
    duration,
    at(time) {
      nonnegativeTime(time, "sample time");
      return { objects: shapes.map(record => stateAt(record, time)), camera: view && stateAt(view, time) };
    },
  });
}
