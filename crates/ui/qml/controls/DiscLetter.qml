import QtQuick
import Hyperbox.Ui

// A letter centered on its parent by its ink (an account's first letter on its disc):
//     Rectangle { width: 16; height: 16; radius: 8; DiscLetter { font.pixelSize: 9; text: "G" } }
// `anchors.centerIn` centers the text's line box, and the line box is not the letter: Geist's
// Windows ascent and descent (1088, 262) put its middle 0.06 em above the capitals' middle, where
// Linux's (1005, 295) put it on them, so the letter sat low on Windows and the line box's odd
// height rounded it half a pixel more. Here the ink's middle goes on the parent's center: the
// baseline sits half the ink's height below it, and the side bearings come out across. No
// hinting, so the measured ink is the drawn ink at a desktop scale too (the metrics are hinted
// at the logical size, the glyphs drawn at the device size).
Text {
    id: root

    anchors.horizontalCenter: parent.horizontalCenter
    anchors.horizontalCenterOffset: width / 2 - ink.tightBoundingRect.x - ink.tightBoundingRect.width / 2
    anchors.baseline: parent.verticalCenter
    anchors.baselineOffset: -ink.tightBoundingRect.y - ink.tightBoundingRect.height / 2
    font.family: Theme.fontSans
    font.weight: 600
    font.hintingPreference: Font.PreferNoHinting
    renderType: Text.NativeRendering

    TextMetrics {
        id: ink
        font: root.font
        text: root.text
    }
}
