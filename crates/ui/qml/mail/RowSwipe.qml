import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// Swipe actions for the rows of a thread list (Hyperbox UI RowSwipe README). A two-finger swipe
// moves one row aside and shows its actions under it: to the left Delete and Archive (a full swipe
// archives), to the right Mark read or Mark unread (a full swipe toggles it). The list wires its
// Gestures to begin(), move() and end(); the owner runs what `actionRequested` names.
// The row's background and content move, not the row: a vertical ListView sets its rows' x at each
// layout. They move by Animators on the render thread; this layer is made with the list and hidden
// until a row moves, so nothing is made during a swipe and the list does no layout.
Item {
    id: swipe
    objectName: "rowSwipe"

    required property ListView view
    // A row is aside: its actions show (open), or a release settles it.
    readonly property bool busy: row !== null
    // The actions take clicks: the fingers lifted and the row rests aside.
    readonly property bool open: row !== null && !active && !anim.running && action === ""
    // "archive", "delete" or "read" on the row's thread.
    signal actionRequested(Item row, string action)

    property Item row: null
    // How far the row is aside, in px: negative to the left. Set at once while the fingers move,
    // and to the destination when a settle starts (the Animators move the row in between).
    property real offset: 0
    property bool active: false
    // -1: the trailing actions (a swipe to the left); 1: the leading action.
    property int side: 0
    // The revealed width the layer lays out for: the fingers' while they move; while the row
    // settles, the larger of the release and the destination, so no cell changes size under it.
    property real revealed: 0
    // A release here commits the full-swipe action.
    property bool past: false
    // The action that runs when the row lands.
    property string action: ""
    property real base: 0
    // Where the row's background and content rest.
    property real backgroundX: 0
    property real contentX: 0
    readonly property real actionWidth: Theme.rowActionWidth
    readonly property real fullWidth: view.width

    // What an action draws under the row: input goes to the buttons above the rows (`hits`).
    component Cell: Rectangle {
        property real leftRadius: 0
        property real rightRadius: 0
        topLeftRadius: leftRadius
        bottomLeftRadius: leftRadius
        topRightRadius: rightRadius
        bottomRightRadius: rightRadius
    }
    // A click target over an open action: the row lies over the drawn cells and would take the
    // click. A control takes no wheel, so the list still scrolls over it.
    component Hit: T.AbstractButton {
        anchors { top: parent.top; bottom: parent.bottom }
        Accessible.name: text
    }
    component Grow: Behavior {
        ScaleAnimator {
            duration: Theme.duration.fast * Theme.motionScale
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.easing.standard
        }
    }

    // Under the row's background: the pill the row draws.
    parent: view.contentItem
    z: -1
    visible: row !== null
    x: row ? backgroundX : 0
    y: row ? row.y + row.background.y : 0
    width: row ? row.background.width : 0
    height: row ? row.background.height : 0

    // The row under `pos` (in the view), or null: only thread rows swipe.
    function rowAt(pos) {
        const i = view.indexAt(view.contentX + pos.x, view.contentY + pos.y)
        const item = i >= 0 ? view.itemAtIndex(i) : null
        return item && item.model && item.model.threadId !== undefined ? item : null
    }
    function canStart(pos) { return action === "" && rowAt(pos) !== null }
    // The offset on the screen: an Animator writes back only at its end.
    function onScreen() {
        return anim.running
            ? Motion.value(moveBackground.from, moveBackground.to, Theme.easing.enter, anim.startedAt, anim.duration) - backgroundX
            : offset
    }
    function place(x) {
        offset = x
        row.background.x = backgroundX + x
        row.contentItem.x = contentX + x
    }
    function begin(dx) {
        const next = rowAt(view.Gestures.startPosition)
        if (!next) return
        if (row && row !== next) closeOther()
        if (row === next) {
            base = onScreen()
            anim.stop()
        } else {
            row = next
            backgroundX = row.background.x
            contentX = row.contentItem.x
            row.lifted = true
            base = 0
        }
        stay.stop()
        action = ""
        active = true
        move(dx)
    }
    function move(dx) {
        if (!active) return
        const x = Math.max(-fullWidth, Math.min(fullWidth, base + dx))
        place(x)
        if (x !== 0) side = x < 0 ? -1 : 1
        revealed = Math.abs(x)
        past = GestureMotion.commits(revealed / fullWidth, 0)
    }
    // A flick opens or closes the actions; only distance commits, so a fast short swipe never
    // archives.
    function end(vx) {
        if (!active) return
        active = false
        const outward = vx * side
        const reveal = side < 0 ? 2 * actionWidth : actionWidth
        if (past) commit(side < 0 ? "archive" : "read", vx)
        else if (outward >= Theme.gesture.flick || (Math.abs(offset) >= reveal / 2 && outward > -Theme.gesture.flick))
            settle(side * reveal, vx, "")
        else
            settle(0, vx, "")
    }
    // Archive and Delete slide the row out, then the row leaves the list; Mark read springs back.
    function commit(name, vx) {
        settle(name === "read" ? 0 : -fullWidth, vx, name)
    }
    function close() {
        if (row && !active && action === "") settle(0, 0, "")
    }
    function settle(to, velocity, name) {
        action = name
        const from = onScreen()
        anim.stop()
        revealed = Math.max(revealed, Math.abs(to))
        const ms = GestureMotion.settleDuration(to - from, velocity)
        if (ms <= 0 || to === from) {
            place(to)
            landed()
            return
        }
        moveBackground.target = row.background
        moveBackground.from = backgroundX + from
        moveBackground.to = backgroundX + to
        moveContent.target = row.contentItem
        moveContent.from = contentX + from
        moveContent.to = contentX + to
        anim.duration = ms
        anim.startedAt = Date.now()
        offset = to
        anim.start()
    }
    function landed() {
        const name = action
        const target = row
        if (name !== "") {
            actionRequested(target, name)
            // Archive or Delete takes the row out of the model; one that stays (the action could
            // not run) comes back.
            if (name !== "read") stay.restart()
            else release()
        } else if (offset === 0) {
            release()
        }
    }
    // The row went back to the pool, or came to rest closed.
    function release() {
        anim.stop()
        stay.stop()
        if (row) {
            place(0)
            row.lifted = false
        }
        row = null
        action = ""
        past = false
        revealed = 0
        side = 0
        offset = 0
    }
    // Another row starts a swipe: this one goes back on its own.
    function closeOther() {
        const other = row
        const from = onScreen()
        anim.stop()
        stay.stop()
        closing.stop()
        const ms = GestureMotion.settleDuration(-from, 0)
        if (ms > 0 && from !== 0) {
            closeBackground.target = other.background
            closeBackground.from = backgroundX + from
            closeBackground.to = backgroundX
            closeContent.target = other.contentItem
            closeContent.from = contentX + from
            closeContent.to = contentX
            closing.duration = ms
            closing.other = other
            closing.start()
        } else {
            place(0)
            other.lifted = false
        }
        row = null
        action = ""
        past = false
        offset = 0
    }

    ParallelAnimation {
        id: anim
        property real startedAt: 0
        property int duration: 0
        onFinished: swipe.landed()
        XAnimator { id: moveBackground; duration: anim.duration; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter }
        XAnimator { id: moveContent; duration: anim.duration; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter }
    }
    ParallelAnimation {
        id: closing
        property int duration: 0
        property Item other: null
        onFinished: if (other) other.lifted = false
        XAnimator { id: closeBackground; duration: closing.duration; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter }
        XAnimator { id: closeContent; duration: closing.duration; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter }
    }
    // An action answers after the thread's menu data comes (ReaderActions); a row still here when a
    // wait would show a spinner did not leave.
    Timer {
        id: stay
        interval: Theme.timing.delaySpinner
        onTriggered: if (swipe.row) {
            swipe.action = ""
            swipe.settle(0, 0, "")
        }
    }
    function cellWidth() { return Math.max(actionWidth, revealed / 2) }

    // A swipe to the left: Archive fills the revealed width; Delete covers its inner half until a
    // release would archive.
    Cell {
        visible: swipe.side < 0
        anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
        width: swipe.revealed
        color: Theme.accentSoft
        rightRadius: Theme.radiusMd
        Item {
            anchors { right: parent.right; top: parent.top; bottom: parent.bottom }
            width: swipe.actionWidth
            Icon {
                anchors.centerIn: parent
                name: "archive"
                color: Theme.accentOnSoft
                scale: swipe.past ? Theme.gesture.thresholdScale : 1
                Grow on scale {}
            }
        }
    }
    Cell {
        visible: swipe.side < 0
        anchors { right: parent.right; rightMargin: swipe.cellWidth(); top: parent.top; bottom: parent.bottom }
        width: swipe.cellWidth()
        color: Theme.dangerSoft
        opacity: swipe.past ? 0 : 1
        Behavior on opacity {
            OpacityAnimator {
                duration: Theme.duration.fast * Theme.motionScale
                easing.type: Easing.BezierSpline
                easing.bezierCurve: Theme.easing.standard
            }
        }
        Item {
            anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
            width: swipe.actionWidth
            Icon { anchors.centerIn: parent; name: "trash"; color: Theme.dangerOnSoft }
        }
    }
    // A swipe to the right: Mark read, or Mark unread.
    Cell {
        id: readCell
        visible: swipe.side > 0
        anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
        width: swipe.revealed
        color: Theme.surfaceSelected
        leftRadius: Theme.radiusMd
        readonly property bool unread: swipe.row?.unread ?? false
        Item {
            anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
            width: swipe.actionWidth
            Icon {
                anchors.centerIn: parent
                name: readCell.unread ? "mark-read" : "mark-unread"
                color: Theme.fg
                scale: swipe.past ? Theme.gesture.thresholdScale : 1
                Grow on scale {}
            }
        }
    }

    Item {
        id: hits
        parent: swipe.view.contentItem
        // Over the rows: an item view gives its delegates z 1.
        z: 2
        visible: swipe.open
        x: swipe.x
        y: swipe.y
        width: swipe.width
        height: swipe.height
        Hit {
            visible: swipe.side < 0
            anchors.right: parent.right
            width: swipe.cellWidth()
            text: qsTr("Archive")
            onClicked: swipe.commit("archive", 0)
        }
        Hit {
            visible: swipe.side < 0
            anchors { right: parent.right; rightMargin: swipe.cellWidth() }
            width: swipe.cellWidth()
            text: qsTr("Delete")
            onClicked: swipe.commit("delete", 0)
        }
        Hit {
            visible: swipe.side > 0
            anchors.left: parent.left
            width: swipe.revealed
            text: readCell.unread ? qsTr("Mark read") : qsTr("Mark unread")
            onClicked: swipe.commit("read", 0)
        }
    }

    // A vertical scroll closes the open actions.
    Connections {
        target: swipe.view
        function onContentYChanged() { if (swipe.open) swipe.close() }
    }
}
