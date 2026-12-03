import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// Keyboard keys as printed on Linux keyboards: Kbd { keys: "Ctrl K" }. Shown only in tooltips,
// menus, the palette and the shortcut sheet.
Row {
    id: root

    // Space-separated keys.
    property string keys
    // The key face. Inside floating layers (tooltip, menu, palette) use Theme.surfaceRaisedHover.
    property color keyColor: Theme.surface
    // fg-disabled on a disabled menu item.
    property color textColor: Theme.fgMuted

    spacing: 3
    Accessible.role: Accessible.StaticText
    Accessible.name: keys

    // Made the first time the hint shows, then kept (as Icon): menus and rows hold hidden key
    // hints from the start, and a page that hides and shows again does not build them again.
    property bool shown: false
    onVisibleChanged: if (visible) shown = true
    Component.onCompleted: if (visible) shown = true
    Repeater {
        model: root.shown ? root.keys.split(" ").filter(k => k !== "") : []
        delegate: T.Control {
            id: cap

            required property string modelData

            // .hb-kbd: min-width 18, height 18, padding 0 5px, border 1 px (2 px at the bottom).
            implicitWidth: Math.max(18, Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding)))
            implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
            leftPadding: 6
            rightPadding: 6
            topPadding: 1
            bottomPadding: 2

            background: Rectangle {
                implicitHeight: 18
                radius: Theme.radiusXs
                color: Theme.lineStrong
                // The face inside the border.
                Rectangle {
                    anchors { fill: parent; leftMargin: 1; rightMargin: 1; topMargin: 1; bottomMargin: 2 }
                    radius: Theme.radiusXs - 1
                    color: root.keyColor
                }
            }

            contentItem: Label {
                horizontalAlignment: Text.AlignHCenter
                verticalAlignment: Text.AlignVCenter
                style: Theme.text.monoKey
                color: root.textColor
                text: cap.modelData
            }
        }
    }
}
