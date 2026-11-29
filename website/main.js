const REPO = "codenameakshay/plastic-v2";
const motion = matchMedia("(prefers-reduced-motion: reduce)");

if (window.Lenis) {
  try {
    let lenis, scrollFrame = 0;
    const tick = (now) => {
      scrollFrame = 0;
      if (lenis?.isScrolling !== "smooth") return;
      lenis.raf(now);
      if (lenis.isScrolling === "smooth") scrollFrame = requestAnimationFrame(tick);
    };
    const startScroll = () => {
      if (scrollFrame) return;
      lenis.time = 0;
      scrollFrame = requestAnimationFrame(tick);
    };
    const syncScroll = () => {
      if (motion.matches || document.hidden) {
        cancelAnimationFrame(scrollFrame);
        scrollFrame = 0;
        lenis?.destroy();
        lenis = null;
      } else if (!lenis) {
        lenis = new window.Lenis();
        lenis.on("virtual-scroll", ({ event, deltaY }) => {
          if (event.type === "wheel" && !event.ctrlKey && deltaY) startScroll();
        });
      }
    };
    syncScroll();
    motion.addEventListener("change", syncScroll);
    document.addEventListener("visibilitychange", syncScroll);
    document.addEventListener("click", (event) => {
      if (!lenis || !event.detail || event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
      const a = event.target.closest?.("a[href^='#']:not([target], [download])");
      const dest = a && document.querySelector(a.getAttribute("href"));
      if (!dest) return;
      event.preventDefault();
      lenis.scrollTo(dest);
      if (lenis.isScrolling === "smooth") startScroll();
      history.pushState(null, "", a.getAttribute("href"));
    });
  } catch {}
}

const fmt = {
  min: (v) => `~${Math.round(v)} min`,
  gb: (v) => `~${v.toFixed(1)} GB`,
  mb: (v) => `${Math.round(v)} MB`,
  fps: (v) => `${Math.round(v)} fps`,
  ms: (v) => { const s = Math.round(v); return `${Math.floor(s / 60)}m ${String(s % 60).padStart(2, "0")}s`; },
};
function countUp(el) {
  const to = parseFloat(el.dataset.count), f = fmt[el.dataset.fmt];
  el.style.minWidth = `min(100%, ${el.getBoundingClientRect().width}px)`;
  const t0 = performance.now(), d = 1600;
  let raf;
  const finish = () => {
    cancelAnimationFrame(raf);
    el.textContent = f(to);
    el.style.removeProperty("min-width");
  };
  const tick = (t) => {
    const k = Math.min(1, (t - t0) / d), e = 1 - Math.pow(1 - k, 4);
    if (k === 1) return finish();
    el.textContent = f(to * e);
    raf = requestAnimationFrame(tick);
  };
  raf = requestAnimationFrame(tick);
  return finish;
}

if (!motion.matches && "IntersectionObserver" in window) {
  try {
    const counters = new Map();
    const io = new IntersectionObserver((entries) => {
      for (const { isIntersecting, target } of entries) {
        if (!isIntersecting) {
          const stops = counters.get(target);
          if (stops) {
            stops.forEach((stop) => stop());
            counters.delete(target);
            io.unobserve(target);
          }
          continue;
        }
        if (target.classList.contains("in")) continue;
        target.classList.add("in");
        const counts = [...target.querySelectorAll("[data-count]")];
        if (counts.length && !motion.matches && !document.hidden) counters.set(target, counts.map(countUp));
        else io.unobserve(target);
      }
    }, { threshold: 0.2, rootMargin: "0px 0px -8% 0px" });
    const finishCounters = () => {
      for (const [target, stops] of counters) {
        stops.forEach((stop) => stop());
        io.unobserve(target);
      }
      counters.clear();
    };
    motion.addEventListener("change", () => { if (motion.matches) finishCounters(); });
    document.addEventListener("visibilitychange", () => { if (document.hidden) finishCounters(); });
    document.querySelectorAll(".reveal").forEach((el) => io.observe(el));
    document.documentElement.classList.add("reveals");
  } catch {}
}

const ARCH = [[/universal/i, "Universal"], [/arm64|aarch64|apple[-_. ]silicon/i, "Apple silicon"], [/x86_64|x64|intel/i, "Intel"]];
const archOf = (name) => ARCH.find(([re]) => re.test(name))?.[1];
const mb = (b) => `${(b / 1048576).toFixed(0)} MB`;
const FOREIGN_OS = /(?:^|[^a-z0-9])(?:windows?|win(?:32|64)?|linux|ubuntu|debian|fedora|appimage|freebsd|android|exe|msi)(?:$|[^a-z0-9])/i;
const MAC_OS = /(?:^|[^a-z0-9])(?:macos|darwin|mac|osx)(?:$|[^a-z0-9])/i;
const RELEASE_DOWNLOAD = new RegExp("^/" + REPO + "/releases/download/[^/]+/[^/]+$");
const validAsset = (asset) => {
  if (!asset || typeof asset.name !== "string" || typeof asset.browser_download_url !== "string" || !Number.isFinite(asset.size) || asset.size < 0 || FOREIGN_OS.test(asset.name)) return false;
  const ext = /\.(dmg|zip|tar\.gz|tgz|pkg)$/i.exec(asset.name)?.[1]?.toLowerCase();
  if (!ext) return false;
  if (!["dmg", "pkg"].includes(ext) && !MAC_OS.test(asset.name)) return false;
  try {
    const url = new URL(asset.browser_download_url);
    return url.origin === "https://github.com" && !url.username && !url.password && RELEASE_DOWNLOAD.test(url.pathname);
  } catch {
    return false;
  }
};

fetch(`https://api.github.com/repos/${REPO}/releases/latest`, { headers: { Accept: "application/vnd.github+json" } })
  .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
  .then((rel) => {
    const assets = Array.isArray(rel?.assets) ? rel.assets.filter(validAsset) : [];
    if (!assets.length) return;
    if (typeof rel.tag_name !== "string") return;
    const date = new Date(rel.published_at).toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
    document.querySelector("[data-release-meta]").textContent = `${rel.tag_name} · ${date}`;

    const list = document.querySelector("[data-assets]");
    const restoreFocus = list.contains(document.activeElement);
    list.replaceChildren(...assets.map((a, i) => {
      const row = document.createElement("a");
      row.className = "dl-row" + (i === 0 ? " primary" : "");
      row.href = a.browser_download_url;
      const name = document.createElement("span");
      const arch = archOf(a.name);
      name.textContent = arch ? `macOS · ${arch}` : "macOS";
      const meta = document.createElement("span");
      meta.className = "mono faint";
      meta.textContent = `${a.name} · ${mb(a.size)}`;
      row.append(name, meta);
      return row;
    }));
    if (restoreFocus) list.querySelector("a")?.focus({ preventScroll: true });

    const top = document.querySelector("[data-latest-link]");
    top.href = assets[0].browser_download_url;
    top.textContent = `Download ${rel.tag_name}`;
    document.querySelector("[data-latest-label]").textContent = `${archOf(assets[0].name) ?? "macOS"} · ${mb(assets[0].size)}`;
  })
  .catch(() => {});

/* ---------- Screenshots through the video's Finish shader ---------- */
const clamp01 = (v) => Math.min(1, Math.max(0, v));
const easeOut = (k) => 1 - Math.pow(1 - clamp01(k), 3);
const loadImg = (src) => new Promise((res, rej) => { const i = new Image(); i.onload = () => res(i); i.onerror = rej; i.src = src; });
const BLOOM_STOPS = [[0, "#004FFF"], [0.35, "#DD4FFF"], [0.65, "#FF003F"], [1, "#FCBB00"]];

// Hero: the editor, with the callout's area highlighted (dim the rest, glowing gradient frame).
// Regions are fractions of the screenshot: [x, y, w, h].
const REGIONS = {
  title: [0.062, 0.008, 0.15, 0.032],
  viewer: [0.206, 0.048, 0.59, 0.6],
  inspector: [0.803, 0.048, 0.19, 0.6],
  timeline: [0.006, 0.664, 0.988, 0.326],
};
const heroWrap = document.querySelector("[data-hero]");
if (heroWrap) {
  const keys = Object.keys(REGIONS);
  const callouts = [...heroWrap.querySelectorAll(".callout")];
  const targets = [...heroWrap.querySelectorAll("[data-hl]")];
  const shot = heroWrap.querySelector(".shot");
  let stage = null, target = null, timer = 0, hover = null, focused = null, lastActive = null;
  let visible = false, pushFrame = 0;
  const show = (key) => {
    if (target === key) return;
    target = key;
    callouts.forEach((c) => {
      const on = c.dataset.hl === key;
      c.classList.toggle("on", on);
      c.setAttribute("aria-pressed", String(on));
    });
    stage?.invalidate();
  };
  const active = () => lastActive === "hover" ? hover || focused : focused || hover;
  const canCycle = () => !motion.matches && visible && !document.hidden && !active();
  const scheduleCycle = () => {
    clearTimeout(timer);
    if (!canCycle()) return;
    timer = setTimeout(() => {
      if (!canCycle()) return;
      show(keys[(keys.indexOf(target) + 1) % keys.length]);
      scheduleCycle();
    }, target ? 2600 : 2400);
  };
  const syncActive = () => {
    const key = active();
    if (key) show(key);
    scheduleCycle();
  };
  targets.forEach((el) => {
    el.addEventListener("pointerenter", () => { hover = el.dataset.hl; lastActive = "hover"; syncActive(); });
    el.addEventListener("pointerleave", (event) => {
      const next = event.relatedTarget?.closest?.("[data-hl]");
      hover = next && heroWrap.contains(next) ? next.dataset.hl : null;
      syncActive();
    });
  });
  callouts.forEach((el) => {
    el.addEventListener("focus", () => { focused = el.dataset.hl; lastActive = "focus"; syncActive(); });
    el.addEventListener("blur", () => { focused = null; syncActive(); });
    el.addEventListener("click", () => {
      show(el.dataset.hl);
      scheduleCycle();
    });
  });
  const canPush = () => visible && !motion.matches && !document.hidden;
  const push = () => {
    pushFrame = 0;
    if (!canPush()) return;
    const k = clamp01(1 - heroWrap.getBoundingClientRect().top / innerHeight);
    const scale = (0.95 + 0.08 * k).toFixed(4);
    if (shot.style.getPropertyValue("--push") !== scale) shot.style.setProperty("--push", scale);
  };
  const queuePush = () => { if (canPush() && !pushFrame) pushFrame = requestAnimationFrame(push); };
  addEventListener("scroll", queuePush, { passive: true });
  addEventListener("resize", queuePush);
  document.addEventListener("visibilitychange", () => { scheduleCycle(); queuePush(); });
  const visibility = new IntersectionObserver(([e]) => {
    visible = e.isIntersecting;
    scheduleCycle();
    queuePush();
  }, { threshold: 0.35 });
  visibility.observe(heroWrap);
  motion.addEventListener("change", () => {
    if (motion.matches) { show(active() || target || keys[0]); shot.style.removeProperty("--push"); }
    else queuePush();
    scheduleCycle();
  });
  if (motion.matches) show(keys[0]);

  if (window.FinishStage) loadImg("assets/editor.jpg").then((img) => {
    const cur = { x: 0, y: 0, w: 0, h: 0, a: 0 };
    stage = FinishStage(shot, (ctx, W, H) => {
      ctx.drawImage(img, 0, 0, W, H);
      const r = REGIONS[target];
      const k = motion.matches ? 1 : 0.16;
      if (r) {
        if (cur.a < 0.02) [cur.x, cur.y, cur.w, cur.h] = r;
        cur.x += (r[0] - cur.x) * k; cur.y += (r[1] - cur.y) * k;
        cur.w += (r[2] - cur.w) * k; cur.h += (r[3] - cur.h) * k;
      }
      cur.a += ((r ? 1 : 0) - cur.a) * k;
      if (cur.a > 0.005) {
        const s = W / 1920, x = cur.x * W, y = cur.y * H, w = cur.w * W, h = cur.h * H, rad = 14 * s;
        ctx.save();
        ctx.fillStyle = `rgba(0,0,0,${0.35 * cur.a})`;
        ctx.beginPath(); ctx.rect(0, 0, W, H); ctx.roundRect(x, y, w, h, rad); ctx.fill("evenodd");
        const g = ctx.createLinearGradient(x, y, x + w, y + h);
        BLOOM_STOPS.forEach(([o, c]) => g.addColorStop(o, c));
        ctx.globalAlpha = cur.a; ctx.strokeStyle = g; ctx.lineWidth = Math.max(2, 4 * s);
        ctx.shadowColor = "rgba(221,79,255,.9)"; ctx.shadowBlur = 30 * s;
        ctx.beginPath(); ctx.roundRect(x, y, w, h, rad); ctx.stroke();
        ctx.restore();
      }
      const left = r ? Math.abs(r[0] - cur.x) + Math.abs(r[1] - cur.y) + Math.abs(r[2] - cur.w) + Math.abs(r[3] - cur.h) + (1 - cur.a) : cur.a;
      return left > 0.002;
    });
  }).catch(() => {});
}

/* ---------- Chat to edit: a scripted replay drawn into the real Chat panel ---------- */
// Coordinates are pixels in assets/chat.jpg (1165 × 1178).
const EXCHANGES = [
  { prompt: "move the title one second later", ack: "I'll move the title.", tool: "plastic edit", done: "Moved the title one second later.", edits: "1 edit" },
  { prompt: "cut the dead air in the intro", ack: "I'll find the pauses in the intro and cut them.", tool: "jump cuts", done: "Cut 12 pauses from the first two minutes.", edits: "12 edits" },
  { prompt: "add word captions, poster-stack style", ack: "I'll transcribe on this Mac, then add captions.", tool: "plastic transcribe", done: "Added word-timed captions with the poster-stack preset.", edits: "1 edit" },
];
const chatHost = document.querySelector("[data-chat-stage]");
let agent = "Claude Code", ex = 0, t0 = null, chatStage = null, chatVisible = false, chatTimer = 0;
const chatLog = document.querySelector("[data-chat-log]");
const announceChat = () => {
  const X = EXCHANGES[ex];
  if (chatLog && t0 !== null) chatLog.textContent = `You: ${X.prompt}. ${agent}: ${X.ack} Tool: ${X.tool}. ${X.done} (${X.edits}).`;
};
const playChat = (n) => {
  ex = n; t0 = motion.matches ? -Infinity : performance.now() / 1000;
  document.querySelectorAll("[data-ex]").forEach((c) => c.setAttribute("aria-pressed", String(+c.dataset.ex === n)));
  announceChat();
  chatStage?.invalidate();
};
document.querySelectorAll("[data-agent]").forEach((button) => button.addEventListener("click", () => {
  agent = button.dataset.agent;
  document.querySelectorAll("[data-agent]").forEach((c) => c.setAttribute("aria-pressed", String(c === button)));
  announceChat();
  chatStage?.invalidate();
}));
document.querySelectorAll("[data-ex]").forEach((button) => button.addEventListener("click", () => playChat(+button.dataset.ex)));
if (motion.matches) playChat(0);
motion.addEventListener("change", () => {
  if (!motion.matches) return;
  clearTimeout(chatTimer);
  if (t0 === null) playChat(ex);
  else t0 = -Infinity;
  chatStage?.invalidate();
});
if (chatHost) {
  const canAutoPlay = () => chatVisible && t0 === null && !motion.matches && !document.hidden;
  const queueReplay = () => {
    clearTimeout(chatTimer);
    if (canAutoPlay()) chatTimer = setTimeout(() => { if (canAutoPlay()) playChat(0); }, 500);
  };
  const auto = new IntersectionObserver(([e]) => {
    chatVisible = e.isIntersecting;
    queueReplay();
  }, { threshold: 0.4 });
  auto.observe(chatHost);
  document.addEventListener("visibilitychange", queueReplay);
}
if (chatHost && window.FinishStage) Promise.all([
  loadImg("assets/chat.jpg"),
  document.fonts ? Promise.all(["500 20px Inter", "600 20px Inter", "500 16px 'JetBrains Mono'"].map((f) => document.fonts.load(f))).catch(() => {}) : null,
]).then(([img]) => {
  const IW = 1165;
  const probe = document.createElement("canvas");
  probe.width = img.width; probe.height = img.height;
  const pc = probe.getContext("2d");
  pc.drawImage(img, 0, 0);
  const px = (x, y) => { const d = pc.getImageData(x, y, 1, 1).data; return `rgb(${d[0]},${d[1]},${d[2]})`; };
  const C = { panel: px(1100, 600), input: px(1100, 1062), on: px(545, 202), off: px(733, 202) };

  const wrap = (ctx, text, max) => {
    const out = []; let line = "";
    for (const w of text.split(" ")) {
      const next = line ? line + " " + w : w;
      if (line && ctx.measureText(next).width > max) { out.push(line); line = w; } else line = next;
    }
    return line ? [...out, line] : out;
  };

  const stage = FinishStage(chatHost, (ctx, W, H, t) => {
    const s = W / IW;
    const font = (w, px, fam = "Inter, system-ui, sans-serif") => (ctx.font = `${w} ${px * s}px ${fam}`);
    ctx.drawImage(img, 0, 0, W, H);
    ctx.textBaseline = "middle";

    // Agent tabs, redrawn so the toggle on the page drives them.
    ctx.fillStyle = C.panel; ctx.fillRect(533 * s, 154 * s, 312 * s, 64 * s);
    [["Claude Code", 539, 178], ["Codex", 729, 107]].forEach(([name, x, w]) => {
      const on = name === agent;
      ctx.fillStyle = on ? C.on : C.off;
      ctx.beginPath(); ctx.roundRect(x * s, 160 * s, w * s, 52 * s, 8 * s); ctx.fill();
      font(500, 21); ctx.textAlign = "center";
      ctx.fillStyle = on ? "#eeeeec" : "rgba(238,238,236,.5)";
      ctx.fillText(name, (x + w / 2) * s, 187 * s);
    });
    ctx.textAlign = "left";
    if (t0 === null) return false;

    const e = motion.matches ? 99 : t - t0;
    const X = EXCHANGES[ex];
    const pop = (at) => easeOut((e - at) / 0.35);

    // Typing into the input box, then send.
    if (e < 1.15) {
      ctx.fillStyle = C.input; ctx.fillRect(548 * s, 1012 * s, 585 * s, 70 * s);
      const n = Math.round(clamp01(e / 1.0) * X.prompt.length);
      font(500, 22); ctx.fillStyle = "#eeeeec";
      const typed = X.prompt.slice(0, n);
      ctx.fillText(typed, 557 * s, 1037 * s);
      if (Math.floor(e * 3) % 2 === 0 || n < X.prompt.length) {
        ctx.fillStyle = "#DD4FFF";
        ctx.fillRect(557 * s + ctx.measureText(typed).width + 3 * s, 1022 * s, 2.5 * s, 30 * s);
      }
      return true;
    }

    ctx.fillStyle = C.panel; ctx.fillRect(522 * s, 228 * s, 640 * s, 742 * s);
    let y = 236;
    const bubble = (at, who, text, accent) => {
      const k = pop(at);
      if (k <= 0) return;
      font(600, 19);
      const lines = wrap(ctx, text, (601 - 32) * s);
      const h = 16 + 18 + 6 + lines.length * 27 + 12;
      ctx.save();
      ctx.globalAlpha = k;
      ctx.translate(0, (1 - k) * 10 * s);
      ctx.fillStyle = accent ? "rgba(255,255,255,.10)" : "#2a2a2c";
      ctx.beginPath(); ctx.roundRect(539 * s, y * s, 601 * s, h * s, 10 * s); ctx.fill();
      font(500, 15); ctx.fillStyle = "rgba(238,238,236,.55)";
      ctx.fillText(who, 555 * s, (y + 25) * s);
      font(600, 19); ctx.fillStyle = "#f2f0eb";
      lines.forEach((l, j) => ctx.fillText(l, 555 * s, (y + 54 + j * 27) * s));
      ctx.restore();
      y += h + 12;
    };
    const mono = (at, text, color) => {
      const k = pop(at);
      if (k <= 0) return;
      ctx.save(); ctx.globalAlpha = k;
      font(500, 16, "'JetBrains Mono', ui-monospace, monospace"); ctx.fillStyle = color;
      ctx.fillText(text, 543 * s, (y + 14) * s);
      ctx.restore();
      y += 40;
    };

    bubble(1.2, "You", X.prompt, true);
    bubble(1.7, agent, X.ack);
    if (e >= 1.95 && e < 3.0) mono(1.95, "working" + ".".repeat(1 + (Math.floor(e * 4) % 3)), "rgba(238,238,236,.5)");
    else mono(3.0, `↳ ${X.tool} ✓`, "#5FD39A");
    bubble(3.5, agent, X.done);
    // One row per turn with one Undo, like plastic's chat.
    const k = pop(3.9);
    if (k > 0) {
      ctx.save(); ctx.globalAlpha = k;
      font(500, 15, "'JetBrains Mono', ui-monospace, monospace");
      const label = `${X.edits} · `, lw = ctx.measureText(label).width, uw = ctx.measureText("Undo").width;
      ctx.fillStyle = "rgba(255,255,255,.06)"; ctx.strokeStyle = "rgba(255,255,255,.14)"; ctx.lineWidth = s;
      ctx.beginPath(); ctx.roundRect(539 * s, y * s, lw + uw + 28 * s, 36 * s, 18 * s); ctx.fill(); ctx.stroke();
      ctx.fillStyle = "rgba(238,238,236,.6)"; ctx.fillText(label, 553 * s, (y + 18) * s);
      ctx.fillStyle = "#f2f0eb"; ctx.fillText("Undo", 553 * s + lw, (y + 18) * s);
      ctx.restore();
    }
    return e < 4.4;
  });

  chatStage = stage;
  if (t0 !== null) stage.invalidate();
}).catch(() => {});
