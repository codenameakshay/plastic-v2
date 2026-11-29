/*
 * The site's film-finish pass (grain, bloom, vignette), run live on the page.
 * Passes: bloom, halation, chromatic aberration, grade, RGB mask, vignette,
 * film grain, gate weave and lens curve. A FinishStage paints a 2D scene (a screenshot plus whatever
 * is drawn on top of it), runs it through the shader, and keeps the grain and weave moving while it
 * is on screen. Without WebGL it shows the plain 2D scene.
 */
(function () {
  const F = {
    bloom: { amount: 0.59, threshold: 0.73 },
    halation: { amount: 0.42, warmth: 0.64 },
    aberration: 0.19,
    vignette: 0.45,
    grade: 0.72,
    grain: { amount: 0.22, size: 1.44 * 2 }, // tuned on a 1920 px canvas; scaled to the canvas below
    weave: 0.2,
    mask: 0.62,
    curve: 0.29,
  };

  const VS = "attribute vec2 p; varying vec2 uv; void main(){ uv = p*.5+.5; gl_Position = vec4(p,0,1); }";
  const FS = {
    prefilter: `precision highp float; varying vec2 uv; uniform sampler2D t; uniform float thr;
void main(){ vec3 c = texture2D(t, uv).rgb; float l = max(c.r, max(c.g, c.b)); float k = .15;
 float s = clamp(l - thr + k, 0., 2.*k); s = s*s/(4.*k + 1e-4); float w = max(s, l - thr) / max(l, 1e-4);
 gl_FragColor = vec4(c*w, 1.); }`,
    copy: "precision highp float; varying vec2 uv; uniform sampler2D t; void main(){ gl_FragColor = texture2D(t, uv); }",
    blur: `precision highp float; varying vec2 uv; uniform sampler2D t; uniform vec2 dir;
void main(){ vec3 c = texture2D(t, uv).rgb * .2270270270;
 c += texture2D(t, uv + dir*1.3846153846).rgb * .3162162162; c += texture2D(t, uv - dir*1.3846153846).rgb * .3162162162;
 c += texture2D(t, uv + dir*3.2307692308).rgb * .0702702703; c += texture2D(t, uv - dir*3.2307692308).rgb * .0702702703;
 gl_FragColor = vec4(c, 1.); }`,
    comp: `precision highp float; varying vec2 uv; uniform sampler2D src, bs, bw;
uniform float time, bloom, hal, warmth, ca, vig, grade, grain, gsize, mask, curve; uniform vec2 weave;
float h(vec2 p){ p = fract(p*vec2(443.897, 441.423)); p += dot(p, p.yx + 19.19); return fract((p.x + p.y) * p.x); }
void main(){
 vec2 q = uv;
 vec2 cc = q*2. - 1.; cc *= 1. + curve * .22 * dot(cc, cc); q = cc*.5 + .5;
 vec2 e = smoothstep(vec2(0.), vec2(.012), q) * smoothstep(vec2(0.), vec2(.012), 1. - q); float edge = e.x * e.y;
 q += weave;
 vec2 d = q - .5; vec2 o = d * ca * .018;
 vec3 c = vec3(texture2D(src, q + o).r, texture2D(src, q).g, texture2D(src, q - o).b);
 vec3 s = texture2D(bs, q).rgb, w = texture2D(bw, q).rgb;
 c += (s * .9 + w * .7) * bloom;
 float hl = dot(max(w - s * .35, 0.), vec3(.4, .45, .15));
 c += mix(vec3(1., .45, .25), vec3(1., .12, .04), warmth) * hl * hal * 1.6;
 vec3 g = clamp(c, 0., 1.); g = g*g*(3. - 2.*g); g = g * .94 + vec3(.035, .028, .02); g *= vec3(1.03, 1., .95);
 c = mix(c, g, grade);
 float m = mod(gl_FragCoord.x, 3.); vec3 mk = m < 1. ? vec3(1., .55, .55) : m < 2. ? vec3(.55, 1., .55) : vec3(.55, .55, 1.);
 c *= mix(vec3(1.), mk * 1.3, mask);
 vec2 dv = uv - .5; c *= mix(1., smoothstep(.85, .25, length(dv * vec2(1., .9))), vig);
 vec2 gp = floor(gl_FragCoord.xy / gsize); float n = h(gp + fract(time * 7.13) * 91.7) - .5;
 float l = dot(c, vec3(.299, .587, .114)); c += n * grain * .28 * (1.1 - abs(l - .5));
 gl_FragColor = vec4(c * edge, 1.);
}`,
  };

  function pipeline(gl) {
    const shaders = new Set(), programs = new Set(), textures = new Set(), framebuffers = new Set();
    let buffer = null, disposed = false;
    const dispose = () => {
      if (disposed) return;
      disposed = true;
      try { gl.useProgram(null); } catch (e) {}
      textures.forEach((x) => gl.deleteTexture(x));
      framebuffers.forEach((x) => gl.deleteFramebuffer(x));
      programs.forEach((x) => gl.deleteProgram(x));
      shaders.forEach((x) => gl.deleteShader(x));
      if (buffer) gl.deleteBuffer(buffer);
    };
    const sh = (type, s) => {
      const o = gl.createShader(type);
      if (!o) throw new Error("shader allocation");
      shaders.add(o);
      gl.shaderSource(o, s);
      gl.compileShader(o);
      if (!gl.getShaderParameter(o, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(o) || "shader");
      return o;
    };
    const prog = (fs) => {
      const p = gl.createProgram();
      if (!p) throw new Error("program allocation");
      programs.add(p);
      const vs = sh(gl.VERTEX_SHADER, VS), frag = sh(gl.FRAGMENT_SHADER, fs);
      gl.attachShader(p, vs);
      gl.attachShader(p, frag);
      gl.bindAttribLocation(p, 0, "p");
      gl.linkProgram(p);
      if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error("link");
      gl.detachShader(p, vs); gl.detachShader(p, frag);
      gl.deleteShader(vs); shaders.delete(vs);
      gl.deleteShader(frag); shaders.delete(frag);
      const u = {};
      for (let i = 0, n = gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS); i < n; i++) {
        const a = gl.getActiveUniform(p, i);
        u[a.name] = gl.getUniformLocation(p, a.name);
      }
      return { p, u };
    };
    const tex = (w, h) => {
      const t = gl.createTexture();
      if (!t) throw new Error("texture allocation");
      textures.add(t);
      gl.bindTexture(gl.TEXTURE_2D, t);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
      if (w) gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
      return t;
    };
    const target = (w, h) => {
      w = Math.max(1, w); h = Math.max(1, h);
      const t = tex(w, h);
      const f = gl.createFramebuffer();
      if (!f) throw new Error("framebuffer allocation");
      framebuffers.add(f);
      gl.bindFramebuffer(gl.FRAMEBUFFER, f);
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, t, 0);
      if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE) throw new Error("framebuffer incomplete");
      return { t, f, w, h };
    };
    let P, src;
    try {
      P = { prefilter: prog(FS.prefilter), copy: prog(FS.copy), blur: prog(FS.blur), comp: prog(FS.comp) };
      buffer = gl.createBuffer();
      if (!buffer) throw new Error("buffer allocation");
      gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
      gl.enableVertexAttribArray(0);
      gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
      src = tex();
    } catch (e) {
      dispose();
      throw e;
    }
    let W = 1, H = 1, T = null;
    const free = () => {
      if (!T) return;
      Object.values(T).forEach((x) => {
        gl.deleteTexture(x.t); textures.delete(x.t);
        gl.deleteFramebuffer(x.f); framebuffers.delete(x.f);
      });
      T = null;
    };

    const pass = (pr, to, texs, set) => {
      gl.useProgram(pr.p);
      gl.bindFramebuffer(gl.FRAMEBUFFER, to ? to.f : null);
      gl.viewport(0, 0, to ? to.w : W, to ? to.h : H);
      texs.forEach(([name, t], i) => {
        gl.activeTexture(gl.TEXTURE0 + i);
        gl.bindTexture(gl.TEXTURE_2D, t);
        gl.uniform1i(pr.u[name], i);
      });
      if (set) set(pr.u);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    };
    const blur2 = (a, b, spread) => {
      pass(P.blur, b, [["t", a.t]], (u) => gl.uniform2f(u.dir, spread / a.w, 0));
      pass(P.blur, a, [["t", b.t]], (u) => gl.uniform2f(u.dir, 0, spread / a.h));
    };

    return {
      size(w, h) {
        free();
        W = w; H = h;
        T = {
          h1: target(W >> 1, H >> 1), h2: target(W >> 1, H >> 1),
          q1: target(W >> 2, H >> 2), q2: target(W >> 2, H >> 2),
          e1: target(W >> 3, H >> 3), e2: target(W >> 3, H >> 3),
        };
      },
      // New scene: upload it and rebuild the bloom chain (only when the scene changes).
      upload(img) {
        gl.activeTexture(gl.TEXTURE0);
        gl.bindTexture(gl.TEXTURE_2D, src);
        gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, true);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, img);
        pass(P.prefilter, T.h1, [["t", src]], (u) => gl.uniform1f(u.thr, F.bloom.threshold));
        blur2(T.h1, T.h2, 1.2);
        pass(P.copy, T.q1, [["t", T.h1.t]]);
        blur2(T.q1, T.q2, 1.5);
        pass(P.copy, T.e1, [["t", T.q1.t]]);
        blur2(T.e1, T.e2, 1.6);
        blur2(T.e1, T.e2, 2.4);
      },
      // Every frame: composite with this frame's grain and weave.
      render(t) {
        const wv = F.weave;
        const wx = (Math.sin(t * 1.7) * 0.6 + Math.sin(t * 5.3) * 0.4) * wv * 0.0022;
        const wy = (Math.sin(t * 2.3 + 1) * 0.6 + Math.sin(t * 7.1) * 0.4) * wv * 0.0028;
        pass(P.comp, null, [["src", src], ["bs", T.h1.t], ["bw", T.e1.t]], (u) => {
          gl.uniform1f(u.time, t);
          gl.uniform1f(u.bloom, F.bloom.amount);
          gl.uniform1f(u.hal, F.halation.amount);
          gl.uniform1f(u.warmth, F.halation.warmth);
          gl.uniform1f(u.ca, F.aberration);
          gl.uniform1f(u.vig, F.vignette);
          gl.uniform1f(u.grade, F.grade);
          gl.uniform1f(u.grain, F.grain.amount);
          gl.uniform1f(u.gsize, Math.max(1, (F.grain.size * W) / 1920));
          gl.uniform1f(u.mask, F.mask);
          gl.uniform1f(u.curve, F.curve);
          gl.uniform2f(u.weave, wx, wy);
        });
      },
      dispose,
    };
  }

  const motion = matchMedia("(prefers-reduced-motion: reduce)");

  /**
   * host: a positioned element; the canvas fills it.
   * paint(ctx, w, h, seconds): draws the scene, returns true while it is still animating.
   */
  window.FinishStage = function (host, paint) {
    const out = document.createElement("canvas");
    const scene = document.createElement("canvas");
    const ctx = scene.getContext("2d");
    if (!ctx) return { invalidate() {} };
    let P = null, gl = null;
    try {
      gl = out.getContext("webgl", { alpha: false, antialias: false, premultipliedAlpha: false });
      if (gl) P = pipeline(gl);
    } catch (e) {
      P = null;
    }
    out.className = "fx";
    scene.className = "fx";
    out.setAttribute("aria-hidden", "true");
    scene.setAttribute("aria-hidden", "true");
    out.style.display = P ? "" : "none";
    scene.style.display = P ? "none" : "";
    host.append(out, scene);

    let W = 0, H = 0, dirty = true, visible = false, raf = 0, timer = 0, last = 0;
    let reduced = motion.matches;
    const cancel = () => {
      if (raf) cancelAnimationFrame(raf);
      if (timer) clearTimeout(timer);
      raf = timer = 0;
    };
    const cancelAmbient = () => {
      if (timer) clearTimeout(timer);
      timer = 0;
    };
    const shouldRun = () => visible && !document.hidden && (dirty || (P && !reduced));
    const schedule = () => {
      if (!shouldRun() || raf || timer) return;
      raf = requestAnimationFrame(tick);
    };
    const select = (canvas) => {
      out.style.display = canvas === out ? "" : "none";
      scene.style.display = canvas === scene ? "" : "none";
    };
    const hideStage = () => {
      cancel();
      host.classList.remove("fx-ready");
    };
    const fallback = () => {
      if (P) {
        try { P.dispose(); } catch (e) {}
        P = null;
      }
      select(null);
      dirty = true;
      schedule();
    };
    function tick(now) {
      raf = 0;
      if (!W || !shouldRun()) return;
      const t = now / 1000;
      let animating;
      try {
        if (dirty) {
          animating = paint(ctx, W, H, reduced ? 0 : t);
        }
      } catch (e) {
        hideStage();
        dirty = false;
        if (P) { P.dispose(); P = null; }
        select(null);
        return;
      }
      if (dirty) {
        dirty = !reduced && !!animating;
        if (P) {
          try {
            P.upload(scene);
            P.render(reduced ? 0 : t);
          } catch (e) {
            if (P) P.dispose();
            P = null;
          }
        }
        select(P ? out : scene);
        host.classList.add("fx-ready");
        last = now;
      } else if (P && !reduced) {
        try {
          P.render(t);
          last = now;
        } catch (e) {
          hideStage();
          fallback();
          return;
        }
      }
      if (dirty) schedule();
      else if (P && !reduced && shouldRun()) timer = setTimeout(() => { timer = 0; schedule(); }, Math.max(0, 1000 / 30 - (performance.now() - last)));
    }
    const resize = (entry) => {
      const r = entry.contentRect;
      const dpr = Math.min(window.devicePixelRatio || 1, 1.5);
      const w = Math.round(r.width * dpr), h = Math.round(r.height * dpr);
      if (!w || !h || (w === W && h === H)) return;
      cancelAmbient();
      if (W) {
        host.classList.remove("fx-ready");
        select(null);
      }
      W = scene.width = out.width = w;
      H = scene.height = out.height = h;
      try { if (P) P.size(W, H); } catch (e) { fallback(); }
      dirty = true;
      schedule();
    };
    new ResizeObserver(([entry]) => resize(entry)).observe(host);
    new IntersectionObserver(([e]) => {
      visible = e.isIntersecting;
      if (visible) schedule(); else cancel();
    }).observe(host);
    out.addEventListener("webglcontextlost", (e) => {
      e.preventDefault();
      hideStage();
      P = null;
      select(null);
      dirty = true;
      schedule();
    });
    out.addEventListener("webglcontextrestored", () => {
      try {
        P = pipeline(gl);
        if (W && H) P.size(W, H);
        dirty = true;
        schedule();
      } catch (e) {
        if (P) { try { P.dispose(); } catch (disposeError) {} }
        P = null;
        select(scene);
        dirty = true;
        schedule();
      }
    });
    document.addEventListener("visibilitychange", () => {
      if (document.hidden) cancel(); else schedule();
    });
    const onMotionChange = (e) => {
      reduced = e.matches;
      cancel();
      dirty = true;
      schedule();
    };
    if (motion.addEventListener) motion.addEventListener("change", onMotionChange);
    else motion.addListener(onMotionChange);
    return { invalidate() { dirty = true; cancelAmbient(); schedule(); } };
  };
})();
