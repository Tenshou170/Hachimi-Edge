#version 450

layout(location = 0) in vec2 a_pos;
layout(location = 1) in vec2 a_tc;
layout(location = 2) in vec4 a_srgba;

layout(location = 0) out vec4 v_rgba_in_gamma;
layout(location = 1) out vec2 v_tc;

layout(push_constant) uniform Push {
    vec2 screen_size;
    int pre_transform;
    float output_linear;
} pc;

void main() {
    vec2 ndc = vec2(
        2.0 * a_pos.x / pc.screen_size.x - 1.0,
        2.0 * a_pos.y / pc.screen_size.y - 1.0
    );
    vec2 rot;
    if (pc.pre_transform == 1) {
        rot = vec2(-ndc.y, ndc.x);
    } else if (pc.pre_transform == 2) {
        rot = vec2(-ndc.x, -ndc.y);
    } else if (pc.pre_transform == 3) {
        rot = vec2(ndc.y, -ndc.x);
    } else {
        rot = ndc;
    }
    gl_Position = vec4(rot, 0.0, 1.0);
    v_rgba_in_gamma = a_srgba;
    v_tc = a_tc;
}
