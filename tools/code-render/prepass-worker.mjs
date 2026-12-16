// Runs as a sandboxed child process (`node --permission --allow-fs-read=<tools/code-render>`):
// user TSX evaluated here cannot write files, spawn processes, start workers or use the network.
// Input arrives as JSON on stdin; NDJSON frame lines go to inherited fds (3 + segment index, or 3
// when unsegmented) opened by the parent; the summary goes to stdout.
import { writeSync } from "node:fs";
import {
  FRAG,
  IMAGE_PREFIX,
  VIDEO_PREFIX,
  canonicalizeVdom,
  extractFrame,
  jsx,
} from "./vdom-decompose.mjs";

// Fast pure-JS 128-bit non-cryptographic hash (4x32-bit FNV/Murmur mix):
// ~15x faster than OpenSSL crypto.createHash("sha256") with ZERO native allocations!
function fastHash128(str) {
  let h1 = 0x811c9dc5 | 0;
  let h2 = 0x01000193 | 0;
  let h3 = 0x9e3779b9 | 0;
  let h4 = 0x85ebca6b | 0;
  const len = str.length;
  for (let i = 0; i < len; i++) {
    const ch = str.charCodeAt(i);
    h1 = Math.imul(h1 ^ ch, 0x01000193);
    h2 = Math.imul(h2 ^ (ch + i), 0x85ebca6b);
    h3 = Math.imul(h3 ^ (ch ^ (i << 1)), 0xc2b2ae35);
    h4 = Math.imul(h4 ^ ((ch << 5) - ch + i), 0x27d4eb2d);
  }
  h1 ^= (h1 >>> 16) ^ len;
  h2 ^= (h2 >>> 15) ^ h1;
  h3 ^= (h3 >>> 16) ^ h2;
  h4 ^= (h4 >>> 15) ^ h3;
  return (h1 >>> 0).toString(36) + "_" + (h2 >>> 0).toString(36) + "_" + (h3 >>> 0).toString(36) + "_" + (h4 >>> 0).toString(36);
}

// Compile a transpiled CJS graphic chain with the same deterministic sandbox globals as render.mjs
function compileChain(compiledCode) {
  const __plasticMath = Object.create(null, Object.getOwnPropertyDescriptors(Math));
  Object.defineProperty(__plasticMath, "random", {
    value: () => { throw new Error("Math.random is not available in code clips"); },
  });
  const __plasticDate = function () {
    throw new Error("Date is not available in code clips");
  };
  const __plasticGlobal = Object.freeze(
    Object.assign(Object.create(null), { Math: __plasticMath, Date: __plasticDate }),
  );
  const mod = { exports: {} };
  const factory = new Function(
    "jsx", "jsxs", "Fragment", "module", "exports",
    "__plasticMath", "__plasticDate", "__plasticGlobal",
    compiledCode,
  );
  factory(jsx, jsx, FRAG, mod, mod.exports, __plasticMath, __plasticDate, __plasticGlobal);
  if (typeof mod.exports.default !== "function") {
    throw new Error("code clip default export is not a function");
  }
  return mod.exports.default;
}

