import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

T.AbstractButton {
    id: block

    required property var occurrence
    required property var colors
    property string timeLabel
    property bool past
    property bool selected
    // A booking made through a booking link: the `link` mark (booking.md H-5).
    property bool booked: false
    // M11: the grid lets this block move and resize by drag (an Event in a writable calendar).
    property bool movable: false
    // Lifted while it is dragged: the only shadow on the grid (calendar.md M11).
    property bool lifted: false
    // A drag moved the pointer by `delta` (scene pixels) from the press; `resizing` is a drag of
    // the bottom edge. The grid snaps it and moves this block; the model changes on release.
    signal dragMoved(point delta, bool resizing)
    signal dragEnded(point delta, bool resizing)
    signal dragCanceled()
    readonly property bool faded: past && !selected
    // Changed here and on the provider; the block shows the person's version.
    readonly property bool conflicted: !!occurrence.conflict
    // Deleted here and changed on the provider: the provider's copy, struck.
    readonly property bool declined: occurrence.response === "no" || occurrence.cancelled || occurrence.conflict?.kind === "deletedHere"
    readonly property bool outlined: declined || occurrence.response === "unanswered"
    readonly property color ink: declined ? Theme.fgSubtle : faded ? colors.pastInk : colors.ink
    readonly property int lines: Math.max(1, Math.floor((height - 4) / Theme.text.labelSm.lineHeight))
    text: occurrence.title
    hoverEnabled: true
    focusPolicy: Qt.StrongFocus
    // The account shows here, not as a dot on the block: "Team · Fastmail".
    Accessible.name: text + ", " + timeLabel + ", " + [occurrence.calendar, occurrence.account].filter((n, i, all) => n && all.indexOf(n) === i).join(" · ") + responseLabel
                     + (conflicted ? ", " + qsTr("changed in two places") : occurrence.pending ? ", " + qsTr("Waiting to sync") : "")
                     + (booked ? ", " + qsTr("Booking") : "")
    readonly property string responseLabel: {
        if (occurrence.cancelled) return ", " + qsTr("Cancelled")
        switch (occurrence.response) {
        case "no": return ", " + qsTr("Declined")
        case "maybe": return ", " + qsTr("Tentative")
        case "unanswered": return ", " + qsTr("Not answered")
        default: return ""
        }
    }
    leftPadding: 9
    topPadding: 2
    bottomPadding: 2
    rightPadding: occurrence.pending || conflicted || booked ? 17 : 5
    contentItem: Label {
        id: titleText
        text: block.text
        style: Theme.text.labelSm
        font.strikeout: block.declined
        maximumLineCount: block.occurrence.allDay ? 1 : block.lines
        wrapMode: Text.WordWrap
        // The grid makes a block before it gives it a size: a text laid out at width 0 kept that
        // layout (one long line past the block). The change of `elide` lays it out again.
        elide: block.availableWidth > 0 ? Text.ElideRight : Text.ElideNone
        color: block.ink

        Loader {
            y: titleText.lineCount * titleText.lineHeight
            width: titleText.width
            active: !block.occurrence.allDay && titleText.lineCount < block.lines
            sourceComponent: Label {
                width: titleText.width
                readonly property bool showPlace: titleText.lineCount + 1 < block.lines && block.occurrence.location !== ""
                text: block.timeLabel + (showPlace ? "\n" + block.occurrence.location : "")
                style: Theme.text.axis
                maximumLineCount: showPlace ? 2 : 1
                elide: Text.ElideRight
                color: block.ink
            }
        }
    }
    background: Rectangle {
        radius: Theme.radiusXs
        color: block.outlined ? Theme.pageGround : block.down || block.hovered ? block.colors.hover
               : block.faded ? block.colors.past : block.colors.fill
        // M8: the hover and pressed fill is instant in and fades out.
        StateFade on color { instant: () => block.down || block.hovered }
        border.width: block.outlined ? 1 : 0
        border.color: block.declined ? Theme.lineStrong : block.colors.bar

        Loader {
            z: -1
            anchors.fill: parent
            active: block.lifted
            sourceComponent: Surface { level: Theme.shadow.popover; radius: Theme.radiusXs; color: "transparent" }
        }
        Loader {
            anchors { fill: parent; margins: 2 }
            active: block.occurrence.response === "maybe" && !block.declined
            sourceComponent: Image {
                fillMode: Image.Tile
                readonly property color stripe: block.faded ? block.colors.fill : block.colors.hover
                source: "data:image/svg+xml," + encodeURIComponent(
                    '<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12"><path d="M-3 3l6-6m-6 18L15-3m-6 18l6-6" stroke="'
                    + stripe.toString() + '" stroke-width="4.25"/></svg>')
            }
        }
        Rectangle {
            visible: !block.outlined
            anchors { left: parent.left; top: parent.top; bottom: parent.bottom; margins: 1 }
            width: 3
            radius: 1
            color: block.colors.bar
            opacity: block.faded ? 0.5 : 1
        }
        Loader {
            readonly property bool linkMark: block.booked && !block.conflicted && !block.occurrence.pending
            active: block.occurrence.pending || block.conflicted || block.booked
            // A booking's link mark (.bk-mark): 12 px, 5 px from the top, 6 px from the right.
            anchors { right: parent.right; top: parent.top; rightMargin: linkMark ? 6 : 4; topMargin: linkMark ? 5 : 4 }
            // A conflict's queued changes are dropped: it never shows the sync mark.
            sourceComponent: Icon {
                objectName: "eventBlockMark"
                name: block.conflicted ? "alert" : block.occurrence.pending ? "cloud-upload" : "link"
                size: parent.linkMark ? 12 : 10
                stroke: block.conflicted ? 2.25 : 1.75
                color: parent.linkMark ? Theme.fg : block.ink
                opacity: parent.linkMark ? 0.8 : 1
            }
        }
        Loader {
            anchors.fill: parent
            active: block.visualFocus || block.selected
            sourceComponent: FocusRing { radius: Theme.radiusXs }
        }
    }

    // Where the pointer took the block, in the block: a drag held at the range's edge follows the
    // pointer, not the block, which snaps to the days.
    readonly property real grabX: moveDrag.centroid.pressPosition.x
    // The block moves by its body; its bottom edge resizes it.
    DragHandler {
        id: moveDrag
        target: null
        enabled: block.movable
        // The grid's Flickable must not take the pointer from a drag that has started.
        grabPermissions: PointerHandler.CanTakeOverFromAnything | PointerHandler.ApprovesCancellation
        cursorShape: active ? Qt.ClosedHandCursor : Qt.ArrowCursor
        property point last
        property bool cancelled: false
        onActiveTranslationChanged: if (active) { last = activeTranslation; block.dragMoved(last, false) }
        onActiveChanged: if (active) cancelled = false; else if (!cancelled) block.dragEnded(last, false)
        onCanceled: { cancelled = true; block.dragCanceled() }
    }
    Item {
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        height: 6
        visible: block.movable && !block.occurrence.allDay
        HoverHandler { cursorShape: Qt.SizeVerCursor }
        DragHandler {
            target: null
            grabPermissions: PointerHandler.CanTakeOverFromAnything | PointerHandler.ApprovesCancellation
            property point last
            property bool cancelled: false
            onActiveTranslationChanged: if (active) { last = Qt.point(0, activeTranslation.y); block.dragMoved(last, true) }
            onActiveChanged: if (active) cancelled = false; else if (!cancelled) block.dragEnded(last, true)
            onCanceled: { cancelled = true; block.dragCanceled() }
        }
    }
}
