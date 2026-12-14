import { test } from "node:test";
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { createServer as createTcpServer } from "node:net";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const run = promisify(execFile);
const script = fileURLToPath(new URL("capture.mjs", import.meta.url));

async function withPage(html, check) {
  const dir = await mkdtemp(path.join(os.tmpdir(), "plastic-capture-"));
  const server = createServer((req, res) => {
    res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
    res.end(html);
  });
  try {
    await new Promise((resolve, reject) => {
      server.once("error", reject);
      server.listen(0, "127.0.0.1", resolve);
    });
    await check(async (name, ...options) => {
      const out = path.join(dir, name);
      const url = `http://127.0.0.1:${server.address().port}`;
      const { stdout, stderr } = await run(process.execPath, [script, url, out, ...options], {
        timeout: 100_000,
      });
      const result = JSON.parse(stdout);
      const png = await readFile(out);
      assert.equal(result.width, png.readUInt32BE(16));
      assert.equal(result.height, png.readUInt32BE(20));
      return {
        result, stderr,
        pixels: async () => {
          const { stdout } = await run("ffmpeg", [
            "-nostdin", "-v", "error", "-i", out, "-pix_fmt", "rgb24", "-f", "rawvideo", "-",
          ], { encoding: "buffer", maxBuffer: 12 * 1024 * 1024 });
          return (x, y) => [...stdout.subarray((y * result.width + x) * 3, (y * result.width + x) * 3 + 3)];
        },
      };
    });
  } finally {
    await new Promise((r) => server.close(r));
    await rm(dir, { recursive: true, force: true });
  }
}

test("capture reports actual selector screenshot pixel dimensions", {timeout:30000}, async () => {
  const dir = await mkdtemp(path.join(os.tmpdir(), "plastic-capture-"));
  const server = createServer((req,res) => res.end('<!doctype html><title>capture proof</title><div id="subject" style="width:15.3px;height:20.7px;background:red"></div>'));
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  try {
    const out = path.join(dir,"capture.png");
    const {stdout} = await promisify(execFile)(process.execPath, [new URL("capture.mjs",import.meta.url).pathname, `http://127.0.0.1:${server.address().port}`,out,"--selector","#subject","--scale","1.5"]);
    const result = JSON.parse(stdout);
    const bytes = await readFile(out);
    assert.equal(result.width, bytes.readUInt32BE(16));
    assert.equal(result.height, bytes.readUInt32BE(20));
    assert.equal(result.title,"capture proof");
    assert.equal(result.status,200);
  } finally {
    await new Promise((r) => server.close(r));
    await rm(dir,{recursive:true,force:true});
  }
});

test("force dark actually darkens an unthemed page", { timeout: 220_000 }, async () => {
  await withPage('<!doctype html><body style="margin:0;background:white;color:black">Light only</body>', async (capture) => {
    const opts = ["--width", "96", "--height", "80", "--scale", "1"];
    const dark = await capture("dark.png", ...opts, "--theme", "dark");
    assert.deepEqual((await dark.pixels())(15, 60), [255, 255, 255]);
    const forced = await capture("forced.png", ...opts, "--theme", "force-dark");
    assert.ok((await forced.pixels())(15, 60).every((channel) => channel < 80));
  });
});

test("capture waits for a finite entrance but honors the motion preference", { timeout: 220_000 }, async () => {
  await withPage(`<!doctype html><style>
    body { margin:0; background:white }
    #entrant { animation: enter 2.2s steps(1,end) forwards; height:30px; background:red; opacity:0 }
    #reduced { height:30px; background:blue }
    @media (prefers-reduced-motion: reduce) { #reduced { background:lime } }
    @keyframes enter { to { opacity:1 } }
  </style><div id="entrant"></div><div id="reduced"></div>`, async (capture) => {
    const opts = ["--width", "96", "--height", "80", "--scale", "1"];
    const reduced = await capture("reduced.png", ...opts);
    const full = await capture("motion.png", ...opts, "--full-motion");
    const reducedPixel = await reduced.pixels();
    const fullPixel = await full.pixels();
    assert.deepEqual(reducedPixel(12, 10), [255, 0, 0]);
    assert.deepEqual(fullPixel(12, 10), [255, 0, 0]);
    assert.deepEqual(reducedPixel(12, 45), [0, 255, 0]);
    assert.deepEqual(fullPixel(12, 45), [0, 0, 255]);
  });
});

