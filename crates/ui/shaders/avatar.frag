// Coordinates span the avatar. Crop the original image and cover the circular
// edge over one screen pixel, including at fractional window scales.
#version 440
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 crop;
};
layout(binding = 1) uniform sampler2D source;

void main() {
    vec2 centered = qt_TexCoord0 - vec2(0.5);
    float radius = length(centered);
    float coverage = clamp((0.5 - radius) / max(fwidth(radius), 0.00001) + 0.5, 0.0, 1.0);
    fragColor = texture(source, centered * crop + vec2(0.5)) * (coverage * qt_Opacity);
}
