// High-contrast monochrome film grade + animated 35mm grain + subtle vignette.
// Pure black breath frames (luminance ~ 0) stay pure black so black breaths remain crisp.

float hash12(vec2 p) {
    vec3 p3 = fract(vec3(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

void main() {
    vec4 src = texture(u_input, v_uv);
    float luma = dot(src.rgb, vec3(0.299, 0.587, 0.114));

    // Preserve pure black breath / strobe frames without lifting blacks
    if (luma < 0.004) {
        fragColor = vec4(0.0, 0.0, 0.0, 1.0);
        return;
    }

    // Crushed high-contrast B&W curve (deep blacks, stark midtones, punchy highlights)
    float x = clamp((luma - blackLift) / max(0.001, 1.0 - blackLift), 0.0, 1.0);
    float curved = pow(x, gammaVal);
    float contrasted = clamp((curved - 0.5) * contrastVal + 0.5, 0.0, 1.0);

    // Subtle optical vignette
    vec2 centered = (v_uv - 0.5) * vec2(u_resolution.x / max(1.0, u_resolution.y), 1.0);
    float dist = length(centered);
    float vig = 1.0 - smoothstep(0.42, 1.18, dist) * vignetteAmount;
    float graded = contrasted * vig;

    // Deterministic per-frame 35mm film grain (stronger in midtones, gentle in shadows/highlights)
    float frameSeed = floor(u_time * 30.0) * 17.31;
    vec2 grainCoord = floor(v_uv * u_resolution * 0.5) + vec2(frameSeed, frameSeed * 0.63);
    float n = (hash12(grainCoord) + hash12(grainCoord + 19.7) - 1.0);
    float midWeight = 0.35 + 0.65 * (1.0 - abs(graded * 2.0 - 1.0));
    float finalVal = clamp(graded + n * grainAmount * midWeight, 0.0, 1.0);

    fragColor = vec4(vec3(finalVal), 1.0);
}
