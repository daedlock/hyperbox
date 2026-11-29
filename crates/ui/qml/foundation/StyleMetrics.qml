import QtQuick
import Hyperbox.Ui

// The CSS `ch` unit of a type style: StyleMetrics { id: m; style: Theme.text.body } … 52 * m.ch.
// A property, so bindings follow font changes (a FontMetrics.advanceWidth() call would not).
// It binds each font part, as Label does: a whole-font assignment from a style gives the default
// font in compiled QML.
TextMetrics {
    property QtObject style: Theme.text.body
    // The advance of "0", which CSS calls 1ch.
    readonly property real ch: advanceWidth

    text: "0"
    // Live preview destroys the theme styles before the old scene has finished unloading.
    font.family: style?.font.family ?? ""
    font.pixelSize: style?.font.pixelSize ?? 14
    font.weight: style?.font.weight ?? Font.Normal
    font.letterSpacing: style?.font.letterSpacing ?? 0
}
