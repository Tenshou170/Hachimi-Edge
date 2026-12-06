#version 450

layout(set = 0, binding = 0) uniform sampler2D colorTex;

layout(push_constant) uniform PushConstants {
    vec4 rtMetrics;
} pc;

layout(location = 0) in vec2 v_uv;
layout(location = 0) out vec4 fragColor;

float FxaaLuma(vec3 rgb) {
    return dot(rgb, vec3(0.299, 0.587, 0.114));
}

void main() {
    vec2 posM = v_uv;
    vec2 rcpFrame = pc.rtMetrics.xy;
    vec4 rgbyM = textureLod(colorTex, posM, 0.0);
    float lumaM = FxaaLuma(rgbyM.rgb);
    float lumaS = FxaaLuma(textureLodOffset(colorTex, posM, 0.0, ivec2(0, 1)).rgb);
    float lumaE = FxaaLuma(textureLodOffset(colorTex, posM, 0.0, ivec2(1, 0)).rgb);
    float lumaN = FxaaLuma(textureLodOffset(colorTex, posM, 0.0, ivec2(0, -1)).rgb);
    float lumaW = FxaaLuma(textureLodOffset(colorTex, posM, 0.0, ivec2(-1, 0)).rgb);

    float maxSM = max(lumaS, lumaM);
    float minSM = min(lumaS, lumaM);
    float maxESM = max(lumaE, maxSM);
    float minESM = min(lumaE, minSM);
    float maxWN = max(lumaN, lumaW);
    float minWN = min(lumaN, lumaW);
    float rangeMax = max(maxWN, maxESM);
    float rangeMin = min(minWN, minESM);
    float range = rangeMax - rangeMin;
    if (range < max(0.0625, rangeMax * 0.125)) {
        fragColor = rgbyM;
        return;
    }

    float lumaNW = FxaaLuma(textureLodOffset(colorTex, posM, 0.0, ivec2(-1, -1)).rgb);
    float lumaSE = FxaaLuma(textureLodOffset(colorTex, posM, 0.0, ivec2(1, 1)).rgb);
    float lumaNE = FxaaLuma(textureLodOffset(colorTex, posM, 0.0, ivec2(1, -1)).rgb);
    float lumaSW = FxaaLuma(textureLodOffset(colorTex, posM, 0.0, ivec2(-1, 1)).rgb);

    float lumaNS = lumaN + lumaS;
    float lumaWE = lumaW + lumaE;
    float subpixRcpRange = 1.0 / range;
    float subpixNSWE = lumaNS + lumaWE;
    float edgeHorz1 = (-2.0 * lumaM) + lumaNS;
    float edgeVert1 = (-2.0 * lumaM) + lumaWE;

    float lumaNESE = lumaNE + lumaSE;
    float lumaNWNE = lumaNW + lumaNE;
    float edgeHorz2 = (-2.0 * lumaE) + lumaNESE;
    float edgeVert2 = (-2.0 * lumaN) + lumaNWNE;

    float lumaNWSW = lumaNW + lumaSW;
    float lumaSWSE = lumaSW + lumaSE;
    float edgeHorz4 = (abs(edgeHorz1) * 2.0) + abs(edgeHorz2);
    float edgeVert4 = (abs(edgeVert1) * 2.0) + abs(edgeVert2);
    float edgeHorz3 = (-2.0 * lumaW) + lumaNWSW;
    float edgeVert3 = (-2.0 * lumaS) + lumaSWSE;
    float edgeHorz = abs(edgeHorz3) + edgeHorz4;
    float edgeVert = abs(edgeVert3) + edgeVert4;

    float subpixNWSWNESE = lumaNWSW + lumaNESE;
    float lengthSign = rcpFrame.x;
    bool horzSpan = edgeHorz >= edgeVert;
    float subpixA = subpixNSWE * 2.0 + subpixNWSWNESE;

    if (!horzSpan) lumaN = lumaW;
    if (!horzSpan) lumaS = lumaE;
    if (horzSpan) lengthSign = rcpFrame.y;
    float subpixB = (subpixA * (1.0 / 12.0)) - lumaM;

    float gradientN = lumaN - lumaM;
    float gradientS = lumaS - lumaM;
    float lumaNN = lumaN + lumaM;
    float lumaSS = lumaS + lumaM;
    bool pairN = abs(gradientN) >= abs(gradientS);
    float gradient = max(abs(gradientN), abs(gradientS));
    if (pairN) lengthSign = -lengthSign;
    float subpixC = clamp(abs(subpixB) * subpixRcpRange, 0.0, 1.0);

    vec2 posB = posM;
    vec2 offNP;
    offNP.x = (!horzSpan) ? 0.0 : rcpFrame.x;
    offNP.y = (horzSpan) ? 0.0 : rcpFrame.y;
    if (!horzSpan) posB.x += lengthSign * 0.5;
    if (horzSpan) posB.y += lengthSign * 0.5;

    vec2 posN = posB - offNP;
    vec2 posP = posB + offNP;
    float subpixD = ((-2.0) * subpixC) + 3.0;
    float lumaEndN = FxaaLuma(textureLod(colorTex, posN, 0.0).rgb);
    float subpixE = subpixC * subpixC;
    float lumaEndP = FxaaLuma(textureLod(colorTex, posP, 0.0).rgb);

    if (!pairN) lumaNN = lumaSS;
    float gradientScaled = gradient * 0.25;
    bool lumaMLTZero = (lumaM - lumaNN * 0.5) < 0.0;

    float subpixF = subpixD * subpixE;
    lumaEndN -= lumaNN * 0.5;
    lumaEndP -= lumaNN * 0.5;
    bool doneN = abs(lumaEndN) >= gradientScaled;
    bool doneP = abs(lumaEndP) >= gradientScaled;
    if (!doneN) posN -= offNP * 1.5;
    if (!doneP) posP += offNP * 1.5;

    float steps[4] = float[4](2.0, 2.0, 2.0, 4.0);
    for (int s = 0; s < 4; s++) {
        if (doneN && doneP) break;
        if (!doneN) lumaEndN = FxaaLuma(textureLod(colorTex, posN, 0.0).rgb) - lumaNN * 0.5;
        if (!doneP) lumaEndP = FxaaLuma(textureLod(colorTex, posP, 0.0).rgb) - lumaNN * 0.5;
        doneN = abs(lumaEndN) >= gradientScaled;
        doneP = abs(lumaEndP) >= gradientScaled;
        if (!doneN) posN -= offNP * steps[s];
        if (!doneP) posP += offNP * steps[s];
    }

    float dstN = horzSpan ? (posM.x - posN.x) : (posM.y - posN.y);
    float dstP = horzSpan ? (posP.x - posM.x) : (posP.y - posM.y);
    bool directionN = dstN < dstP;
    float dst = min(dstN, dstP);
    bool goodSpan = ((directionN ? lumaEndN : lumaEndP) < 0.0) != lumaMLTZero;
    float spanLength = dstP + dstN;
    float pixelOffset = (dst * (-1.0 / spanLength)) + 0.5;
    float subpixOffset = subpixF * subpixF * 0.75;
    float finalOffset = max(goodSpan ? pixelOffset : 0.0, subpixOffset);

    if (!horzSpan) posM.x += finalOffset * lengthSign;
    if (horzSpan) posM.y += finalOffset * lengthSign;
    fragColor = vec4(textureLod(colorTex, posM, 0.0).rgb, rgbyM.a);
}
