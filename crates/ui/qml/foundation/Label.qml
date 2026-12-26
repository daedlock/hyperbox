import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// Text in one of the type styles: Label { style: Theme.text.body; text: qsTr("…") }.
// The line height is fixed, as in CSS, so rows and controls keep their size with any font.
Text {
    id: root

    property QtObject style: Theme.text.body

    // Each part on its own, so an instance can change one part (font.weight: 600) and keep the rest.
    // Live preview destroys the theme styles before the old scene has finished unloading.
    font.family: style?.font.family ?? ""
    font.pixelSize: style?.font.pixelSize ?? 14
    font.weight: style?.font.weight ?? Font.Normal
    font.letterSpacing: style?.font.letterSpacing ?? 0
    lineHeight: style?.lineHeight ?? font.pixelSize
    lineHeightMode: Text.FixedHeight
    color: Theme.fg
    textFormat: Text.PlainText
    // Qt layouts give whole-pixel widths. A text that can be cut asks for its width rounded up, so it
    // is never cut by a fraction of a pixel; other text keeps its exact width, as in the browser.
    Layout.preferredWidth: elide === Text.ElideNone ? implicitWidth : Math.ceil(implicitWidth)
    renderType: Text.NativeRendering

    // CSS centers the glyphs in each line box (half-leading); Qt puts the baseline at the font's
    // ascent from the top of the line, or at the line height less the descent when the line is
    // shorter than the font (14 px Geist in a 16 px line), which is higher. Chrome rounds ascent and
    // descent to whole pixels and puts the baseline at floor(half-leading) + ascent, so baselines
    // land on whole pixels. This moves the glyphs there, with a transform, so the layout size does
    // not change. Metrics come from `style` (shared per TextStyle instead of a FontMetrics per
    // Label) when the label keeps the style's family; a different pixel size scales them linearly,
    // and any other family or plain style object reads its own font's metrics through FontCatalog.
    readonly property bool _useStyleMetrics: !!style && style.ascent !== undefined && font.family === style.font.family
    readonly property real _scale: _useStyleMetrics && style.font.pixelSize > 0 && font.pixelSize !== style.font.pixelSize
        ? font.pixelSize / style.font.pixelSize : 1
    readonly property point _ownMetrics: _useStyleMetrics ? Qt.point(0, 0) : FontCatalog.verticalMetrics(font)
    readonly property real _rawAscent: _useStyleMetrics ? style.ascent * _scale : _ownMetrics.x
    readonly property real _rawDescent: _useStyleMetrics ? style.descent * _scale : _ownMetrics.y
    readonly property int _ascent: Math.round(_rawAscent)
    readonly property int _halfLeading: Math.floor((lineHeight - _ascent - Math.round(_rawDescent)) / 2)
    readonly property real _qtBaseline: Math.min(_rawAscent, lineHeight - _rawDescent)
    transform: Translate { y: root._halfLeading + root._ascent - root._qtBaseline }
}
