import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// One account in Settings › Accounts: avatar with the account dot, name and address, sync health,
// an optional action ("Sign in again") and the account's options menu. A click on the card, or
// Enter or Space with its focus, opens the account's page.
//     AccountRow { tone: 1; name: "Gmail"; address: "…"; status: "synced"; detail: qsTr("Synced just now")
//                  onClicked: page.open(id); onOptionsClicked: menu.popup(optionsButton) }
T.Control {
    id: root

    property int tone: 1
    property string name
    property string address
    // synced | syncing | error
    property string status: "synced"
    property string detail
    // The button before the options, such as "Sign in again"; empty for none.
    property string action

    readonly property alias optionsButton: options

    signal clicked()
    signal actionClicked()
    signal optionsClicked()

    implicitWidth: Math.round(implicitContentWidth + leftPadding + rightPadding)
    implicitHeight: Math.round(implicitContentHeight + topPadding + bottomPadding)
    // .hb-acctrow: padding 12px 14px, gap 12px.
    topPadding: 12
    bottomPadding: 12
    leftPadding: 14
    rightPadding: 14
    Layout.fillWidth: true
    Layout.maximumWidth: 880
    focusPolicy: Qt.TabFocus
    Accessible.role: Accessible.ListItem
    Accessible.name: name + ", " + address + ", " + detail
    Accessible.onPressAction: clicked()
    Keys.onPressed: event => {
        if (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter && event.key !== Qt.Key_Space) return
        event.accepted = true
        clicked()
    }
    TapHandler { onTapped: root.clicked() }

    background: Surface {
        level: Theme.shadow.card
        radius: Theme.radiusLg
        color: Theme.surfaceCard
        FocusRing {
            visible: root.visualFocus
            radius: Theme.radiusLg
        }
    }

    contentItem: RowLayout {
        spacing: 12

        // The avatar with the account dot on its corner, in a 2 px ring of the card.
        Avatar {
            name: root.name
            size: 32
            Rectangle {
                anchors { right: parent.right; bottom: parent.bottom; rightMargin: -3; bottomMargin: -3 }
                width: 14
                height: 14
                radius: 7
                color: Theme.surfaceCard
                AccountMark {
                    anchors.centerIn: parent
                    tone: root.tone
                    dotSize: 10
                }
            }
        }

        ColumnLayout {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            spacing: 0
            // .hb-acctrow__name: 600 13px/18px.
            Label {
                Layout.fillWidth: true
                style: Theme.text.row
                font.weight: 600
                color: Theme.fg
                elide: Text.ElideRight
                text: root.name
            }
            // .hb-acctrow__addr: 400 12px/16px, fg-muted.
            Label {
                Layout.fillWidth: true
                style: Theme.text.caption
                color: Theme.fgMuted
                elide: Text.ElideRight
                text: root.address
            }
        }

        // .hb-acctrow__status: gap 6px, 400 12px/16px, fg-subtle; an error is danger.
        RowLayout {
            spacing: 6
            readonly property color tint: root.status === "error" ? Theme.danger : Theme.fgSubtle
            Spinner {
                visible: root.status === "syncing"
                size: 12
                color: parent.tint
                decorative: true
            }
            Icon {
                visible: root.status !== "syncing"
                name: root.status === "error" ? "alert" : "check"
                size: 14
                color: parent.tint
            }
            Label {
                style: Theme.text.caption
                color: parent.tint
                text: root.detail
            }
        }

        Button {
            visible: root.action !== ""
            size: "sm"
            variant: root.status === "error" ? "primary" : "secondary"
            onCard: true
            text: root.action
            Accessible.name: root.action + " " + root.name
            onClicked: root.actionClicked()
        }

        IconButton {
            id: options
            size: "sm"
            onCard: true
            icon.name: "more"
            text: qsTr("Account options")
            onClicked: root.optionsClicked()
        }
    }
}
