import QtQuick
import Hyperbox.Ui

// A 1 px fg caret (.hb-reply__caret) that blinks with motion and stays still at motion scale 0.
Rectangle {
    id: caret
    required property Item input
    width: 1
    color: Theme.fg
    visible: input.cursorVisible && (Theme.motionScale === 0 || blink.on)
    Timer {
        id: blink
        property bool on: true
        interval: Qt.styleHints.cursorFlashTime / 2
        running: caret.input.cursorVisible && Theme.motionScale > 0
        repeat: true
        onRunningChanged: on = true
        onTriggered: on = !on
    }
}
