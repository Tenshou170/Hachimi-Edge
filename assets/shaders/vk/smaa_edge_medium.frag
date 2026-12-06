#version 450
layout(push_constant) uniform PushConstants {
    vec4 rtMetrics;
} pc;
#define SMAA_RT_METRICS pc.rtMetrics
#define SMAA_GLSL_4 1
#define SMAA_INCLUDE_VS 0
#define SMAA_INCLUDE_PS 1
#define SMAA_PRESET_MEDIUM 1
#include "../../SMAA.hlsl"
layout(set = 0, binding = 0) uniform sampler2D colorTex;
layout(location = 0) in vec2 v_uv;
layout(location = 1) in vec4 v_offset[3];
layout(location = 0) out vec4 fragColor;
void main() {
    vec2 edges = SMAAColorEdgeDetectionPS(v_uv, v_offset, colorTex);
    if (dot(edges, vec2(1.0)) == 0.0) discard;
    fragColor = vec4(edges, 0.0, 1.0);
}
