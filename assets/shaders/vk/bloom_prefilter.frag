#version 450

layout(set = 0, binding = 0) uniform sampler2D u_srcTex;

layout(push_constant) uniform PushConstants {
    vec2 texelSize;
    float threshold;
    float intensity;
    float manualSrgb;
} pc;

layout(location = 0) in vec2 v_uv;
layout(location = 0) out vec4 fragColor;

float Luminance(vec3 c) {
    return dot(c, vec3(0.2126, 0.7152, 0.0722));
}

vec3 KarisAvg(vec3 a, vec3 b, vec3 c, vec3 d) {
    float wa = 1.0 / (1.0 + Luminance(a));
    float wb = 1.0 / (1.0 + Luminance(b));
    float wc = 1.0 / (1.0 + Luminance(c));
    float wd = 1.0 / (1.0 + Luminance(d));
    return (a * wa + b * wb + c * wc + d * wd) / max(wa + wb + wc + wd, 1e-4);
}

vec3 SrgbToLinear(vec3 c) {
    c = max(c, vec3(0.0));
    return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(vec3(0.04045), c));
}

vec3 SoftThreshold(vec3 c, float thresh) {
    if (pc.manualSrgb > 0.5) {
        c = SrgbToLinear(c);
    }
    float knee = 0.16;
    vec3 soft = clamp(c - thresh + knee, 0.0, 2.0 * knee);
    soft = (soft * soft) / (4.0 * knee + 1e-4);
    return clamp(max(soft, max(c - thresh, 0.0)) * (pc.intensity * 0.40), 0.0, 1.0);
}

void main() {
    vec2 ts = pc.texelSize;
    vec2 uv = v_uv;
    vec3 a = SoftThreshold(textureLod(u_srcTex, uv + vec2(-2.0, -2.0) * ts, 0.0).rgb, pc.threshold);
    vec3 b = SoftThreshold(textureLod(u_srcTex, uv + vec2( 0.0, -2.0) * ts, 0.0).rgb, pc.threshold);
    vec3 c = SoftThreshold(textureLod(u_srcTex, uv + vec2( 2.0, -2.0) * ts, 0.0).rgb, pc.threshold);
    vec3 d = SoftThreshold(textureLod(u_srcTex, uv + vec2(-1.0, -1.0) * ts, 0.0).rgb, pc.threshold);
    vec3 e = SoftThreshold(textureLod(u_srcTex, uv + vec2( 1.0, -1.0) * ts, 0.0).rgb, pc.threshold);
    vec3 f = SoftThreshold(textureLod(u_srcTex, uv + vec2(-2.0,  0.0) * ts, 0.0).rgb, pc.threshold);
    vec3 g = SoftThreshold(textureLod(u_srcTex, uv, 0.0).rgb, pc.threshold);
    vec3 h = SoftThreshold(textureLod(u_srcTex, uv + vec2( 2.0,  0.0) * ts, 0.0).rgb, pc.threshold);
    vec3 i = SoftThreshold(textureLod(u_srcTex, uv + vec2(-1.0,  1.0) * ts, 0.0).rgb, pc.threshold);
    vec3 j = SoftThreshold(textureLod(u_srcTex, uv + vec2( 1.0,  1.0) * ts, 0.0).rgb, pc.threshold);
    vec3 k = SoftThreshold(textureLod(u_srcTex, uv + vec2(-2.0,  2.0) * ts, 0.0).rgb, pc.threshold);
    vec3 l = SoftThreshold(textureLod(u_srcTex, uv + vec2( 0.0,  2.0) * ts, 0.0).rgb, pc.threshold);
    vec3 m = SoftThreshold(textureLod(u_srcTex, uv + vec2( 2.0,  2.0) * ts, 0.0).rgb, pc.threshold);

    vec3 g0 = KarisAvg(a, b, f, g) * 0.125;
    vec3 g1 = KarisAvg(b, c, g, h) * 0.125;
    vec3 g2 = KarisAvg(f, g, k, l) * 0.125;
    vec3 g3 = KarisAvg(g, h, l, m) * 0.125;
    vec3 g4 = KarisAvg(d, e, i, j) * 0.5;
    fragColor = vec4(g0 + g1 + g2 + g3 + g4, 1.0);
}
