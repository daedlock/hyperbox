import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The mini month in the calendar sidebar. A new month comes 8 px from its side and fades in while
// the old fades out; its busy dots fade in after it (calendar.md M17). A sideways two-finger swipe
// moves the month with the fingers, with resistance, and a release past the commit asks for the
// next or previous month; a tilt wheel or Shift+wheel notch asks for one month. Up and down stay
// with the sidebar's scroll.
ColumnLayout {
    id: mini

    // The first day of the month that shows.
    required property date month
    required property date today
    required property int firstDay
    // The date that takes keyboard focus.
    property date keyboardDate: today
    // It follows the range on the screen: each day compares a text made once, not two dates.
    readonly property string keyboardKey: keyboardDate.toDateString()
    // True for a date in the range on the screen (the selection band). `day` is the date's day
    // number (UTC days since 1970), made once per page, so a cell does no date arithmetic.
    property var within: (date, day) => false
    // The number of events on a date (`day` as for `within`).
    property var busy: (date, day) => 0
    function dayNumber(value) { return Date.UTC(value.getFullYear(), value.getMonth(), value.getDate()) / 86400000 }
    signal dateClicked(date value)
    // `step` months later (negative: earlier), from a swipe or a wheel notch.
    signal monthStepped(int step)
    signal keyboardMoved(date value)

    function dayAt(start, index) {
        const lead = (start.getDay() - firstDay + 7) % 7
        return new Date(start.getFullYear(), start.getMonth(), index - lead + 1, 12)
    }
    function focusDay(value) {
        const offset = (front.month.getDay() - firstDay + 7) % 7
        front.days.itemAt(offset + value.getDate() - 1)?.forceActiveFocus(Qt.TabFocusReason)
    }
    property Item front: first
    Component.onCompleted: {
        first.month = month
        prepareSoon.restart()
    }
    // The months before and after the one on the screen are built while the mini month rests, so
    // a month step (M17) shows a page that is built already: building 42 days costs about 2 ms.
    function monthFrom(step) { return new Date(front.month.getFullYear(), front.month.getMonth() + step, 1, 12) }
    function prepare() {
        if (incoming.running || outgoing.running) return
        const all = [first, second, third]
        const wanted = [monthFrom(-1), monthFrom(1)]
        const held = wanted.map(m => all.find(p => p !== front && p.month.getTime() === m.getTime()) ?? null)
        const missing = wanted.findIndex((m, i) => held[i] === null)
        if (missing < 0) return
        const spare = all.find(p => p !== front && !p.visible && !held.includes(p))
        if (!spare) return
        spare.month = wanted[missing]
        // One page per turn: the work never becomes one long frame.
        prepareSoon.restart()
    }
    Timer { id: prepareSoon; interval: 0; onTriggered: mini.prepare() }
    onMonthChanged: {
        const from = front
        if (from.month.getTime() === month.getTime()) return
        const all = [first, second, third]
        const to = all.find(p => p !== from && p.month.getTime() === month.getTime())
            ?? all.find(p => p !== from && !p.visible) ?? (from === first ? second : first)
        const side = month > from.month ? 1 : -1
        if (to.month.getTime() !== month.getTime()) to.month = month
        front = to
        outgoing.stop(); incoming.stop()
        outgoing.target = from
        incoming.target = to
        to.z = 1; from.z = 0
        to.x = 0
        to.visible = true
        // The page on the screen comes first in the item tree, so a search finds it first.
        for (const page of all) {
            if (page === to) continue
            page.parent = null
            page.parent = pages
        }
        enterX.target = to
        enterX.from = 8 * side * Math.min(1, Theme.motionScale)
        dots.target = to.dots
        outgoing.start(); incoming.start()
    }
    spacing: 0

    GridLayout {
        Layout.fillWidth: true
        columns: 7; columnSpacing: 0; rowSpacing: 0
        Repeater {
            model: 7
            Label {
                required property int index
                Layout.fillWidth: true; Layout.preferredWidth: 1
                Layout.preferredHeight: 27
                horizontalAlignment: Text.AlignHCenter; verticalAlignment: Text.AlignVCenter
                text: Format.locale.dayName((index + mini.firstDay) % 7, Locale.NarrowFormat)
                style: Theme.text.micro; color: Theme.fgMuted
            }
        }
    }
    Item {
        id: pages
        Layout.fillWidth: true
        implicitHeight: first.implicitHeight
        Gestures.swipe: Qt.Horizontal
        Gestures.onSwipeBegan: (dx, dy) => { settle.stop(); mini.front.x = GestureMotion.rubberBand(dx, width) }
        Gestures.onSwipeMoved: (dx, dy) => { mini.front.x = GestureMotion.rubberBand(dx, width); swiped = dx }
        Gestures.onSwipeEnded: (vx, vy) => {
            const side = Math.sign(swiped)
            const commit = side && GestureMotion.commits(Math.abs(swiped) / width, vx * side)
            swiped = 0
            if (commit) {
                mini.monthStepped(-side)
                return
            }
            settle.target = mini.front
            settle.from = mini.front.x
            settle.duration = Math.max(1, GestureMotion.settleDuration(settle.from, vx))
            settle.start()
        }
        Gestures.onWheelStepped: steps => mini.monthStepped(-steps)
        property real swiped: 0
        Days { id: first }
        Days { id: second; visible: false }
        Days { id: third; visible: false }
    }

    component Days: Item {
        id: page
        property date month
        readonly property real firstNumber: mini.dayNumber(mini.dayAt(month, 0))
        readonly property alias days: buttons
        readonly property alias dots: dotLayer
        width: pages.width
        implicitHeight: grid.implicitHeight
        GridLayout {
            id: grid
            width: parent.width
            columns: 7; columnSpacing: 0; rowSpacing: 0
            Repeater {
                id: buttons
                model: 42
                T.AbstractButton {
                    id: dateButton
                    required property int index
                    readonly property date dateValue: mini.dayAt(page.month, index)
                    readonly property bool currentMonth: dateValue.getMonth() === page.month.getMonth()
                    readonly property string dayKey: dateValue.toDateString()
                    readonly property bool current: dayKey === mini.today.toDateString()
                    readonly property real day: page.firstNumber + index
                    // The band and the busy dots follow the range on the screen: only the page on the
                    // screen keeps them, so a page made ahead does not work on each landing. It
                    // reads them once when it comes to the front.
                    readonly property bool within: page === mini.front && mini.within(dateValue, day)
                    readonly property int count: page === mini.front ? mini.busy(dateValue, day) : 0
                    Accessible.selected: within
                    Layout.fillWidth: true; Layout.preferredWidth: 1; Layout.preferredHeight: 27
                    padding: 0; hoverEnabled: true
                    Accessible.name: Format.locale.toString(dateValue, Locale.LongFormat)
                    focusPolicy: page === mini.front && dayKey === mini.keyboardKey ? Qt.StrongFocus : Qt.ClickFocus
                    function moveFocus(days) {
                        mini.keyboardMoved(new Date(dateValue.getFullYear(), dateValue.getMonth(), dateValue.getDate() + days, 12))
                    }
                    Keys.onLeftPressed: moveFocus(-1)
                    Keys.onRightPressed: moveFocus(1)
                    Keys.onUpPressed: moveFocus(-7)
                    Keys.onDownPressed: moveFocus(7)
                    onClicked: mini.dateClicked(dateValue)
                    contentItem: Item {
                        Rectangle {
                            anchors.fill: parent
                            radius: dateButton.index % 7 === 0 || dateButton.index % 7 === 6 ? Theme.radiusXs : 0
                            color: dateButton.hovered ? Theme.navHover : dateButton.within ? Theme.navSelected : "transparent"
                        }
                        Rectangle {
                            visible: dateButton.current
                            anchors.centerIn: parent; width: 20; height: 20; radius: 10
                            color: Theme.calToday
                        }
                        Label {
                            anchors.centerIn: parent; style: Theme.text.caption
                            text: dateButton.dateValue.getDate()
                            color: dateButton.current ? Theme.calOnToday : dateButton.currentMonth ? Theme.fg : Theme.fgSubtle
                        }
                        FocusRing { visible: dateButton.visualFocus; radius: Theme.radiusXs }
                    }
                }
            }
        }
        // The busy dots, one layer, so they fade in as one after the month (M17).
        GridLayout {
            id: dotLayer
            width: parent.width
            columns: 7; columnSpacing: 0; rowSpacing: 0
            Repeater {
                model: 42
                Item {
                    required property int index
                    readonly property int count: page === mini.front ? mini.busy(null, page.firstNumber + index) : 0
                    Layout.fillWidth: true; Layout.preferredWidth: 1; Layout.preferredHeight: 27
                    // Up to three dots, made once: a new count shows or hides them. A count as the
                    // Repeater's model made them again each time the range moved (every landing).
                    readonly property int dots: Math.min(3, Math.ceil(count / 3))
                    Row {
                        anchors { horizontalCenter: parent.horizontalCenter; bottom: parent.bottom; bottomMargin: 1 }
                        spacing: 1
                        Repeater {
                            model: 3
                            Rectangle {
                                required property int index
                                visible: index < parent.parent.dots
                                width: 2; height: 2; radius: 1; color: Theme.fgSubtle
                            }
                        }
                    }
                }
            }
        }
    }

    ParallelAnimation {
        id: incoming
        property Item target
        onFinished: prepareSoon.restart()
        OpacityAnimator {
            target: incoming.target; from: 0; to: 1
            duration: Theme.fade(Theme.duration.base)
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
        }
        XAnimator {
            id: enterX
            to: 0
            duration: Theme.duration.base * Theme.motionScale
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
        }
        SequentialAnimation {
            PropertyAction { target: dots.target; property: "opacity"; value: 0 }
            PauseAnimation { duration: Theme.duration.base / 2 * Theme.motionScale }
            OpacityAnimator {
                id: dots
                from: 0; to: 1
                duration: Theme.fade(Theme.duration.base)
                easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
            }
        }
    }
    OpacityAnimator {
        id: outgoing
        from: 1; to: 0
        duration: Theme.fade(Theme.duration.exit)
        easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit
        onFinished: {
            if (target) { target.visible = false; target.x = 0 }
            prepareSoon.restart()
        }
    }
    // A swipe that did not commit: the month returns from where the fingers left it.
    XAnimator {
        id: settle
        to: 0
        easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
    }
}
