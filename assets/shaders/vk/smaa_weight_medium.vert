#version 450
layout(push_constant) uniform PushConstants {
    vec4 rtMetrics;
} pc;
#define SMAA_RT_METRICS pc.rtMetrics
#define SMAA_GLSL_4 1
#define SMAA_INCLUDE_VS 1
#define SMAA_INCLUDE_PS 0
#define SMAA_PRESET_MEDIUM 1
#include "../../SMAA.hlsl"
layout(location = 0) out vec2 v_uv;
layout(location = 1) out vec2 v_pixcoord;
layout(location = 2) out vec4 v_offset[3];
void main() {
    v_uv = vec2((gl_VertexIndex << 1) & 2, gl_VertexIndex & 2);
    gl_Position = vec4(v_uv * 2.0 - 1.0, 0.0, 1.0);
    SMAABlendingWeightCalculationVS(v_uv, v_pixcoord, v_offset);
}