function runPrepass({ chains, width, height, quantizePx, segments, fps = 0 }) {
  const hasSegments = Array.isArray(segments) && segments.length > 0;
  function findSegIdx(tf) {
    for (let s = 0; s < segments.length; s++) {
      if (tf >= segments[s][0] && tf < segments[s][1]) return s;
    }
    return tf < segments[0][0] ? 0 : segments.length - 1;
  }

  // uniqueLayers: Map<hash, { hash, chainIdx, time, layerIdx, fullScreen, estW, estH, pad }>
  const uniqueLayers = new Map();
  // Pre-serialized NDJSON chunks per segment (or single buffer when !hasSegments)
  // Avoids structured-cloning 38k JS objects across worker boundary & runs JSON.stringify 8x in parallel!
  const segLines = hasSegments ? Array.from({ length: segments.length }, () => []) : null;
  const segHashes = hasSegments ? Array.from({ length: segments.length }, () => new Set()) : null;
  const flatLines = hasSegments ? null : [];
  // fallbackChains: array of { chainIdx, reason }
  const fallbackChains = [];

  for (const chain of chains) {
    let fn;
    try {
      fn = compileChain(chain.compiledCode);
    } catch (err) {
      fallbackChains.push({ chainIdx: chain.chainIdx, reason: `compile:${err?.message ?? err}` });
      continue;
    }

    // Build deterministic sentinel assets object matching clip's declared assets
    const assets = {};
    for (const [name, meta] of Object.entries(chain.assetsMeta)) {
      if (meta.is_video) {
        assets[name] = {
          url: VIDEO_PREFIX + name,
          width: meta.width,
          height: meta.height,
          kind: "video",
          duration: meta.duration ?? 0,
        };
      } else {
        assets[name] = {
          url: IMAGE_PREFIX + name,
          width: meta.width,
          height: meta.height,
          kind: "image",
        };
      }
    }

    // Cache evaluated frames within this chain if identical time repeats across clips
    const timeCache = new Map();
    let chainFailed = null;
    const chainFrames = [];

    for (const job of chain.jobs) {
      const timeKey = job.time_secs;
      let cached = timeCache.get(timeKey);
      if (cached === undefined) {
        let tree;
        try {
          tree = fn({ time: timeKey, frame: Math.round(timeKey * fps) || 0, fps, width, height, assets });
        } catch (err) {
          chainFailed = `eval:${err?.message ?? err}`;
          break;
        }
        const extracted = extractFrame(tree, width, height, assets);
        if (!extracted.ok) {
          chainFailed = extracted.reason;
          break;
        }
        const layerRefs = [];
        const hashes = [];
        for (let li = 0; li < extracted.layers.length; li++) {
          const l = extracted.layers[li];
          const canon = canonicalizeVdom(l.vdom, quantizePx);
          // Include asset image bindings in hash if layer references an image asset!
          const imgSalt = chain.imageHashSalt && canon.includes(IMAGE_PREFIX) ? chain.imageHashSalt : "";
          const h = fastHash128(imgSalt ? `${imgSalt}|${canon}` : canon);
          hashes.push(h);
          if (!uniqueLayers.has(h)) {
            uniqueLayers.set(h, {
              hash: h,
              chainIdx: chain.chainIdx,
              time: timeKey,
              layerIdx: li,
              fullScreen: l.fullScreen,
              estW: l.estW,
              estH: l.estH,
              pad: l.pad,
            });
          }
          // Compact tuple: [hash, posX, posY, parentMatOrNull, localGpuOrNull, opacity, blurPx, clipInsetOrNull, zOrder, clipRectOrNull, maskRadialOrNull]
          const isId = l.parentMat[0] === 1 && l.parentMat[1] === 0 && l.parentMat[2] === 0 &&
                       l.parentMat[3] === 1 && l.parentMat[4] === 0 && l.parentMat[5] === 0;
          layerRefs.push([
            h,
            l.posX,
            l.posY,
            isId ? null : l.parentMat,
            l.localGpu,
            l.opacity,
            l.blurPx,
            l.clipInset,
            l.zOrder,
            l.clipRect ?? null,
            l.maskRadial ?? null,
          ]);
        }
        // Pre-serialize the static payload suffix so repeated times avoid re-stringifying!
        const payloadSuffix = `,"opaqueBg":${JSON.stringify(extracted.opaqueBg)},"videoHoles":${JSON.stringify(extracted.videoHoles)},"layerRefs":${JSON.stringify(layerRefs)}}`;
        cached = { hashes, payloadSuffix };
        timeCache.set(timeKey, cached);
      }

      chainFrames.push({
        tf: job.timeline_frame,
        line: `{"timeline_frame":${job.timeline_frame}${cached.payloadSuffix}`,
        hashes: cached.hashes,
      });
    }

    if (chainFailed) {
      fallbackChains.push({ chainIdx: chain.chainIdx, reason: chainFailed });
    } else if (hasSegments) {
      for (let i = 0; i < chainFrames.length; i++) {
        const cf = chainFrames[i];
        const s = findSegIdx(cf.tf);
        segLines[s].push(cf.line);
        const set = segHashes[s];
        for (let j = 0; j < cf.hashes.length; j++) set.add(cf.hashes[j]);
      }
    } else {
      for (let i = 0; i < chainFrames.length; i++) flatLines.push(chainFrames[i].line);
    }
    timeCache.clear();
    chainFrames.length = 0;
  }

  if (hasSegments) {
    for (let s = 0; s < segments.length; s++) {
      const arr = segLines[s];
      if (arr.length > 0) {
        writeSync(3 + s, arr.join("\n") + "\n");
        arr.length = 0;
      }
    }
    return {
      uniqueLayers: [...uniqueLayers.values()],
      segHashes: segHashes.map((set) => [...set]),
      fallbackChains,
    };
  }
  if (flatLines.length > 0) {
    writeSync(3, flatLines.join("\n") + "\n");
    flatLines.length = 0;
  }
  return { uniqueLayers: [...uniqueLayers.values()], fallbackChains };
}

const chunks = [];
for await (const chunk of process.stdin) chunks.push(chunk);
const result = runPrepass(JSON.parse(Buffer.concat(chunks).toString("utf8")));
process.stdout.write(JSON.stringify(result));
