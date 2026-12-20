import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// Replaces the reader toolbar while threads are checked: the count, the bulk actions with their
// keys in tooltips, and Clear selection. SelectionBar { count: 3 }
// `compact` (a narrow reader) shows the actions as icon buttons. `place`: outside the Inbox,
// Archive reads "Move to Inbox"; in Trash, Delete reads "Delete forever" (the screen asks first).
// `moveBlocked` disables Move with that reason in its tooltip; `showMoveReason()` (the V key)
// shows it under Move at once, for duration-toast-life.
T.Control {
    id: root

    property int count
    property bool compact: false
    // "Mark as read", or "Mark as unread" when every checked thread is read.
    property string markLabel: qsTr("Mark as read")
    // inbox | folder | trash
    property string place: "inbox"
    readonly property bool outside: place === "folder" || place === "trash"
    // Why Move is disabled ("Pick threads from one account to move them."); empty: enabled.
    property string moveBlocked

    signal archiveClicked()
    signal moveClicked()
    signal markClicked()
    signal deleteClicked()
    signal clearClicked()

    readonly property string deleteLabel: place === "trash" ? qsTr("Delete forever") : qsTr("Delete")
    readonly property var actions: [
        { icon: outside ? "inbox" : "archive", text: outside ? qsTr("Move to Inbox") : qsTr("Archive"),
          label: outside ? qsTr("Move to Inbox") : qsTr("Archive"), kbd: Keymap.hint("mail.archive"), signal: "archiveClicked" },
        { icon: "move", text: qsTr("Move"), label: qsTr("Move to folder"), kbd: Keymap.hint("mail.move"), signal: "moveClicked", blocked: moveBlocked },
        { icon: markLabel === qsTr("Mark as unread") ? "mark-unread" : "mark-read", text: markLabel, label: markLabel, kbd: Keymap.hint("mail.toggleRead"), signal: "markClicked" },
        { icon: "trash", text: deleteLabel, label: deleteLabel, kbd: Keymap.hint("mail.delete"), signal: "deleteClicked" },
    ]

    // The V key on a blocked Move: its reason at once, for duration-toast-life.
    property bool moveReasonShown: false
    function showMoveReason() {
        if (moveBlocked === "") return
        moveReasonShown = true
        moveReason.restart()
    }
    Timer {
        id: moveReason
        interval: Theme.timing.durationToastLife
        onTriggered: root.moveReasonShown = false
    }

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    // .hb-selbar: height 48px, padding 0 12px 0 16px, gap 4px. Compact: padding 0 8px 0 14px, gap 0.
    leftPadding: compact ? 14 : 16
    rightPadding: compact ? 8 : 12
    topPadding: 0
    bottomPadding: 0
    spacing: compact ? 0 : 4
    Accessible.role: Accessible.ToolBar
    Accessible.name: qsTr("%1 selected").arg(count)

    background: Rectangle {
        implicitHeight: 48
        color: Theme.pageGround
    }

    contentItem: RowLayout {
        spacing: root.spacing

        // .hb-selbar__count: 600 13px/16px, tabular, margin-right 8px.
        Label {
            Layout.rightMargin: 8
            style: Theme.text.label
            font.weight: 600
            font.features: { "tnum": 1 }
            text: qsTr("%1 selected").arg(root.count)
        }

        // The bulk actions: text buttons, or icon buttons with the label in the tooltip (compact).
        Repeater {
            model: root.compact ? [] : root.actions
            delegate: Button {
                required property var modelData
                variant: "ghost"
                size: "sm"
                icon.name: modelData.icon
                text: modelData.text
                kbd: modelData.kbd
                enabled: !modelData.blocked
                tooltip: modelData.blocked ?? (modelData.text !== modelData.label ? modelData.label : "")
                tooltipShown: !!modelData.blocked && root.moveReasonShown
                onClicked: root[modelData.signal]()
            }
        }
        Repeater {
            model: root.compact ? root.actions : []
            delegate: IconButton {
                required property var modelData
                size: "sm"
                icon.name: modelData.icon
                text: modelData.label
                kbd: modelData.kbd
                enabled: !modelData.blocked
                tooltip: modelData.blocked ?? ""
                tooltipShown: !!modelData.blocked && root.moveReasonShown
                onClicked: root[modelData.signal]()
            }
        }

        Item { Layout.fillWidth: true }

        Button {
            variant: "ghost"
            size: "sm"
            // .hb-selbar--compact .hb-btn--sm: padding 0 5px, gap 4px (inside the 1 px border).
            leftPadding: root.compact ? 6 : padX + 1
            rightPadding: root.compact ? 6 : padX + 1
            spacing: root.compact ? 4 : 6
            text: qsTr("Clear selection")
            kbd: "Esc"
            onClicked: root.clearClicked()
        }
    }
}
