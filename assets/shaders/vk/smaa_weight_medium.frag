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
layout(set = 0, binding = 0) uniform sampler2D edgesTex;
layout(set = 0, binding = 1) uniform sampler2D areaTex;
layout(set = 0, binding = 2) uniform sampler2D searchTex;
layout(location = 0) in vec2 v_uv;
layout(location = 1) in vec2 v_pixcoord;
layout(location = 2) in vec4 v_offset[3];
layout(location = 0) out vec4 fragColor;
void main() {
    fragColor = SMAABlendingWeightCalculationPS(v_uv, v_pixcoord, v_offset, edgesTex, areaTex, searchTex, vec4(0.0));
}
