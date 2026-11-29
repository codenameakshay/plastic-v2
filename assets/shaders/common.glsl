const float PI = 3.14159265359;
const float TAU = 6.28318530718;

vec4 pixel(vec2 p) { return texture(u_input, clamp(p, 0.0, 1.0)); }
vec3 straight(vec4 c) { return c.rgb / max(c.a, 0.00001); }
float luma(vec3 c) { return dot(c, vec3(0.2126, 0.7152, 0.0722)); }
vec4 paint(vec3 rgb, float a) { return vec4(clamp(rgb, 0.0, 1.0) * a, a); }
vec2 turn(vec2 v, float a) {
    float s = sin(a), c = cos(a);
    return vec2(v.x * c - v.y * s, v.x * s + v.y * c);
}
float noiseHash(vec2 v) {
    vec3 p = fract(vec3(v.xyx) * vec3(0.1031, 0.1173, 0.1379));
    p += dot(p, p.yzx + 19.19);
    return fract((p.x + p.y) * p.z);
}
float noise2(vec2 p) {
    vec2 i = floor(p), f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(noiseHash(i), noiseHash(i + vec2(1, 0)), f.x),
               mix(noiseHash(i + vec2(0, 1)), noiseHash(i + vec2(1, 1)), f.x), f.y);
}
vec3 threeTones(float t, vec3 low, vec3 middle, vec3 high, float mid) {
    return t < mid ? mix(low,middle,t/mid) : mix(middle,high,(t-mid)/(1.0-mid));
}
