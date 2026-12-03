import QtQuick
import Hyperbox.Ui

// Sharp outline rings around the parent, as CSS `0 0 0 <width> <color>` shadow layers.
// The first ring in the list paints on top, as in CSS.
Item {
    id: root

    // A Theme.shadow.<level>.rings list: [{ width, color }].
    property var rings: []
    property real radius: 0

    anchors.fill: parent

    // Made the first time the rings show, then kept (as Icon): focus rings stay hidden until
    // keyboard focus, and a page that hides and shows again does not build them again.
    property bool shown: false
    onVisibleChanged: if (visible) shown = true
    Component.onCompleted: if (visible) shown = true
    Repeater {
        model: root.shown ? root.rings.slice().reverse() : []
        delegate: Rectangle {
            required property var modelData
            anchors.fill: parent
            anchors.margins: -modelData.width
            radius: root.radius + modelData.width
            color: "transparent"
            border.width: modelData.width
            border.color: modelData.color
        }
    }
}
