pragma Singleton
import QtQuick

// OKLCH colors in QML, for parts that make colors at run time (the theme editor's tracks and quick
// hues). The math is the CSS Color 4 OKLab conversion, as `hyperbox-tokens` uses it.
//     Oklch.color(0.66, 0.14, 152)        → a QML color
//     Oklch.parse("oklch(0.66 0.14 152)") → { l, c, h, alpha }
QtObject {
    function _encode(x) {
        const v = Math.min(1, Math.max(0, x))
        return v <= 0.0031308 ? 12.92 * v : 1.055 * Math.pow(v, 1 / 2.4) - 0.055
    }

    function rgb(l, c, h) {
        const a = c * Math.cos(h * Math.PI / 180), b = c * Math.sin(h * Math.PI / 180)
        const l_ = l + 0.3963377774 * a + 0.2158037573 * b
        const m_ = l - 0.1055613458 * a - 0.0638541728 * b
        const s_ = l - 0.0894841775 * a - 1.2914855480 * b
        const L = l_ * l_ * l_, M = m_ * m_ * m_, S = s_ * s_ * s_
        return [
            _encode(4.0767416621 * L - 3.3077115913 * M + 0.2309699292 * S),
            _encode(-1.2684380046 * L + 2.6097574011 * M - 0.3413193965 * S),
            _encode(-0.0041960863 * L - 0.7034186147 * M + 1.7076147010 * S)
        ]
    }

    function color(l, c, h, alpha = 1) {
        const [r, g, b] = rgb(l, c, h)
        return Qt.rgba(r, g, b, alpha)
    }

    // `oklch(L C H)` or `oklch(L C H / A)`; null when the text is not one.
    function parse(text) {
        const m = /^\s*oklch\(\s*([\d.]+)\s+([\d.]+)\s+([\d.]+)\s*(?:\/\s*([\d.]+)\s*)?\)\s*$/.exec(text ?? "")
        return m ? { l: +m[1], c: +m[2], h: +m[3], alpha: m[4] === undefined ? 1 : +m[4] } : null
    }

    function format(l, c, h) {
        return "oklch(" + l.toFixed(4) + " " + c.toFixed(4) + " " + h.toFixed(1) + ")"
    }

    // Seven colors along `fn(t)` for t in 0..1, for a ColorTrack's stops.
    function stops(fn) {
        return [0, 1, 2, 3, 4, 5, 6].map(i => fn(i / 6))
    }
}
