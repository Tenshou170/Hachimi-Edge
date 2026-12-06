#version 450

layout(set = 0, binding = 0) uniform sampler2D u_srcTex;

layout(push_constant) uniform PushConstants {
    vec2 texelSize;
    float radius;
} pc;

layout(location = 0) in vec2 v_uv;
layout(location = 0) out vec4 fragColor;

void main() {
    vec2 ts = pc.texelSize * pc.radius;
    vec2 uv = v_uv;
    vec3 s = vec3(0.0);
    s += textureLod(u_srcTex, uv + vec2(-1.0, -1.0) * ts, 0.0).rgb * 1.0;
    s += textureLod(u_srcTex, uv + vec2( 0.0, -1.0) * ts, 0.0).rgb * 2.0;
    s += textureLod(u_srcTex, uv + vec2( 1.0, -1.0) * ts, 0.0).rgb * 1.0;
    s += textureLod(u_srcTex, uv + vec2(-1.0,  0.0) * ts, 0.0).rgb * 2.0;
    s += textureLod(u_srcTex, uv, 0.0).rgb * 4.0;
    s += textureLod(u_srcTex, uv + vec2( 1.0,  0.0) * ts, 0.0).rgb * 2.0;
    s += textureLod(u_srcTex, uv + vec2(-1.0,  1.0) * ts, 0.0).rgb * 1.0;
    s += textureLod(u_srcTex, uv + vec2( 0.0,  1.0) * ts, 0.0).rgb * 2.0;
    s += textureLod(u_srcTex, uv + vec2( 1.0,  1.0) * ts, 0.0).rgb * 1.0;
    fragColor = vec4(s * (0.70 / 16.0), 1.0);
}
