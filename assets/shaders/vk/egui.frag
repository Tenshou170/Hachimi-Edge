#version 450

layout(set = 0, binding = 0) uniform sampler2D u_sampler;

layout(location = 0) in vec4 v_rgba_in_gamma;
layout(location = 1) in vec2 v_tc;

layout(location = 0) out vec4 f_color;

layout(push_constant) uniform Push {
    vec2 screen_size;
    int pre_transform;
    float output_linear;
} pc;

vec3 srgb_to_linear(vec3 c) {
    bvec3 cutoff = lessThan(c, vec3(0.04045));
    vec3 higher = pow((c + vec3(0.055)) / vec3(1.055), vec3(2.4));
    vec3 lower = c / vec3(12.92);
    return mix(higher, lower, cutoff);
}

void main() {
    vec4 texture_in_gamma = texture(u_sampler, v_tc);
    vec4 frag_color_gamma = v_rgba_in_gamma * texture_in_gamma;
    if (pc.output_linear > 0.5) {
        float a = frag_color_gamma.a;
        if (a > 0.0001) {
            frag_color_gamma.rgb = srgb_to_linear(clamp(frag_color_gamma.rgb / a, 0.0, 1.0)) * a;
        } else {
            frag_color_gamma.rgb = vec3(0.0);
        }
    }
    f_color = frag_color_gamma;
}
