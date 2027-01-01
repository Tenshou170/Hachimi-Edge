#version 450

layout(set = 0, binding = 0) uniform sampler2D colorTex;

layout(push_constant) uniform PushConstants {
    vec4 rtMetrics; // (1/w, 1/h, w, h)
    vec4 params0;   // (cas_sharpness, deband_strength, exposure, contrast)
    vec4 params1;   // (saturation, vibrance, highlight_rolloff, is_linear)
} pc;

layout(location = 0) in vec2 v_uv;
layout(location = 0) out vec4 fragColor;

float ign(vec2 p) {
    return fract(52.9829189 * fract(dot(p, vec2(0.06711056, 0.00583715))));
}

void main() {
    float cas = pc.params0.x;
    float deband = pc.params0.y;
    float exposure = pc.params0.z;
    float contrast = pc.params0.w;
    float saturation = pc.params1.x;
    float vibrance = pc.params1.y;
    float rolloff = pc.params1.z;
    bool isLinear = pc.params1.w > 0.5;

    vec4 center = textureLod(colorTex, v_uv, 0.0);
    vec3 col = center.rgb;

    if (cas > 0.001) {
        vec3 n = textureLodOffset(colorTex, v_uv, 0.0, ivec2(0, -1)).rgb;
        vec3 s = textureLodOffset(colorTex, v_uv, 0.0, ivec2(0,  1)).rgb;
        vec3 w = textureLodOffset(colorTex, v_uv, 0.0, ivec2(-1, 0)).rgb;
        vec3 e = textureLodOffset(colorTex, v_uv, 0.0, ivec2( 1, 0)).rgb;

        vec3 mn = min(min(min(n, s), min(w, e)), col);
        vec3 mx = max(max(max(n, s), max(w, e)), col);
        vec3 invMx = 1.0 / max(mx, vec3(1e-5));
        vec3 amp = sqrt(clamp(min(mn, max(1.0 - mx, vec3(0.0))) * invMx, vec3(0.0), vec3(1.0)));
        float peak = -1.0 / mix(8.0, 5.0, clamp(cas, 0.0, 1.0));
        vec3 wt = amp * peak;
        col = max(((n + s + w + e) * wt + col) / (1.0 + 4.0 * wt), vec3(0.0));
        if (!isLinear) {
            col = min(col, vec3(1.0));
        }
    }

    if (abs(exposure) > 0.001 || rolloff > 0.001) {
        if (!isLinear) {
            col = pow(max(col, vec3(0.0)), vec3(2.2));
        }
        if (abs(exposure) > 0.001) {
            col *= exp2(exposure);
        }
        if (rolloff > 0.001) {
            // Max-channel C1 soft shoulder above linear 0.25 -> max 0.90.
            // Scaling by peak instead of luminance prevents bright whites from turning yellow.
            float peakC = max(col.r, max(col.g, col.b));
            if (peakC > 0.25) {
                float d = peakC - 0.25;
                float rng = 0.65;
                float rolled = 0.25 + rng * (d / (d + rng));
                float targetPeak = mix(peakC, rolled, clamp(rolloff, 0.0, 1.0));
                col *= (targetPeak / max(peakC, 1e-5));
            }
        }
        if (!isLinear) {
            col = pow(clamp(col, vec3(0.0), vec3(1.0)), vec3(1.0 / 2.2));
        } else {
            col = clamp(col, vec3(0.0), vec3(1.0));
        }
    }

    if (abs(contrast - 1.0) > 0.001) {
        col = clamp((col - 0.5) * contrast + 0.5, vec3(0.0), vec3(1.0));
    }

    if (abs(saturation - 1.0) > 0.001 || abs(vibrance) > 0.001) {
        float luma = dot(col, vec3(0.2126, 0.7152, 0.0722));
        float mxC = max(col.r, max(col.g, col.b));
        float mnC = min(col.r, min(col.g, col.b));
        float curSat = clamp(mxC - mnC, 0.0, 1.0);
        float totalSat = max(saturation + vibrance * (1.0 - curSat), 0.0);
        col = clamp(mix(vec3(luma), col, totalSat), vec3(0.0), vec3(1.0));
    }

    if (deband > 0.001) {
        vec2 p = gl_FragCoord.xy;
        float dither = (ign(p) - ign(p + vec2(17.0, 31.0))) * (deband / 255.0);
        col = clamp(col + dither, vec3(0.0), vec3(1.0));
    }

    fragColor = vec4(col, center.a);
}
