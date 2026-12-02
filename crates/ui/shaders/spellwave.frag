// The wavy line under a misspelled word: a sine wave across the item, `thickness` px wide,
// one period every `period` px, as high as the item. Antialiased over one screen pixel.
#version 440
layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec4 color;
    vec2 size;
    float period;
    float thickness;
};

void main() {
    vec2 p = qt_TexCoord0 * size;
    float amplitude = max(0.0, size.y - thickness) * 0.5;
    float k = 6.2831853 / period;
    float wave = size.y * 0.5 - amplitude * sin(p.x * k);
    // The distance to the curve, not only the vertical one, so the steep parts keep their width.
    float slope = amplitude * k * cos(p.x * k);
    float distance = abs(p.y - wave) / sqrt(1.0 + slope * slope);
    float pixel = max(fwidth(p.y), 0.00001);
    float coverage = clamp((thickness * 0.5 - distance) / pixel + 0.5, 0.0, 1.0);
    fragColor = vec4(color.rgb * color.a, color.a) * (coverage * qt_Opacity);
}
