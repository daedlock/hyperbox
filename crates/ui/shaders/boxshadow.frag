// One CSS box-shadow blur layer: a rounded rectangle convolved with a Gaussian (sigma = blur / 2).
// Exact along x with erf; along y a midpoint sum over ±3 sigma. After Evan Wallace,
// "Fast Rounded Rectangle Shadows" (2015).
#version 440

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec4 box;       // the shadow shape in item px: x, y, width, height
    float corner;   // its corner radius in px
    float sigma;
    vec4 color;     // premultiplied
    vec2 itemSize;
};

const int SAMPLES = 12;
const float PI = 3.14159265;

vec2 erf2(vec2 x) {
    vec2 s = sign(x), a = abs(x);
    x = 1.0 + (0.278393 + (0.230389 + 0.000972 * a + 0.078108 * a * a) * a) * a;
    x *= x;
    return s - s / (x * x);
}

float gaussian(float x) {
    return exp(-(x * x) / (2.0 * sigma * sigma)) / (sqrt(2.0 * PI) * sigma);
}

// The blurred coverage along x of the box row at height y (relative to the box center).
float rowX(float x, float y, vec2 half_) {
    float delta = min(half_.y - corner - abs(y), 0.0);
    float curved = half_.x - corner + sqrt(max(0.0, corner * corner - delta * delta));
    vec2 integral = 0.5 + 0.5 * erf2((x + vec2(-curved, curved)) * (sqrt(0.5) / sigma));
    return integral.y - integral.x;
}

void main() {
    vec2 half_ = box.zw * 0.5;
    vec2 p = qt_TexCoord0 * itemSize - (box.xy + half_);
    float start = clamp(-3.0 * sigma, p.y - half_.y, p.y + half_.y);
    float end = clamp(3.0 * sigma, p.y - half_.y, p.y + half_.y);
    float step_ = (end - start) / float(SAMPLES);
    float y = start + step_ * 0.5;
    float value = 0.0;
    for (int i = 0; i < SAMPLES; ++i) {
        value += rowX(p.x, p.y - y, half_) * gaussian(y) * step_;
        y += step_;
    }
    fragColor = color * value * qt_Opacity;
}
