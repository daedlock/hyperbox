import QtQuick
import Hyperbox.Ui

// One CSS box-shadow blur layer around a rounded rectangle the size of the parent,
// as an exact Gaussian. Surface uses one per layer of its Theme.shadow level.
ShaderEffect {
    id: root

    // One entry of Theme.shadow.<level>.layers: { x, y, blur, spread, color }.
    required property var shadow
    property real radius: 0

    readonly property real reach: 1.5 * shadow.blur + shadow.spread + Math.max(Math.abs(shadow.x), Math.abs(shadow.y))

    // The effect reaches past the shape by the blur's 3 sigma, the spread and the offset.
    anchors.fill: parent
    anchors.margins: -reach

    // Shader uniforms. `box` is the shadow shape inside this item: the parent's rectangle, moved by
    // the offset and grown by the spread.
    readonly property rect box: Qt.rect(reach + shadow.x - shadow.spread, reach + shadow.y - shadow.spread,
                                        width - 2 * reach + 2 * shadow.spread, height - 2 * reach + 2 * shadow.spread)
    readonly property real corner: Math.max(0, radius + shadow.spread)
    readonly property real sigma: shadow.blur / 2
    readonly property color color: shadow.color
    readonly property size itemSize: Qt.size(width, height)

    fragmentShader: "shaders/boxshadow.frag.qsb"
}
