#!/usr/bin/env node
/**
 * Converts baked collision hits (`*.hits.json`) into a crisp 48 kHz stereo WAV.
 * Zero external dependencies. Deterministic seeded variation.
 *
 * Usage:
 *   node synth-audio.mjs --hits baked.hits.json --out hits.wav
 */

import fs from "node:fs";
import path from "node:path";

const args = process.argv.slice(2);
function getArg(name, fallback = null) {
  const i = args.indexOf(name);
  return i >= 0 && i + 1 < args.length ? args[i + 1] : fallback;
}

const hitsPath = getArg("--hits", "baked.hits.json");
const outPath = getArg("--out", "hits.wav");
const SR = 48000;

const data = JSON.parse(fs.readFileSync(hitsPath, "utf8"));
const duration = data.duration || 24.0;
const nSamples = Math.ceil((duration + 0.5) * SR);
const left = new Float32Array(nSamples);
const right = new Float32Array(nSamples);

// Seeded PRNG
let seed = 918273645 >>> 0;
function rng() {
  seed = (seed + 0x6d2b79f5) >>> 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}

function slowMoFactor(tv) {
  const sm = data.slowMo;
  if (!sm || tv <= sm.start || tv >= sm.end) return 1.0;
  const x = (tv - sm.start) / (sm.end - sm.start);
  let w = 1;
  if (x < 0.16) w = 0.5 - 0.5 * Math.cos((x / 0.16) * Math.PI);
  else if (x > 0.84) w = 0.5 - 0.5 * Math.cos(((1 - x) / 0.16) * Math.PI);
  return 1 - (1 - sm.factor) * w;
}

function addSample(startIdx, pan, gain, fn, durSec) {
  const len = Math.floor(durSec * SR);
  const p = (pan * 0.72 + 1) * 0.5; // [0.14 .. 0.86] for natural room width
  const gL = gain * Math.cos(p * Math.PI * 0.5);
  const gR = gain * Math.sin(p * Math.PI * 0.5);
  for (let i = 0; i < len; i++) {
    const idx = startIdx + i;
    if (idx < 0 || idx >= nSamples) break;
    const s = fn(i / SR);
    left[idx] += s * gL;
    right[idx] += s * gR;
  }
}

// Track per-window hit density to prevent muddy buildup during the dense flood
const bucketMs = 15;
const bucketCount = new Map();

function synthesizeHit(hit) {
  const tv = hit.tv;
  if (tv < 0 || tv >= duration) return;

  const bKey = Math.floor((tv * 1000) / bucketMs) * 10 + (hit.k === "glass" ? 1 : hit.k === "brass" ? 2 : hit.k === "wood" ? 3 : 0);
  const cur = bucketCount.get(bKey) || 0;
  const limit = hit.k === "ball" ? 4 : 3;
  if (cur >= limit) return;
  bucketCount.set(bKey, cur + 1);

  const sm = slowMoFactor(tv);
  // Subtle pitch & stretch shift during slow-motion feels hypnotic & physical
  const pitch = 0.62 + 0.38 * sm;
  const timeStretch = 1 / (0.62 + 0.38 * sm);
  const startIdx = Math.floor(tv * SR);
  const vel = Math.min(1, hit.s / 7.5);
  const baseGain = Math.pow(vel, 0.82) * (0.65 + 0.35 * sm);
  const jitter = 0.88 + rng() * 0.24;

  if (hit.k === "wood") {
    const f1 = (210 + rng() * 65) * jitter * pitch;
    const f2 = (560 + rng() * 140) * jitter * pitch;
    const f3 = (1280 + rng() * 280) * jitter * pitch;
    addSample(
      startIdx,
      hit.x,
      baseGain * 0.30,
      (t) =>
        0.55 * Math.sin(2 * Math.PI * f1 * t) * Math.exp(-t * 28 / timeStretch) +
        0.30 * Math.sin(2 * Math.PI * f2 * t) * Math.exp(-t * 58 / timeStretch) +
        0.15 * Math.sin(2 * Math.PI * f3 * t) * Math.exp(-t * 140 / timeStretch) +
        0.12 * (rng() * 2 - 1) * Math.exp(-t * 260),
      0.16 * timeStretch
    );
  } else if (hit.k === "brass") {
    const f1 = (1180 + rng() * 180) * jitter * pitch;
    const f2 = f1 * 2.13;
    const f3 = f1 * 3.41;
    addSample(
      startIdx,
      hit.x,
      baseGain * 0.14,
      (t) =>
        0.50 * Math.sin(2 * Math.PI * f1 * t) * Math.exp(-t * 26 / timeStretch) +
        0.32 * Math.sin(2 * Math.PI * f2 * t) * Math.exp(-t * 48 / timeStretch) +
        0.18 * Math.sin(2 * Math.PI * f3 * t) * Math.exp(-t * 82 / timeStretch),
      0.18 * timeStretch
    );
  } else if (hit.k === "glass") {
    // Resonant borosilicate crystal jar ping — signature hero sound!
    const jarPitch = [1.0, 0.96, 1.04, 1.09, 0.93][Math.min(4, Math.max(0, Math.round((hit.x + 1) * 2)))];
    const f1 = (1950 + rng() * 240) * jarPitch * pitch;
    const f2 = f1 * 1.62;
    const f3 = f1 * 2.74;
    addSample(
      startIdx,
      hit.x,
      baseGain * 0.22,
      (t) =>
        0.58 * Math.sin(2 * Math.PI * f1 * t) * Math.exp(-t * 14 / timeStretch) +
        0.27 * Math.sin(2 * Math.PI * f2 * t) * Math.exp(-t * 26 / timeStretch) +
        0.15 * Math.sin(2 * Math.PI * f3 * t) * Math.exp(-t * 52 / timeStretch) +
        0.08 * (rng() * 2 - 1) * Math.exp(-t * 360),
      0.34 * timeStretch
    );
  } else {
    // Ball-on-ball glossy acrylic/ceramic marble click
    const f1 = (980 + rng() * 320) * jitter * pitch;
    const f2 = (2320 + rng() * 520) * jitter * pitch;
    addSample(
      startIdx,
      hit.x,
      baseGain * 0.16,
      (t) =>
        0.52 * Math.sin(2 * Math.PI * f1 * t) * Math.exp(-t * 95 / timeStretch) +
        0.34 * Math.sin(2 * Math.PI * f2 * t) * Math.exp(-t * 165 / timeStretch) +
        0.14 * (rng() * 2 - 1) * Math.exp(-t * 420),
      0.065 * timeStretch
    );
  }
}

