import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// A time of day on a drum (.event-wheel, artboards EventTimeStart, EventTimeEnd): every quarter hour
// from `first` to `last` on a cylinder that turns about its x axis. The chosen time sits in the
// band, on the anchor's own line and over its text, so the wheel opens over the time it changes.
//     TimeWheel { anchor: startButton; value: 960; clock: m => …; onTurned: m => …; onRejected: … }
// Rows are `rowHeight` px of arc on a cylinder of radius `drumRadius`, seen from `perspective` px:
// they lean back, shrink and fade as they turn away. The band is a flat lens over the drum: its
// rows are plain text at rest size and weight 500, so the chosen time is as sharp as the form.
// A time off the 15-minute grid (an event made elsewhere at 4:10) is a row in its place.
// `lengthFrom` >= 0: each row also shows the length from that minute ("1 hr 15 min"), for an end.
// The wheel moves the time as it settles on each row (`turned(minute)`), so the host's form and
// the week follow. Enter, Space, Tab, a click on the band or outside keep it (`accepted()`); Esc
// puts the host's old time back (`rejected()`). The focus goes back to the anchor.
//   a wheel notch: one row, eased · a touchpad: follows the fingers, then glides with their speed
//   and stops on a row · a drag: the same with the pointer · a click on another row: turns to it ·
//   Up, Down, Page Up and Page Down (4 rows), Home, End.
// The drum is 9 rows with a 4×4 transform each, set from `position` once per frame while it moves
// (a FrameAnimation): no row is made while it turns. At motion scale 0 it jumps.
T.Popup {
    id: control

    required property Item anchor
    // The time it opens on, in minutes after midnight.
    property int value: 0
    property int first: 0
    property int last: 23 * 60 + 45
    property int lengthFrom: -1
    // A minute's label, as the form shows times.
    property var clock: minute => Format.locale.toString(new Date(2000, 0, 1, 0, minute), Format.locale.timeFormat(Locale.ShortFormat))
    // The accessible name ("Start time").
    property string label

    readonly property int rowHeight: 32
    readonly property real drumRadius: 92
    readonly property real perspective: 440
    // The angle between two rows, in radians.
    readonly property real step: rowHeight / drumRadius
    // Rows each side of the band that may show.
    readonly property int seen: 4

    // The minutes on the drum: the grid, and the time it opened on when that is off the grid (kept
    // while it turns, so the rows do not move under the band).
    property int openedOn: 0
    readonly property var minutes: {
        const out = []
        for (let m = Math.ceil(first / 15) * 15; m <= last; m += 15) out.push(m)
        if (openedOn >= first && openedOn <= last && openedOn % 15 !== 0) out.push(openedOn)
        return out.sort((a, b) => a - b)
    }
    readonly property int count: minutes.length
    // The drum's turn, in rows (0: the first row in the band), and where it goes.
    property real position: 0
    property real target: 0
    readonly property int current: clampIndex(Math.round(position))
    // The row the wheel last reported.
    property int settled: -1
    property bool cancelled: false

    signal turned(int minute)
    signal accepted()
    signal rejected()

    function clampIndex(i) { return Math.max(0, Math.min(count - 1, i)) }
    function labelAt(i) { return i >= 0 && i < count ? clock(minutes[i]) : "" }
    function lengthAt(i) { return lengthFrom >= 0 && i >= 0 && i < count ? Format.eventLength(minutes[i] - lengthFrom) : "" }
    function goTo(i) {
        target = clampIndex(i)
        if (Theme.motionScale === 0) position = target
    }
    function keep() { close() }
    function cancel() { cancelled = true; close() }

    // The band on the anchor's line; the rows' text over the anchor's text; inside the window.
    readonly property int textInset: 16
    function place() {
        if (!anchor || !parent) return
        const at = anchor.mapToItem(parent, anchor.leftPadding ?? 0, anchor.height / 2)
        x = Math.max(Theme.space2, Math.min(parent.width - width - Theme.space2, at.x - textInset))
        y = Math.max(Theme.space2, Math.min(parent.height - height - Theme.space2, at.y - height / 2))
    }

    FontMetrics { id: rowFont; font: Qt.font({ family: Theme.text.control.font.family, pixelSize: Theme.px(13), weight: Font.Medium }) }
    FontMetrics { id: metaFont; font: Theme.text.caption.font }
    readonly property real labelWidth: Math.max(rowFont.advanceWidth(clock(12 * 60 + 45)), rowFont.advanceWidth(clock(22 * 60 + 45)))
    readonly property real metaWidth: lengthFrom < 0 ? 0 : Math.max(metaFont.advanceWidth(lengthAt(0)), metaFont.advanceWidth(lengthAt(count - 1)))

    parent: T.Overlay.overlay
    width: Math.max(lengthFrom >= 0 ? 188 : 136, Math.ceil(2 * textInset + labelWidth + (lengthFrom >= 0 ? 12 + metaWidth : 0)))
    height: 184
    padding: 0
    focus: true
    modal: false
    closePolicy: T.Popup.CloseOnPressOutside

    onAboutToShow: {
        openedOn = value
        const i = Math.max(0, minutes.indexOf(value))
        settled = i
        position = i
        target = i
        cancelled = false
        place()
    }
    onOpened: card.forceActiveFocus(Qt.PopupFocusReason)
    onClosed: {
        if (cancelled) rejected()
        else accepted()
        if (anchor) anchor.forceActiveFocus(Qt.PopupFocusReason)
    }
    onWidthChanged: if (visible) place()

    // Each frame of a glide: a critically damped move to `target`, 90 % of the way in ~140 ms.
    FrameAnimation {
        running: control.visible && !card.byHand && control.position !== control.target
        onTriggered: {
            const left = control.position - control.target
            control.position = Math.abs(left) < 0.002 ? control.target : control.target + left * Math.exp(-frameTime * 1000 / 60)
        }
    }
    // The time follows the drum: under a hand at once, in a glide within a quarter row of a row.
    // (`current` may not have read the new position yet: a change handler can run first.)
    onPositionChanged: {
        const near = clampIndex(Math.round(position))
        if (visible && near !== settled && (card.byHand || Math.abs(position - near) < 0.25)) {
            settled = near
            turned(minutes[near])
        }
    }

    // A row: the time, and the length at the right.
    component WheelRow: Item {
        id: wheelRow
        property alias text: time.text
        property alias meta: length.text
        property alias color: time.color
        property alias metaColor: length.color
        property int weight: Font.Normal
        property int renderType: Text.NativeRendering
        Text {
            id: time
            anchors.left: parent.left
            anchors.leftMargin: control.textInset
            anchors.verticalCenter: parent.verticalCenter
            font.family: Theme.text.control.font.family
            font.pixelSize: Theme.px(13)
            font.weight: wheelRow.weight
            font.features: { "tnum": 1 }
            renderType: wheelRow.renderType
        }
        Text {
            id: length
            anchors.right: parent.right
            anchors.rightMargin: control.textInset
            anchors.verticalCenter: parent.verticalCenter
            font: Theme.text.caption.font
            renderType: wheelRow.renderType
            visible: text !== ""
        }
    }

    contentItem: Item {
        id: card
        // Fingers or the pointer move the drum now.
        readonly property bool byHand: drag.active || lift.running
        transform: Scale { id: opening; origin.y: card.height / 2 }

        Surface {
            anchors.fill: parent
            level: Theme.shadow.popover
            radius: Theme.radiusLg
            color: Theme.surfaceRaised
        }
        Accessible.role: Accessible.SpinBox
        Accessible.name: control.label
        Accessible.description: control.labelAt(control.current) + (control.lengthFrom >= 0 ? ", " + control.lengthAt(control.current) : "")

        Keys.onPressed: event => {
            const i = Math.round(control.target)
            const moves = { [Qt.Key_Down]: i + 1, [Qt.Key_Up]: i - 1, [Qt.Key_PageDown]: i + 4, [Qt.Key_PageUp]: i - 4,
                            [Qt.Key_Home]: 0, [Qt.Key_End]: control.count - 1 }
            if (event.key in moves) control.goTo(moves[event.key])
            else if (event.key === Qt.Key_Escape) control.cancel()
            else if ([Qt.Key_Return, Qt.Key_Enter, Qt.Key_Space, Qt.Key_Tab, Qt.Key_Backtab].includes(event.key)) control.keep()
            else return
            event.accepted = true
        }

        // The drum: 9 rows, each turned to its place by one 4×4 transform (perspective included).
        Item {
            id: drum
            anchors.fill: parent
            clip: true
            readonly property real cx: width / 2
            readonly property real cy: height / 2
            Repeater {
                model: 2 * control.seen + 1
                delegate: Item {
                    id: row
                    required property int index
                    readonly property int at: Math.round(control.position) - control.seen + index
                    readonly property real offset: at - control.position
                    readonly property real angle: -offset * control.step
                    readonly property real cosine: Math.cos(angle)
                    readonly property real sine: Math.sin(angle)
                    // The row's middle on screen, from the drum's middle.
                    readonly property real depth: 1 - control.drumRadius * (cosine - 1) / control.perspective
                    readonly property real lift: -control.drumRadius * sine / depth
                    visible: at >= 0 && at < control.count && Math.abs(angle) < 1.53 && opacity > 0.01
                    width: drum.width
                    height: control.rowHeight
                    // Each row draws flat into its own texture with native text, and the texture
                    // turns: text drawn under the perspective breaks up (native) or thickens
                    // (distance fields). The texture draws again only when its label changes.
                    layer.enabled: true
                    layer.smooth: true
                    layer.mipmap: true
                    // Rows fade as they turn away, and again near the drum's edges (.event-wheel__drum's mask).
                    opacity: Math.max(0, cosine * cosine * 1.1 - 0.1) * (1 - smooth(Math.abs(lift), 44, 92))
                    function smooth(v, a, b) { const t = Math.max(0, Math.min(1, (v - a) / (b - a))); return t * t * (3 - 2 * t) }
                    // translateZ(-R) rotateX(angle) translateZ(R), then the perspective, about the drum's middle.
                    transform: Matrix4x4 {
                        readonly property real p: control.perspective
                        readonly property real r: control.drumRadius
                        readonly property real w0: 1 + (row.height / 2) * row.sine / p - r * (row.cosine - 1) / p
                        matrix: Qt.matrix4x4(
                            1, -drum.cx * row.sine / p, 0, -row.width / 2 + drum.cx * w0,
                            0, row.cosine - drum.cy * row.sine / p, 0, -(row.height / 2) * row.cosine - r * row.sine + drum.cy * w0,
                            0, 0, 0, 0,
                            0, -row.sine / p, 0, w0)
                    }
                    WheelRow {
                        anchors.fill: parent
                        text: control.labelAt(row.at)
                        meta: control.lengthAt(row.at)
                        color: Theme.fgMuted
                        metaColor: Theme.fgSubtle
                    }
                }
            }
        }

        // The band: the chosen row, flat, over the drum; its rows slide by as the drum turns.
        Rectangle {
            id: band
            x: 6
            width: parent.width - 12
            height: control.rowHeight
            y: (parent.height - height) / 2
            radius: Theme.radiusMd
            color: Theme.surfaceRaisedSelected
            clip: true
            Repeater {
                model: 3
                delegate: WheelRow {
                    required property int index
                    readonly property int at: Math.round(control.position) - 1 + index
                    x: -band.x
                    width: drum.width
                    height: control.rowHeight
                    y: (at - control.position) * control.rowHeight
                    visible: at >= 0 && at < control.count
                    text: control.labelAt(at)
                    meta: control.lengthAt(at)
                    weight: Font.Medium
                    color: Theme.fg
                    metaColor: Theme.fgMuted
                }
            }
            // A drum's hairlines above and below the band.
            Rectangle { width: parent.width; height: 1; color: Theme.line }
            Rectangle { y: parent.height - 1; width: parent.width; height: 1; color: Theme.line; opacity: 0.7 }
        }

        // Wheel and touchpad. A notch is one row (a fine wheel adds up to one); fingers move the
        // drum with them and glide on with their speed when they lift or pause.
        WheelSource { id: wheelSource; anchors.fill: parent }
        property real notches: 0
        property real fingerSpeed: 0
        property real fingerAt: 0
        WheelHandler {
            target: null
            acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
            onWheel: event => {
                if (!wheelSource.fingers) {
                    card.notches += -event.angleDelta.y / 120
                    const whole = card.notches > 0 ? Math.floor(card.notches) : Math.ceil(card.notches)
                    if (whole !== 0) {
                        card.notches -= whole
                        control.goTo(Math.round(control.target) + whole)
                    }
                    return
                }
                if (event.phase === Qt.ScrollEnd) { card.release(); return }
                const rows = -event.pixelDelta.y / control.rowHeight
                const now = Date.now(), dt = Math.max(1, now - card.fingerAt)
                card.fingerSpeed = dt > 100 ? 0 : 0.7 * card.fingerSpeed + 0.3 * rows / dt
                card.fingerAt = now
                control.target = Math.max(-0.4, Math.min(control.count - 0.6, control.target + rows))
                control.position = control.target
                lift.restart()
            }
        }
        // A touchpad with no scroll phases sends no end: a pause ends the swipe.
        Timer { id: lift; interval: 90; onTriggered: card.release() }
        function release() {
            lift.stop()
            const speed = Date.now() - fingerAt > 60 ? 0 : fingerSpeed
            control.goTo(Math.round(control.target + speed * 180))
            fingerSpeed = 0
        }

        // A drag turns the drum with the pointer and glides on with its speed.
        property real dragFrom: 0
        DragHandler {
            id: drag
            target: null
            xAxis.enabled: false
            onActiveChanged: {
                if (active) {
                    card.dragFrom = control.position
                    return
                }
                control.goTo(Math.round(control.position - centroid.velocity.y / control.rowHeight * 0.18))
            }
            onTranslationChanged: if (active) {
                control.position = Math.max(-0.4, Math.min(control.count - 0.6, card.dragFrom - translation.y / control.rowHeight))
                control.target = control.position
            }
        }
        // A click on the band keeps the time; on another row the drum turns to it.
        TapHandler {
            onTapped: point => {
                const off = Math.asin(Math.max(-1, Math.min(1, (point.position.y - card.height / 2) / control.drumRadius)))
                const i = control.clampIndex(Math.round(control.position + off / control.step))
                if (i === control.current) control.keep()
                else control.goTo(i)
            }
        }
    }

    // .event-wheel: it fades in and opens from its middle line.
    enter: Transition {
        ParallelAnimation {
            OpacityAnimator {
                target: card
                from: 0; to: 1
                duration: Theme.fade(Theme.duration.base)
                easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
            }
            NumberAnimation {
                target: opening; property: "yScale"
                from: Theme.motionScale > 0 ? 0.86 : 1; to: 1
                duration: Theme.duration.base * Theme.motionScale
                easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
            }
        }
    }
    exit: Transition { PopOut { target: card } }
}
