#version 450

layout(set = 0, binding = 0) uniform sampler2D u_srcTex;

layout(push_constant) uniform PushConstants {
    vec2 texelSize;
    float manualSrgb;
} pc;

layout(location = 0) in vec2 v_uv;
layout(location = 0) out vec4 fragColor;

vec3 LinearToSrgb(vec3 c) {
    c = clamp(c, 0.0, 1.0);
    return mix(c * 12.92, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(vec3(0.0031308), c));
}

void main() {
    vec2 ts = pc.texelSize;
    vec2 uv = v_uv;
    vec3 a = textureLod(u_srcTex, uv + vec2(-2.0, -2.0) * ts, 0.0).rgb;
    vec3 b = textureLod(u_srcTex, uv + vec2( 0.0, -2.0) * ts, 0.0).rgb;
    vec3 c = textureLod(u_srcTex, uv + vec2( 2.0, -2.0) * ts, 0.0).rgb;
    vec3 d = textureLod(u_srcTex, uv + vec2(-1.0, -1.0) * ts, 0.0).rgb;
    vec3 e = textureLod(u_srcTex, uv + vec2( 1.0, -1.0) * ts, 0.0).rgb;
    vec3 f = textureLod(u_srcTex, uv + vec2(-2.0,  0.0) * ts, 0.0).rgb;
    vec3 g = textureLod(u_srcTex, uv, 0.0).rgb;
    vec3 h = textureLod(u_srcTex, uv + vec2( 2.0,  0.0) * ts, 0.0).rgb;
    vec3 i = textureLod(u_srcTex, uv + vec2(-1.0,  1.0) * ts, 0.0).rgb;
    vec3 j = textureLod(u_srcTex, uv + vec2( 1.0,  1.0) * ts, 0.0).rgb;
    vec3 k = textureLod(u_srcTex, uv + vec2(-2.0,  2.0) * ts, 0.0).rgb;
    vec3 l = textureLod(u_srcTex, uv + vec2( 0.0,  2.0) * ts, 0.0).rgb;
    vec3 m = textureLod(u_srcTex, uv + vec2( 2.0,  2.0) * ts, 0.0).rgb;

    vec3 o = (e + d + i + j) * 0.125;
    o += (a + b + f + g) * 0.03125;
    o += (b + c + g + h) * 0.03125;
    o += (f + g + k + l) * 0.03125;
    o += (g + h + l + m) * 0.03125;
    vec3 bloom = clamp(o * 0.52, 0.0, 1.0);
    if (pc.manualSrgb > 0.5) {
        bloom = LinearToSrgb(bloom);
    }
    fragColor = vec4(bloom, 0.0);
}
