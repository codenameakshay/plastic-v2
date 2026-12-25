void main() {
    vec2 center = vec2(0.5, 0.5);
    vec2 d = v_uv - center;
    float r2 = dot(d, d);
    float zoomFit = 1.0 / (1.0 + max(0.0, pinch) * 1.15 + aberration * 3.4);
    vec2 uv = center + d * zoomFit * (1.0 + pinch * r2 * 2.0);
    vec2 uvR = clamp(abs(mod(center + (uv - center) * (1.0 + aberration * r2 * 5.0) + 1.0, 2.0) - 1.0), 0.002, 0.998);
    vec2 uvG = clamp(abs(mod(uv + 1.0, 2.0) - 1.0), 0.002, 0.998);
    vec2 uvB = clamp(abs(mod(center + (uv - center) * (1.0 - aberration * r2 * 5.0) + 1.0, 2.0) - 1.0), 0.002, 0.998);
    vec4 g = texture(u_input, uvG);
    float rr = texture(u_input, uvR).r;
    float bb = texture(u_input, uvB).b;
    vec3 col = vec3(rr, g.g, bb);
    float edgeMask = smoothstep(0.32, 0.49, abs(d.x)) * (1.0 - smoothstep(0.49, 0.52, abs(d.x)));
    col += edgeMask * edgeGlow * vec3(0.75, 0.72, 1.0);
    float n = fract(sin(dot(v_uv * u_resolution + vec2(u_time * 137.3, u_time * 91.7), vec2(12.9898, 78.233))) * 43758.5453) - 0.5;
    col += n * grain;
    float vig = 1.0 - smoothstep(0.45, 0.96, r2 * 2.2) * 0.14;
    fragColor = vec4(clamp(col * vig, 0.0, 1.0), g.a);
}