for (const hit of data.hits || []) {
  synthesizeHit(hit);
}

// Subtle mechanical brass gate click on lane changes
for (const ge of data.gateEvents || []) {
  const tv = ge.tv;
  if (tv < 0 || tv >= duration) continue;
  const startIdx = Math.floor(tv * SR);
  const f = 420 + (ge.jar || 0) * 35;
  addSample(
    startIdx,
    (ge.x || 0) * 0.35,
    0.09,
    (t) =>
      0.65 * Math.sin(2 * Math.PI * f * t) * Math.exp(-t * 85) +
      0.35 * (rng() * 2 - 1) * Math.exp(-t * 380),
    0.055
  );
}

// Soft crystalline room tick when the final hero ball settles into place
if (data.countEvents && data.countEvents.length > 0) {
  const last = data.countEvents[data.countEvents.length - 1];
  const tv = last.tv ?? last[0];
  const startIdx = Math.floor((tv + 0.08) * SR);
  const f1 = 1046.5; // C6
  const f2 = 1567.98; // G6
  addSample(
    startIdx,
    0.35,
    0.16,
    (t) =>
      0.62 * Math.sin(2 * Math.PI * f1 * t) * Math.exp(-t * 3.8) +
      0.38 * Math.sin(2 * Math.PI * f2 * t) * Math.exp(-t * 5.2),
    1.1
  );
}

// Subtle Schroeder-style warm room reverb tail (3 tiny early-reflection taps + soft diffusion)
const delaySamples = [Math.floor(SR * 0.017), Math.floor(SR * 0.031), Math.floor(SR * 0.049), Math.floor(SR * 0.073)];
const revL = new Float32Array(nSamples);
const revR = new Float32Array(nSamples);
for (let i = 0; i < nSamples; i++) {
  let eL = 0,
    eR = 0;
  for (let d = 0; d < delaySamples.length; d++) {
    const j = i - delaySamples[d];
    if (j >= 0) {
      const g = [0.16, 0.11, 0.075, 0.045][d];
      eL += (d % 2 === 0 ? left[j] : right[j]) * g;
      eR += (d % 2 === 0 ? right[j] : left[j]) * g;
    }
  }
  revL[i] = left[i] + eL * 0.72;
  revR[i] = right[i] + eR * 0.72;
}

// Soft limiter / normalize to -1.5 dBFS peak
let peak = 0;
for (let i = 0; i < nSamples; i++) {
  const aL = Math.abs(revL[i]);
  const aR = Math.abs(revR[i]);
  if (aL > peak) peak = aL;
  if (aR > peak) peak = aR;
}
const norm = peak > 0.001 ? Math.min(1.8, 0.84 / peak) : 1.0;

// Write 16-bit PCM stereo WAV
const dataLen = nSamples * 4;
const wav = Buffer.allocUnsafe(44 + dataLen);
wav.write("RIFF", 0);
wav.writeUInt32LE(36 + dataLen, 4);
wav.write("WAVE", 8);
wav.write("fmt ", 12);
wav.writeUInt32LE(16, 16);
wav.writeUInt16LE(1, 20); // PCM
wav.writeUInt16LE(2, 22); // stereo
wav.writeUInt32LE(SR, 24);
wav.writeUInt32LE(SR * 4, 28);
wav.writeUInt16LE(4, 32);
wav.writeUInt16LE(16, 34);
wav.write("data", 36);
wav.writeUInt32LE(dataLen, 40);

for (let i = 0; i < nSamples; i++) {
  const sL = Math.tanh(revL[i] * norm * 1.05);
  const sR = Math.tanh(revR[i] * norm * 1.05);
  wav.writeInt16LE(Math.round(Math.max(-1, Math.min(1, sL)) * 32767), 44 + i * 4);
  wav.writeInt16LE(Math.round(Math.max(-1, Math.min(1, sR)) * 32767), 44 + i * 4 + 2);
}

fs.mkdirSync(path.dirname(path.resolve(outPath)), { recursive: true });
fs.writeFileSync(outPath, wav);
console.log(`Wrote ${outPath} (${(wav.length / 1024 / 1024).toFixed(2)} MB, peak=${peak.toFixed(3)}, hits=${(data.hits || []).length}, gates=${(data.gateEvents || []).length})`);
