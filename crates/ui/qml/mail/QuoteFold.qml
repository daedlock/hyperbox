import QtQuick
import Hyperbox.Ui

// The folded quote of a reply, or the forwarded message, under the composer's text: "•••", as
// Gmail shows it. A click puts the quote in the text, where the person can trim or delete it;
// left folded, it is sent as it is.
//     QuoteFold { text: qsTr("Show quoted text"); onClicked: … }
IconButton {
    id: control

    size: "sm"
    onCard: true
    icon.name: "more"
    text: qsTr("Show quoted text")

    // A pill with a fill at rest: it stands for text, not for a toolbar action.
    background: Rectangle {
        implicitWidth: 32
        implicitHeight: 18
        radius: Theme.radiusXs
        color: !control.enabled ? "transparent" : control.showActive || control.showHover ? control.pressedFill : control.hoverFill
        StateFade on color { instant: () => control.showHover || control.showActive }

        FocusRing {
            visible: control.visualFocus || control.forceState === "focus"
            radius: parent.radius
        }
    }
}
