// 35mm film stock over the whole edit: animated grain, gate weave, a light exposure flicker and a soft vignette.
float hash(vec2 p) { p = fract(p * vec2(443.897, 441.423)); p += dot(p, p.yx + 19.19); return fract((p.x + p.y) * p.x); }
float vnoise(vec2 p) {
  vec2 i = floor(p); vec2 f = fract(p); f = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), f.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), f.x), f.y);
}
void main() {
  float frame = floor(u_time * 24.0);
  vec2 px = 1.0 / u_resolution;
  vec2 w = vec2(hash(vec2(frame, 1.3)) - 0.5, hash(vec2(frame, 7.1)) - 0.5) * weave * px;
  vec3 col = texture(u_input, v_uv + w).rgb;
  vec2 gp = v_uv * u_resolution / grainSize + vec2(frame * 17.0, frame * 29.0);
  float n = (vnoise(gp) + 0.5 * vnoise(gp * 1.93 + 3.1)) / 1.5 - 0.5;
  float l = dot(col, vec3(0.299, 0.587, 0.114));
  float amt = grain * (1.0 - 0.6 * pow(abs(l - 0.5) * 2.0, 2.0));
  col += vec3(n * amt) + vec3(0.6, 0.0, -0.4) * n * amt * 0.15;
  col *= 1.0 + (hash(vec2(frame, 3.7)) - 0.5) * flicker;
  vec2 q = v_uv - 0.5; q.x *= u_resolution.x / u_resolution.y;
  col *= mix(1.0, smoothstep(1.05, 0.3, length(q)), vignette);
  float bar = 0.5 * (1.0 - clamp((u_resolution.x / u_resolution.y) / matteAspect, 0.0, 1.0));
  if (matte > 0.5 && (v_uv.y < bar || v_uv.y > 1.0 - bar)) col = vec3(0.0);
  fragColor = vec4(clamp(col, 0.0, 1.0), 1.0);
}
