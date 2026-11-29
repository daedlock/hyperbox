import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui
import "InvitationStates.js" as Board

// Invitation capture: every state of the invitation card, as the InvitationStates board shows them
// (a message card of the full-window reader width: the card is 784 px).
// hyperbox-capture file://…/InvitationStates.qml out.png 1800 3840 dark
Rectangle {
    id: root
    color: Theme.canvas
    property bool busy: true
    Timer { interval: 600; running: true; onTriggered: root.busy = false }

    GridLayout {
        x: 48
        y: 40
        columns: 2
        columnSpacing: 48
        rowSpacing: 28

        Repeater {
            model: Board.states
            delegate: ColumnLayout {
                required property var modelData
                required property int index
                Layout.preferredWidth: 820
                Layout.alignment: Qt.AlignTop
                spacing: 8
                Label {
                    style: Theme.text.label
                    text: String(index + 1).padStart(2, "0") + "  " + modelData.label + "  · " + modelData.key
                }
                Surface {
                    Layout.fillWidth: true
                    implicitHeight: inv.implicitHeight + 36
                    level: Theme.shadow.card
                    radius: Theme.radiusLg
                    color: Theme.surfaceCard
                    InvitationCard {
                        id: inv
                        x: 18
                        y: 18
                        width: parent.width - 36
                        card: modelData.card
                        forceFocus: modelData.card.focus ?? ""
                    }
                }
            }
        }
    }
}
