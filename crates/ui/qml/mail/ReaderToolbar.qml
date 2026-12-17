import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The toolbar above an open thread: Archive · Move · Star · Delete, and More at the far end.
// `back` adds a Back button first (narrow windows). The first icon lines up with the subject.
// `place` names where the thread is: outside the Inbox, Archive reads "Move to Inbox" (E still
// sends `archiveClicked()`, which the screen runs as a move to the Inbox); in Trash, Delete reads
// "Delete forever" (the screen asks first).
T.ToolBar {
    id: root

    property bool back: false
    property bool readerControls: false
    property bool maximized: false
    readonly property alias moreButton: moreButton
    property bool deleteAvailable: true
    // Other buttons in place of the thread's (the Outbox: Edit draft, Delete draft), with no More.
    property Component actions: null
    readonly property bool threadActions: actions === null
    property bool starred: false
    // inbox | folder | trash
    property string place: "inbox"
    // The thread's subject, shown after the actions while `subjectShown` (the thread header has
    // scrolled under the toolbar; artboard ReadHtmlScrolled). It keeps its words while it fades out.
    property string subject
    property bool subjectShown: false
    readonly property bool outside: place === "folder" || place === "trash"
    // The thread column's side inset (--reader-pad, more in a wide reader). The toolbar starts
    // 8 px before it, so the first button's icon lines up with the subject; More keeps the kit's
    // place against the column's end (24 px at the 40 px pad).
    property int readerPad: 40

    signal backClicked()
    signal archiveClicked()
    signal moveClicked()
    signal starClicked()
    signal deleteClicked()
    signal moreClicked()
    signal maximizeClicked()
    signal closeClicked()

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: 48 // .hb-readerbar: height 48px
    // .hb-readerbar: padding 0 24px 0 calc(var(--reader-pad) - 8px), gap 4px.
    leftPadding: readerPad - 8
    rightPadding: Math.max(24, readerPad - 16)
    topPadding: 0
    bottomPadding: 0
    Accessible.name: qsTr("Thread actions")

    contentItem: RowLayout {
        spacing: 4
        IconButton {
            visible: root.back
            size: "sm"
            icon.name: "chevron-left"
            text: qsTr("Back to list")
            kbd: "Esc"
            onClicked: root.backClicked()
        }
        Loader {
            active: !root.threadActions
            visible: active
            sourceComponent: root.actions
        }
        Button {
            visible: root.threadActions
            variant: "ghost"
            size: "sm"
            icon.name: root.outside ? "inbox" : "archive"
            text: root.outside ? qsTr("Move to Inbox") : qsTr("Archive")
            kbd: "E"
            onClicked: root.archiveClicked()
        }
        Button {
            visible: root.threadActions
            variant: "ghost"
            size: "sm"
            icon.name: "move"
            text: qsTr("Move")
            tooltip: qsTr("Move to folder")
            kbd: "V"
            onClicked: root.moveClicked()
        }
        IconButton {
            visible: root.threadActions
            size: "sm"
            icon.name: root.starred ? "star-fill" : "star"
            text: root.starred ? qsTr("Unstar") : qsTr("Star")
            kbd: "S"
            active: root.starred
            onClicked: root.starClicked()
        }
        IconButton {
            size: "sm"
            visible: root.threadActions && root.deleteAvailable
            icon.name: "trash"
            text: root.place === "trash" ? qsTr("Delete forever") : qsTr("Delete")
            kbd: "#"
            onClicked: root.deleteClicked()
        }
        // .hb-readerbar__sep, .hb-readerbar__subject: a divider, then one line of 13/600. At rest it
        // is the space that keeps More at the far end.
        RowLayout {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.leftMargin: 8
            spacing: 12
            opacity: root.subjectShown && root.subject !== "" ? 1 : 0
            Behavior on opacity {
                NumberAnimation {
                    duration: Theme.fade(Theme.duration.fast)
                    easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard
                }
            }
            Rectangle {
                implicitWidth: 1
                implicitHeight: 16
                color: Theme.line
            }
            Label {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                style: Theme.text.label
                font.weight: 600
                elide: Text.ElideRight
                text: root.subject
                Accessible.ignored: !root.subjectShown
            }
        }
        IconButton {
            objectName: "maximizeReaderButton"
            visible: root.readerControls
            size: "sm"
            icon.name: root.maximized ? "chevron-left" : "external"
            text: root.maximized ? qsTr("Restore split view") : qsTr("Expand reader")
            onClicked: root.maximizeClicked()
        }
        IconButton {
            objectName: "closeReaderButton"
            visible: root.readerControls
            size: "sm"
            icon.name: "x"
            text: qsTr("Close reader")
            onClicked: root.closeClicked()
        }
        IconButton {
            size: "sm"
            id: moreButton
            visible: root.threadActions
            icon.name: "more"
            text: qsTr("More actions")
            onClicked: root.moreClicked()
        }
    }
}
