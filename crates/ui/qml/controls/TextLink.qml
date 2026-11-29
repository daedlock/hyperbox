import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// A text button that reads as a link (.hb-selall__link): 500 12px/16px, accent, underlined; the
// underline thickens on hover. TextLink { text: qsTr("Try again"); onClicked: … }
T.AbstractButton {
    id: control

    hoverEnabled: true
    padding: 0
    implicitWidth: contentItem.implicitWidth
    implicitHeight: contentItem.implicitHeight
    Accessible.role: Accessible.Button
    Accessible.name: text

    contentItem: Label {
        style: Theme.text.labelSm
        color: control.enabled ? Theme.accent : Theme.fgDisabled
        font.underline: true
        text: control.text
        // .hb-selall__link:hover: text-decoration-thickness 2px.
        Rectangle {
            visible: control.hovered && control.enabled
            anchors { left: parent.left; right: parent.right }
            y: parent.baselineOffset + 2 // text-underline-offset: 2px
            height: 2
            color: Theme.accent
        }
    }
    background: FocusRing {
        visible: control.visualFocus
        radius: 2
    }
}
