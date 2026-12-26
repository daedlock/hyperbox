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
    property Item second: null
    property Item third: null
    function ensureNeighbors() {
        if (!second) second = daysComponent.createObject(pages, { visible: false })
        if (!third) third = daysComponent.createObject(pages, { visible: false })
    }
    Component.onCompleted: {
        first.month = month
        if (visible) {
            ensureNeighbors()
            prepareSoon.restart()
        }
    }
    onVisibleChanged: {
        if (visible) {
            ensureNeighbors()
            prepareSoon.restart()
        }
    }
    // The months before and after the one on the screen are built while the mini month rests, so
    // a month step (M17) shows a page that is built already: building 42 days costs about 2 ms.
    // While the calendar page stays hidden at startup, only the current month is built.
    function monthFrom(step) { return new Date(front.month.getFullYear(), front.month.getMonth() + step, 1, 12) }
    function prepare() {
        if (!visible || incoming.running || outgoing.running) return
        ensureNeighbors()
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
        if (!visible) {
            from.month = month
            return
        }
        ensureNeighbors()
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
    }
    Component { id: daysComponent; Days {} }

    component Days: Item {
        id: page
        property date month
        readonly property real firstNumber: mini.dayNumber(mini.dayAt(month, 0))
        readonly property var dates: Array.from({ length: 42 }, (_, i) => mini.dayAt(month, i))
        readonly property alias days: buttons
        readonly property alias dots: dotLayer
        // The band, the busy counts and the keyboard focus follow the range on the screen. Only
        // the page on the screen keeps them, so a page made ahead does no work on a landing. One
        // pass reads them and sets only the days that change: a binding in each of the 42 days
        // read the range, which changes several times in one landing of the month view.
        readonly property bool live: page === mini.front
        property var marks: null
        // Reads what the band and the dots depend on (every day reads the same values), so any
        // change of them asks for one pass after the others of the same change.
        readonly property var inputs: live ? [mini.within(dates[0], firstNumber), mini.busy(dates[0], firstNumber), ({})] : null
        onInputsChanged: if (live) paintSoon.restart()
        Timer { id: paintSoon; interval: 0; onTriggered: page.paint() }
        // A page that comes to the screen shows its marks at once.
        onLiveChanged: paint()
        onDatesChanged: if (live) paint()
        function paint() {
            paintSoon.stop()
            marks = live ? dates.map((d, i) => [mini.within(d, firstNumber + i), mini.busy(d, firstNumber + i)]) : null
            for (let i = 0; i < 42; ++i) mark(i)
        }
        readonly property int focusIndex: live ? mini.dayNumber(mini.keyboardDate) - firstNumber : -1
        onFocusIndexChanged: {
            const before = buttons.itemAt(focused), after = buttons.itemAt(focusIndex)
            if (before) before.focusPolicy = Qt.ClickFocus
            if (after) after.focusPolicy = Qt.StrongFocus
            focused = focusIndex
        }
        property int focused: -1
        function mark(i) {
            const within = marks ? marks[i][0] : false
            const count = marks ? marks[i][1] ?? 0 : 0
            const button = buttons.itemAt(i), dot = dotItems.itemAt(i)
            if (button && button.within !== within) button.within = within
            if (button && button.count !== count) button.count = count
            if (dot && dot.count !== count) dot.count = count
        }
        width: pages.width
        implicitHeight: grid.implicitHeight
        GridLayout {
            id: grid
            width: parent.width
            columns: 7; columnSpacing: 0; rowSpacing: 0
            Repeater {
                id: buttons
                model: 42
                onItemAdded: (i, item) => {
                    page.mark(i)
                    if (i !== page.focusIndex) return
                    item.focusPolicy = Qt.StrongFocus
                    page.focused = i
                }
                T.AbstractButton {
                    id: dateButton
                    required property int index
                    readonly property date dateValue: page.dates[index]
                    readonly property bool currentMonth: dateValue.getMonth() === page.month.getMonth()
                    readonly property string dayKey: dateValue.toDateString()
                    readonly property bool current: dayKey === mini.today.toDateString()
                    readonly property real day: page.firstNumber + index
                    // Set by the page (`mark`).
                    property bool within: false
                    property int count: 0
                    Accessible.selected: within
                    Layout.fillWidth: true; Layout.preferredWidth: 1; Layout.preferredHeight: 27
                    padding: 0; hoverEnabled: true
                    Accessible.name: Format.locale.toString(dateValue, Locale.LongFormat)
                    focusPolicy: Qt.ClickFocus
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
                id: dotItems
                model: 42
                onItemAdded: (i, item) => page.mark(i)
                Item {
                    required property int index
                    // Set by the page (`mark`).
                    property int count: 0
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
