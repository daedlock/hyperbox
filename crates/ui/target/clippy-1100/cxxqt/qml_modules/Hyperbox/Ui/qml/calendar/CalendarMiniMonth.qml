import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The mini month in the calendar sidebar. A new month comes 8 px from its side and fades in while
// the old fades out; its busy dots fade in after it (calendar.md M17).
ColumnLayout {
    id: mini

    // The first day of the month that shows.
    required property date month
    required property date today
    required property int firstDay
    // The date that takes keyboard focus.
    property date keyboardDate: today
    // True for a date in the range on the screen (the selection band).
    property var within: date => false
    // The number of events on a date.
    property var busy: date => 0
    signal dateClicked(date value)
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
    Component.onCompleted: first.month = month
    onMonthChanged: {
        const from = front
        if (from.month.getTime() === month.getTime()) return
        const to = from === first ? second : first
        const side = month > from.month ? 1 : -1
        to.month = month
        front = to
        outgoing.stop(); incoming.stop()
        outgoing.target = from
        incoming.target = to
        to.z = 1; from.z = 0
        to.visible = true
        // The page on the screen comes first in the item tree, so a search finds it first.
        from.parent = null
        from.parent = pages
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
        Days { id: first }
        Days { id: second; visible: false }
    }

    component Days: Item {
        id: page
        property date month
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
                    readonly property bool current: dateValue.toDateString() === mini.today.toDateString()
                    readonly property bool within: mini.within(dateValue)
                    readonly property int count: mini.busy(dateValue)
                    Accessible.selected: within
                    Layout.fillWidth: true; Layout.preferredWidth: 1; Layout.preferredHeight: 27
                    padding: 0; hoverEnabled: true
                    Accessible.name: Format.locale.toString(dateValue, Locale.LongFormat)
                    focusPolicy: page === mini.front && dateValue.toDateString() === mini.keyboardDate.toDateString() ? Qt.StrongFocus : Qt.ClickFocus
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
                    readonly property int count: mini.busy(mini.dayAt(page.month, index))
                    Layout.fillWidth: true; Layout.preferredWidth: 1; Layout.preferredHeight: 27
                    Row {
                        anchors { horizontalCenter: parent.horizontalCenter; bottom: parent.bottom; bottomMargin: 1 }
                        spacing: 1
                        Repeater {
                            model: Math.min(3, Math.ceil(parent.parent.count / 3))
                            Rectangle { width: 2; height: 2; radius: 1; color: Theme.fgSubtle }
                        }
                    }
                }
            }
        }
    }

    ParallelAnimation {
        id: incoming
        property Item target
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
        onFinished: if (target) target.visible = false
    }
}
