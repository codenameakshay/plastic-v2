// Old-TV / CRT window for a 9:16 reel. Everything below this shader is cropped to a landscape squircle
// window centred on a black canvas, with a soft dark perimeter. Design units are px of a 1080x1920 frame;
// the shader scales with u_resolution.x / 1080.
//
// CONFIG: the window box, the corner profile and the edge ramp. These are the measured values.
//   Window box: left x=23, top y=665 (right x=1057, bottom y=1255) on a 1080x1920 frame, centred.
//   Corner profile: TX[i] is the inset from the side edge at TY[i] px below the top edge. Rendered on a white frame, the first
//   pixel brighter than luma 24 (`plastic media measure --threshold 24 --box 0,<665+row>,1080,1`) is at x =
//   314/144/106/76/50/38/30/26 for rows 1/5/10/20/40/60/90/120 below the top edge (reference 315/145/106/76/50/38/30/26).
//   TX is tuned to the vignette below: the darkest edge pixels fall under luma 24, so TX[1] and TX[2] are not simply x - 23.
//   It is a squircle: the top edge curves gently down into the corner. A plain rounded rectangle of
//   radius 117 gives x=125 at row 1 (reference: 315), so do not use one.
//   Vignette: on a white frame the top edge reads 52/77/126/196 at 6/12/24/41 px inward (reference 51/90/126 at 1/2/4% of the
//   window height). It is soft and wide on purpose. A 14 px ramp read far too bright and sharp.
//   If you change EDGE_DARK or EDGE_RAMP, re-measure the rows above and retune TX[1] and TX[2].
const vec2 HALF = vec2(517.0, 295.0);       // half width and half height of the window
const vec2 CENTRE = vec2(540.0, 960.0);     // window centre
const float EDGE_DARK = 0.10;               // brightness at the very edge (1 = no vignette)
const float EDGE_RAMP = 56.0;              // px inward to full brightness; lower = tighter vignette, raise = softer
const float FEATHER = 1.0;                  // px of anti-alias on the cut
const float TY[10] = float[](0.0, 1.0, 5.0, 10.0, 20.0, 40.0, 60.0, 90.0, 120.0, 160.0);
const float TX[10] = float[](520.0, 248.0, 116.0, 82.0, 53.0, 27.0, 14.0, 6.0, 2.0, 0.0);

float insetAtDepth(float y) {
    if (y <= 0.0) return TX[0];
    for (int i = 0; i < 9; i++) {
        if (y <= TY[i + 1]) return mix(TX[i], TX[i + 1], (y - TY[i]) / (TY[i + 1] - TY[i]));
    }
    return 0.0;
}

float depthAtInset(float x) {
    if (x <= 0.0) return TY[9];
    for (int i = 9; i > 0; i--) {
        if (x <= TX[i - 1]) return mix(TY[i], TY[i - 1], (x - TX[i]) / (TX[i - 1] - TX[i]));
    }
    return 0.0;
}

void main() {
    float s = u_resolution.x / 1080.0;
    vec2 p = vec2(v_uv.x, 1.0 - v_uv.y) * u_resolution / s;   // design px, origin top-left
    vec2 q = abs(p - CENTRE);                                  // mirror all four corners
    float dx = HALF.x - q.x;                                   // distance in from the side edge
    float dy = HALF.y - q.y;                                   // distance in from the top or bottom edge
    float ex = dx - insetAtDepth(max(dy, 0.0));
    float ey = dy - depthAtInset(max(dx, 0.0));
    float dist = min(ex, ey);                                  // px inside the squircle; negative = cut
    float mask = smoothstep(-0.5 * FEATHER, FEATHER, dist);

    vec3 col = texture(u_input, v_uv).rgb;
    float shade = clamp(EDGE_DARK + (1.0 - EDGE_DARK) * dist / EDGE_RAMP, EDGE_DARK, 1.0);
    fragColor = vec4(col * shade * mask, 1.0);
}
