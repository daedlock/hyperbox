import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The note under the access table after a change of many boxes (.ag-note): "Delete is now on
// for 2 more accounts" and Undo, for 10 s or until the next change. It sits 20 px under the card
// and sticks 8 px above the page's bottom edge while the card runs below it; a band of the page
// behind it keeps the rows under it from showing as a hard edge. It comes up 8 px over 160 ms
// (ease-enter) `delay` ms after the change, and its text and Undo fade in with it.
//     AgentBulkNote { flickable: page.flickable; onUndoClicked: … }  bulk.show(text, 260)
Item {
    id: root

    property Flickable flickable
    property string text
    property bool shown: false
    readonly property alias undoButton: undoButton

    signal undoClicked()

    function show(text, delay) {
        root.text = text
        shown = true
        rise.delay = delay
        rise.restart()
        life.restart()
    }
    function hide() {
        life.stop()
        shown = false
    }

    // The undo lasts this long (the design's 10 s).
    Timer {
        id: life
        interval: 10000
        onTriggered: root.shown = false
    }

    implicitHeight: shown ? 20 + card.implicitHeight : 0
    visible: shown
    z: 5

    // How far the card moves up to stay in view: 0 in the flow, negative while pinned.
    readonly property real lift: {
        if (!flickable || !shown) return 0
        // Read for the binding: the page scrolls and lays out again.
        const view = flickable.contentY + flickable.height
        void flickable.contentHeight
        void root.y
        const top = root.mapToItem(flickable.contentItem, 0, 20).y
        return Math.min(0, view - 8 - (top + card.implicitHeight))
    }

    // The band of the page: clear 20 px above the card, the page ground from 12 px down, to 8 px
    // under it.
    Rectangle {
        anchors { left: card.left; right: card.right; top: card.top; bottom: card.bottom; topMargin: -20; bottomMargin: -8 }
        opacity: card.opacity
        gradient: Gradient {
            GradientStop { position: 0; color: Qt.rgba(Theme.pageGround.r, Theme.pageGround.g, Theme.pageGround.b, 0) }
            GradientStop { position: 12 / (20 + card.height + 8); color: Theme.pageGround }
            GradientStop { position: 1; color: Theme.pageGround }
        }
    }

    Rectangle {
        id: card
        objectName: "agentBulkNote"
        x: 0
        y: 20 + root.lift + rise.offset
        width: root.width
        implicitHeight: Math.max(48, row.implicitHeight + 16)
        height: implicitHeight
        radius: Theme.radiusLg
        color: Theme.surfaceRaised
        border.width: 1
        border.color: Theme.lineStrong
        Accessible.role: Accessible.StaticText
        Accessible.name: root.text

        RowLayout {
            id: row
            anchors { fill: parent; leftMargin: 16; rightMargin: 8; topMargin: 8; bottomMargin: 8 }
            spacing: 8
            opacity: rise.content
            Label {
                Layout.fillWidth: true
                style: Theme.text.row
                color: Theme.fg
                wrapMode: Text.WordWrap
                text: root.text
            }
            Button {
                id: undoButton
                objectName: "agentBulkUndo"
                variant: "ghost"
                size: "sm"
                text: qsTr("Undo")
                onClicked: {
                    root.hide()
                    root.undoClicked()
                }
            }
        }
    }

    // The entry: the card is opaque from its first frame and comes up 8 px; its text and Undo
    // fade in over duration-base.
    QtObject {
        id: rise
        property int delay: 0
        property real offset: 0
        property real content: 1
        function restart() { anim.restart() }
    }
    SequentialAnimation {
        id: anim
        ScriptAction { script: { rise.offset = 8; rise.content = 0; card.opacity = 0 } }
        PauseAnimation { duration: rise.delay * Theme.motionScale }
        ScriptAction { script: card.opacity = 1 }
        ParallelAnimation {
            NumberAnimation { target: rise; property: "offset"; to: 0; duration: 160 * Theme.motionScale; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter }
            NumberAnimation { target: rise; property: "content"; to: 1; duration: Theme.fade(Theme.duration.base); easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter }
        }
    }
}