test("selector capture waits for the entrance triggered by scrolling to it", { timeout: 110_000 }, async () => {
  await withPage(`<!doctype html><style>
    body { margin:0; height:600px; background:white }
    #target { position:absolute; top:480px; width:80px; height:50px; background:red; opacity:0 }
    .run { animation:enter 1.3s steps(1,end) forwards }
    @keyframes enter { to { opacity:1 } }
  </style><div id="target"></div>
    <script>addEventListener("scroll", () => {
      if (scrollY > 300) document.getElementById("target").classList.add("run");
    });</script>`, async (capture) => {
    const { pixels } = await capture("target.png", "--width", "96", "--height", "100", "--scale", "1", "--selector", "#target");
    assert.deepEqual((await pixels())(20, 20), [255, 0, 0]);
  });
});

test("full-page stitching keeps inset fixed footers and the gaps between snap points", { timeout: 110_000 }, async () => {
  await withPage(`<!doctype html><style>
    html { scroll-snap-type:y mandatory }
    body { margin:0 }
    section { height:180px; scroll-snap-align:start }
    #first { background:red } #second { background:lime } #third { background:white }
    #marker { position:absolute; top:130px; width:100%; height:6px; background:magenta }
    footer { position:fixed; bottom:12px; left:0; width:100%; height:12px }
    footer div { visibility:visible; height:100%; background:blue }
  </style><section id="first"></section><section id="second"></section><section id="third"></section><div id="marker"></div><footer><div></div></footer>`, async (capture) => {
    const { result, pixels } = await capture("snap.png", "--width", "96", "--height", "100", "--scale", "1", "--full-page");
    const pixel = await pixels();
    assert.equal(result.height, 540);
    assert.deepEqual(pixel(20, 132), [255, 0, 255]);
    assert.deepEqual(pixel(20, 140), [255, 0, 0]);
    assert.deepEqual(pixel(20, 320), [0, 255, 0]);
    assert.deepEqual(pixel(20, 70), [255, 0, 0]);
    assert.deepEqual(pixel(20, 522), [0, 0, 255]);
    assert.deepEqual(pixel(20, 535), [255, 255, 255]);
    assert.equal(Array.from({ length: result.height }, (_, y) => pixel(20, y).join()).filter((rgb) => rgb === "0,0,255").length, 12);
  });
});

test("full-page capture stitches scroll-revealed content and single fixed edges", { timeout: 110_000 }, async () => {
  await withPage(`<!doctype html><style>
    body { margin:0; background:white }
    header, footer { position:fixed; width:100%; height:12px; left:0 }
    header { top:0; background:red } footer { bottom:0; background:blue }
    section { margin-top:100px; height:140px }
    #sticky { position:sticky; top:0; height:70px; visibility:hidden; background:lime }
    #marker { position:absolute; top:315px; height:12px; width:100%; background:black }
  </style><header></header><section><div id="sticky"></div></section>
    <div id="marker"></div><div style="height:100px"></div><footer></footer>
    <script>addEventListener("scroll", () => {
      if (scrollY >= 100) document.getElementById("sticky").style.visibility = "visible";
    });</script>`, async (capture) => {
    const { result, pixels } = await capture("scroll.png", "--width", "96", "--height", "100", "--scale", "1.25", "--full-page");
    assert.deepEqual([result.width, result.height], [120, 425]);
    const pixel = await pixels();
    assert.deepEqual(pixel(20, 3), [255, 0, 0]);
    assert.deepEqual(pixel(20, 200), [0, 255, 0]);
    assert.deepEqual(pixel(20, 400), [0, 0, 0]);
    assert.deepEqual(pixel(20, 420), [0, 0, 255]);
    const line = Array.from({ length: result.height }, (_, y) => pixel(20, y).join(","));
    assert.equal(line.filter((p) => p === "255,0,0").length, 15);
    assert.equal(line.filter((p) => p === "0,0,255").length, 15);
  });
});

test("full-page capture lowers scale before truncating past the one-times cap", { timeout: 220_000 }, async () => {
  const opts = ["--width", "36", "--height", "4096", "--scale", "2", "--full-page"];
  await withPage(`<!doctype html><body style="margin:0;background:lime;height:9000px">
    <div style="position:absolute;top:8990px;width:100%;height:10px;background:red"></div>`, async (capture) => {
    const { result, pixels, stderr } = await capture("scaled.png", ...opts);
    assert.ok(result.scale >= 1 && result.scale < 2);
    assert.equal(result.height, 16384);
    assert.equal(result.warning, undefined);
    assert.equal(stderr, "");
    assert.deepEqual((await pixels())(20, result.height - 5), [255, 0, 0]);
  });
  await withPage('<!doctype html><body style="margin:0;background:lime;height:17000px">', async (capture) => {
    const { result, stderr } = await capture("capped.png", ...opts);
    assert.deepEqual([result.width, result.height, result.scale], [36, 16384, 1]);
    assert.match(result.warning, /truncated at 16384 CSS pixels/);
    assert.match(stderr, /truncated at 16384 CSS pixels/);
  });
});

