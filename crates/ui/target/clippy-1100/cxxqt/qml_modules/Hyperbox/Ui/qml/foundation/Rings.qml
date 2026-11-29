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

    Repeater {
        // Only while it shows: focus rings stay hidden until keyboard focus (HB-137).
        model: root.visible ? root.rings.slice().reverse() : []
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
