import QtQuick
import Hyperbox.Ui

// An account's avatar with its color dot on the corner, in a 2 px ring of the surface under it.
//     AccountAvatar { name: "Gmail"; tone: 1 }            // 32 px, in a settings row
//     AccountAvatar { name: "Work"; tone: 3; size: 40 }   // an account page's header
Avatar {
    id: root

    property int tone: 1
    // The color under the avatar, for the ring around the dot.
    property color ground: Theme.surfaceCard

    size: 32

    Rectangle {
        anchors { right: parent.right; bottom: parent.bottom; rightMargin: -3; bottomMargin: -3 }
        width: 14
        height: 14
        radius: 7
        color: root.ground
        AccountMark {
            anchors.centerIn: parent
            tone: root.tone
            dotSize: 10
        }
    }
}
