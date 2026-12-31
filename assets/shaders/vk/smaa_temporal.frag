#version 450

layout(set = 0, binding = 0) uniform sampler2D colorTex;
layout(set = 0, binding = 1) uniform sampler2D historyTex;

layout(push_constant) uniform PushConstants {
    vec4 rtMetrics;
} pc;

layout(location = 0) in vec2 v_uv;
layout(location = 0) out vec4 fragColor;
layout(location = 1) out vec4 historyOut;

void main() {
    ivec2 pxCoord = ivec2(gl_FragCoord.xy);
    ivec2 maxCoord = ivec2(pc.rtMetrics.zw) - ivec2(1);
    vec4 curr = texelFetch(colorTex, pxCoord, 0);
    vec3 hist = texelFetch(historyTex, pxCoord, 0).rgb;

    vec3 cN = texelFetch(colorTex, clamp(pxCoord + ivec2(0, -1), ivec2(0), maxCoord), 0).rgb;
    vec3 cS = texelFetch(colorTex, clamp(pxCoord + ivec2(0, 1), ivec2(0), maxCoord), 0).rgb;
    vec3 cW = texelFetch(colorTex, clamp(pxCoord + ivec2(-1, 0), ivec2(0), maxCoord), 0).rgb;
    vec3 cE = texelFetch(colorTex, clamp(pxCoord + ivec2(1, 0), ivec2(0), maxCoord), 0).rgb;

    vec3 m1 = curr.rgb + cN + cS + cW + cE;
    vec3 m2 = curr.rgb * curr.rgb + cN * cN + cS * cS + cW * cW + cE * cE;
    vec3 minC = min(curr.rgb, min(min(cN, cS), min(cW, cE)));
    vec3 maxC = max(curr.rgb, max(max(cN, cS), max(cW, cE)));

    vec3 mean = m1 * 0.2;
    vec3 stddev = sqrt(max(vec3(0.0), m2 * 0.2 - mean * mean));
    vec3 clipMin = max(minC, mean - stddev * 0.75);
    vec3 clipMax = min(maxC, mean + stddev * 0.75);
    vec3 clampedHist = clamp(hist, clipMin, clipMax);

    vec3 rangeVec = maxC - minC;
    float localRange = max(max(rangeVec.r, rangeVec.g), rangeVec.b);
    float edgeFactor = smoothstep(0.03, 0.12, localRange);

    vec3 outVec = max(vec3(0.0), max(minC - hist, hist - maxC));
    float distOutside = max(max(outVec.r, outVec.g), outVec.b);
    float motionReject = 1.0 - smoothstep(0.01, 0.10, distOutside);
    float alpha = 0.50 * edgeFactor * motionReject;
    vec4 result = vec4(mix(curr.rgb, clampedHist, alpha), curr.a);
    fragColor = result;
    historyOut = result;
}