test("capture keeps an HTTP error page unless asked to fail on it", { timeout: 110_000 }, async () => {
  const dir = await mkdtemp(path.join(os.tmpdir(), "plastic-capture-"));
  const server = createServer((req, res) => {
    res.writeHead(403, { "Content-Type": "text/html" });
    res.end("<!doctype html><title>Forbidden</title><h1>403 Forbidden</h1>");
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  try {
    const url = `http://127.0.0.1:${server.address().port}/`;
    const kept = path.join(dir, "kept.png");
    const { stdout } = await run(process.execPath, [script, url, kept, "--width", "96", "--height", "80", "--scale", "1"], { timeout: 100_000 });
    assert.equal(JSON.parse(stdout).status, 403);
    await readFile(kept);
    const out = path.join(dir, "denied.png");
    const error = await run(process.execPath, [script, url, out, "--width", "96", "--height", "80", "--scale", "1", "--fail-on-http-error"], { timeout: 100_000 })
      .then(() => null, (e) => e);
    assert.ok(error, "capture of a 403 page must fail");
    assert.equal(error.code, 4);
    assert.equal(error.stdout, "");
    assert.match(error.stderr, /returned HTTP 403 Forbidden; nothing was captured/);
    await assert.rejects(readFile(out), { code: "ENOENT" });
  } finally {
    await new Promise((r) => server.close(r));
    await rm(dir, { recursive: true, force: true });
  }
});

test("capture fails on an HTTP error page even when networkidle times out", { timeout: 110_000 }, async () => {
  const dir = await mkdtemp(path.join(os.tmpdir(), "plastic-capture-"));
  const pending = new Set();
  const server = createServer((req, res) => {
    if (req.url === "/hang") {
      pending.add(res);
      res.on("close", () => pending.delete(res));
      res.writeHead(200, { "Content-Type": "image/png" });
      return;
    }
    res.writeHead(503, { "Content-Type": "text/html" });
    res.end('<!doctype html><title>Unavailable</title><h1>503 Service Unavailable</h1><img src="/hang">');
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  try {
    const out = path.join(dir, "unavailable.png");
    const url = `http://127.0.0.1:${server.address().port}/`;
    const error = await run(process.execPath, [script, url, out, "--width", "96", "--height", "80", "--scale", "1", "--fail-on-http-error"], {
      timeout: 100_000,
      env: { ...process.env, PLASTIC_CAPTURE_GOTO_TIMEOUT_MS: "500" },
    }).then(() => null, (e) => e);
    assert.ok(error, "capture of a 503 page that times out networkidle must fail");
    assert.equal(error.code, 4);
    assert.equal(error.stdout, "");
    assert.match(error.stderr, /returned HTTP 503 Service Unavailable; nothing was captured/);
    await assert.rejects(readFile(out), { code: "ENOENT" });
  } finally {
    for (const res of pending) res.destroy();
    server.closeAllConnections?.();
    await new Promise((r) => server.close(r));
    await rm(dir, { recursive: true, force: true });
  }
});

test("capture fails when a 200 page client-redirects to an HTTP error page", { timeout: 110_000 }, async () => {
  const dir = await mkdtemp(path.join(os.tmpdir(), "plastic-capture-"));
  const server = createServer((req, res) => {
    if (req.url === "/denied") {
      res.writeHead(403, { "Content-Type": "text/html" });
      res.end("<!doctype html><title>Forbidden</title><h1>403 Forbidden</h1>");
      return;
    }
    if (req.url === "/js") {
      res.writeHead(200, { "Content-Type": "text/html" });
      res.end('<!doctype html><script>setTimeout(() => location.replace("/denied"), 650)</script>');
      return;
    }
    res.writeHead(200, { "Content-Type": "text/html" });
    res.end('<!doctype html><meta http-equiv="refresh" content="0;url=/denied">');
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  try {
    const base = `http://127.0.0.1:${server.address().port}`;
    // Without the flag the capture is kept, and reports the final page's status.
    const kept = path.join(dir, "kept.png");
    const { stdout } = await run(process.execPath, [script, `${base}/meta`, kept, "--width", "96", "--height", "80", "--scale", "1"], { timeout: 100_000 });
    assert.equal(JSON.parse(stdout).status, 403);
    for (const [route, name, extra] of [
      ["/meta", "meta.png", []],
      ["/js", "js.png", ["--wait", "0.5"]],
    ]) {
      const out = path.join(dir, name);
      const error = await run(process.execPath, [script, `${base}${route}`, out, "--width", "96", "--height", "80", "--scale", "1", "--fail-on-http-error", ...extra], {
        timeout: 100_000,
      }).then(() => null, (e) => e);
      assert.ok(error, `capture of ${route} redirecting to 403 must fail`);
      assert.equal(error.code, 4);
      assert.equal(error.stdout, "");
      assert.match(error.stderr, /\/denied returned HTTP 403 Forbidden; nothing was captured/);
      await assert.rejects(readFile(out), { code: "ENOENT" });
    }
  } finally {
    server.closeAllConnections?.();
    await new Promise((r) => server.close(r));
    await rm(dir, { recursive: true, force: true });
  }
});

test("capture fails when the server times out before sending a response", { timeout: 110_000 }, async () => {
  const dir = await mkdtemp(path.join(os.tmpdir(), "plastic-capture-"));
  const sockets = new Set();
  const server = createTcpServer((socket) => {
    sockets.add(socket);
    socket.on("close", () => sockets.delete(socket));
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  try {
    const out = path.join(dir, "silent.png");
    const url = `http://127.0.0.1:${server.address().port}/`;
    const error = await run(process.execPath, [script, url, out, "--width", "96", "--height", "80", "--scale", "1"], {
      timeout: 100_000,
      env: { ...process.env, PLASTIC_CAPTURE_GOTO_TIMEOUT_MS: "500" },
    }).then(() => null, (e) => e);
    assert.ok(error, "capture of a silent server must fail");
    assert.notEqual(error.code, 0);
    assert.equal(error.stdout, "");
    assert.match(error.stderr, /timed out before sending a response/);
    await assert.rejects(readFile(out), { code: "ENOENT" });
  } finally {
    for (const socket of sockets) socket.destroy();
    await new Promise((r) => server.close(r));
    await rm(dir, { recursive: true, force: true });
  }
});

test("capture fails when a redirect target times out before sending a response", { timeout: 30_000 }, async () => {
  const dir = await mkdtemp(path.join(os.tmpdir(), "plastic-capture-"));
  const pending = new Set();
  const server = createServer((req, res) => {
    if (req.url === "/hang") {
      pending.add(res);
      res.on("close", () => pending.delete(res));
      return;
    }
    res.writeHead(302, { Location: "/hang" });
    res.end();
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  try {
    const out = path.join(dir, "redirect-hang.png");
    const url = `http://127.0.0.1:${server.address().port}/`;
    const error = await run(process.execPath, [script, url, out, "--width", "96", "--height", "80", "--scale", "1"], {
      timeout: 5000,
      env: { ...process.env, PLASTIC_CAPTURE_GOTO_TIMEOUT_MS: "500" },
    }).then(() => null, (e) => e);
    assert.ok(error, "capture of a redirect to a silent server must fail");
    assert.notEqual(error.code, 0);
    assert.equal(error.stdout, "");
    assert.match(error.stderr, /timed out before sending a response/);
    await assert.rejects(readFile(out), { code: "ENOENT" });
  } finally {
    for (const res of pending) res.destroy();
    server.closeAllConnections?.();
    await new Promise((r) => server.close(r));
    await rm(dir, { recursive: true, force: true });
  }
});

test("capture records the final status across HTTP redirects", { timeout: 110_000 }, async () => {
  const dir = await mkdtemp(path.join(os.tmpdir(), "plastic-capture-"));
  const server = createServer((req, res) => {
    if (req.url === "/to-ok") {
      res.writeHead(302, { Location: "/ok" });
      res.end();
      return;
    }
    if (req.url === "/ok") {
      res.writeHead(200, { "Content-Type": "text/html" });
      res.end("<!doctype html><title>Redirected OK</title><h1>OK</h1>");
      return;
    }
    if (req.url === "/to-missing") {
      res.writeHead(302, { Location: "/missing" });
      res.end();
      return;
    }
    res.writeHead(404, { "Content-Type": "text/html" });
    res.end("<!doctype html><title>Missing</title><h1>404 Not Found</h1>");
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  try {
    const base = `http://127.0.0.1:${server.address().port}`;
    const okOut = path.join(dir, "ok.png");
    const { stdout } = await run(process.execPath, [script, `${base}/to-ok`, okOut, "--width", "96", "--height", "80", "--scale", "1"], { timeout: 100_000 });
    assert.equal(JSON.parse(stdout).status, 200);
    await readFile(okOut);
    const missingOut = path.join(dir, "missing.png");
    const error = await run(process.execPath, [script, `${base}/to-missing`, missingOut, "--width", "96", "--height", "80", "--scale", "1", "--fail-on-http-error"], { timeout: 100_000 })
      .then(() => null, (e) => e);
    assert.ok(error, "capture of a redirect to 404 must fail with --fail-on-http-error");
    assert.equal(error.code, 4);
    assert.equal(error.stdout, "");
    assert.match(error.stderr, /\/missing returned HTTP 404 Not Found; nothing was captured/);
    await assert.rejects(readFile(missingOut), { code: "ENOENT" });
  } finally {
    server.closeAllConnections?.();
    await new Promise((r) => server.close(r));
    await rm(dir, { recursive: true, force: true });
  }
});
