import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// A reply draft after Esc: one 44 px line in the message it answers (artboard ThreadDraft, step
// line): the accent "Draft" badge, "to" and the recipients, the words, when it was saved, Edit and
// Discard. Click, Enter or Edit opens the box again; the trash button discards the draft.
// ReplyDraftLine { to: ["Omar Farouk"]; text: "Thanks, I will…"; saved: "Saved 09:40" }
T.AbstractButton {
    id: root

    // The recipients' names.
    property var to: []
    // reply | replyAll | forward
    property string mode: "reply"
    // When it was saved, such as "Saved 09:40"; empty when not known.
    property string saved
    // Inside a MessageCard: no surface of its own, the card's bottom corners.
    property bool joined: false
    // Draws a state without input, for the gallery: hover.
    property string forceState: ""

    signal discardClicked()

    // The recipients after the badge: "to Omar Farouk"; a forward says so first.
    readonly property string who: {
        const lead = mode === "forward" ? qsTr("Forward") + " " : ""
        if (to.length === 0) return mode === "forward" ? qsTr("Forward") : qsTr("No recipients")
        if (to.length === 1) return lead + qsTr("to %1").arg(to[0])
        if (to.length === 2) return lead + qsTr("to %1 and %2").arg(to[0]).arg(to[1])
        return lead + qsTr("to %1 and %n others", "", to.length - 1).arg(to[0])
    }

    hoverEnabled: true
    implicitWidth: Math.round(implicitContentWidth + leftPadding + rightPadding)
    implicitHeight: 44
    // .td-line: padding 0 8px 0 18px, gap 8px.
    leftPadding: 18
    rightPadding: 8
    focusPolicy: Qt.StrongFocus
    Accessible.role: Accessible.Button
    Accessible.name: qsTr("Open draft %1").arg(mode === "forward" ? qsTr("forward") : qsTr("reply"))
        + (to.length ? " " + qsTr("to %1").arg(to.join(", ")) : "")
    Keys.onReturnPressed: clicked()
    Keys.onEnterPressed: clicked()

    readonly property bool showHover: hovered || forceState === "hover"
    background: Item {
        Surface {
            anchors.fill: parent
            visible: !root.joined
            level: Theme.shadow.card
            radius: Theme.radiusLg
            color: root.showHover ? Theme.surfaceCardHover : Theme.surfaceCard
        }
        Rectangle {
            anchors.fill: parent
            visible: root.joined && root.showHover
            topLeftRadius: 0
            topRightRadius: 0
            bottomLeftRadius: Theme.radiusLg
            bottomRightRadius: Theme.radiusLg
            color: Theme.surfaceCardHover
        }
        FocusRing {
            visible: root.visualFocus
            radius: Theme.radiusLg
        }
    }

    contentItem: RowLayout {
        spacing: 8
        Badge {
            tone: "accent"
            icon: "pencil"
            text: qsTr("Draft")
        }
        // A long name gives way after the draft's words, so the buttons stay in the line.
        Label {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.maximumWidth: Math.ceil(implicitWidth)
            style: Theme.text.row
            font.weight: 500
            color: Theme.fg
            elide: Text.ElideRight
            text: root.who
        }
        Label {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.preferredWidth: 0
            style: Theme.text.row
            color: Theme.fgMuted
            elide: Text.ElideRight
            maximumLineCount: 1
            text: root.text.replace(/\s+/g, " ").trim()
        }
        Label {
            visible: root.saved !== ""
            style: Theme.text.caption
            color: Theme.fgSubtle
            font.features: { "tnum": 1 }
            text: root.saved
        }
        Button {
            objectName: "draftEditButton"
            variant: "ghost"
            size: "sm"
            onCard: true
            icon.name: "pencil"
            text: qsTr("Edit")
            onClicked: root.clicked()
        }
        IconButton {
            objectName: "draftDiscardButton"
            size: "sm"
            onCard: true
            icon.name: "trash"
            text: qsTr("Discard draft")
            onClicked: root.discardClicked()
        }
    }
}
