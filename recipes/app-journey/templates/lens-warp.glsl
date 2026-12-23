// Barrel lens distortion (convex wide-angle bulge) for App Journey.
// Parameter: strength (float, 0.0 = flat, 0.4 = subtle wall curve, 1.1-1.35 = strong lens bulge).
void main() {
    vec2 p = v_uv - vec2(0.5);
    float r2 = dot(p, p);
    float k = max(strength, 0.0);
    // Normalize by corner r2 (0.5) so corners remain inside [0, 1] with no black edge clipping.
    float scale = 1.0 / (1.0 + k * 0.5);
    vec2 uv = vec2(0.5) + p * (1.0 + k * r2) * scale;
    fragColor = texture(u_input, clamp(uv, 0.0, 1.0));
}
