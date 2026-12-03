import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Templates as T
import QtQuick.Layouts
import Hyperbox.Ui

ColumnLayout {
    id: month
    required property date start
    required property date focusDate
    required property date today
    required property var events
    required property var paletteData
    // Only the month on the screen carries the names that tests and tools look for.
    property bool front: true
    signal openEvent(Item anchor, var occurrence, var point)
    signal menuRequested(Item anchor, var occurrence, var point)
    signal deleteRequested(Item anchor, var occurrence)
    function wantsMenu(key) {
        return key.key === Qt.Key_Menu || (key.key === Qt.Key_F10 && key.modifiers === Qt.ShiftModifier)
    }
    signal newEvent(date day, Item anchor, var point)
    signal openDay(date day)
    spacing: 0
    readonly property var byDay: {
        const days = Array.from({length: 42}, () => [])
        for (const event of events) {
            for (let d = event.day; d < Math.min(42, event.day + event.span); ++d) days[d].push(event)
        }
        for (const day of days) day.sort((a,b) => Number(b.allDay)-Number(a.allDay) || a.startMinute-b.startMinute || a.title.localeCompare(b.title))
        return days
    }
    function timeText(minute) {
        return new Date(2000, 0, 1, 0, minute).toLocaleTimeString(Format.locale, Locale.ShortFormat)
    }
    function dateAt(i) { return new Date(start.getFullYear(), start.getMonth(), start.getDate()+i, 12) }
    // Worked out once for a frame, so each of the 42 cells compares numbers, not dates.
    function dayIndex(value) {
        return Math.round((Date.UTC(value.getFullYear(), value.getMonth(), value.getDate())
                           - Date.UTC(start.getFullYear(), start.getMonth(), start.getDate())) / 86400000)
    }
    readonly property int todayIndex: dayIndex(today)
    readonly property int focusFirst: dayIndex(new Date(focusDate.getFullYear(), focusDate.getMonth(), 1, 12))
    readonly property int focusLast: dayIndex(new Date(focusDate.getFullYear(), focusDate.getMonth() + 1, 0, 12))
    readonly property bool overflowOpen: overflow.item?.visible ?? false
    function closeOverflow() { if (overflowOpen) overflow.item.close() }
    function showDay(cell, trigger, point = null) {
        overflow.active = true
        overflow.item.show(cell, trigger, point)
    }
    onStartChanged: if (overflow.item?.visible) overflow.item.close()
    // The grid lines are the line color between the cells: one rectangle, no line items.
    Rectangle {
        Layout.fillHeight: true; Layout.fillWidth: true
        color: Theme.line
        GridLayout {
            anchors { fill: parent; topMargin: 1 }
            columns: 7; rows: 6; columnSpacing: 1; rowSpacing: 1
            Repeater {
                model: 42
                Rectangle {
                    id: cell
                    required property int index
                    // Remains live while event details are open, including after the day list closes.
                    property var occurrence: null
                    readonly property date date: month.dateAt(index)
                    readonly property var entries: month.byDay[index]
                    readonly property int slots: Math.max(0,Math.floor((height-30)/21))
                    readonly property int shown: entries.length > slots ? Math.max(0,slots-1) : entries.length
                    Layout.fillWidth: true; Layout.fillHeight: true; Layout.preferredWidth: 1; Layout.preferredHeight: 1
                    clip: true
                    color: index >= month.focusFirst && index <= month.focusLast ? Theme.pageGround : Theme.surface
                    MouseArea { anchors.fill: parent; onClicked: mouse => month.newEvent(cell.date, cell, Qt.point(mouse.x, mouse.y)) }
                    ColumnLayout {
                        anchors { fill: parent; leftMargin: 3; rightMargin: 3; topMargin: 3 }
                        spacing: 1
                        Button {
                            size: "sm"; variant: cell.index === month.todayIndex ? "primary" : "ghost"
                            text: cell.date.getDate(); Accessible.name: Format.locale.toString(cell.date, Locale.LongFormat)
                            onClicked: month.openDay(cell.date)
                        }
                        Repeater {
                            model: cell.shown
                            Rectangle {
                                id: chip
                                required property int index
                                readonly property var occurrence: cell.entries[index]
                                readonly property var colors: month.paletteData.eventColors(occurrence.tone, occurrence.shade, occurrence.calendarKey)
                                Layout.fillWidth: true; implicitHeight: 20
                                color: chipHover.hovered ? colors.hover : colors.fill
                                radius: Theme.radiusXs
                                activeFocusOnTab: true; Accessible.role: Accessible.Button; Accessible.name: eventLabel.text
                                Accessible.onPressAction: month.openEvent(chip,occurrence,null)
                                Keys.onPressed: event => {
                                    if (month.wantsMenu(event)) { month.menuRequested(chip, occurrence, null); event.accepted = true }
                                    else if (event.key === Qt.Key_Delete && occurrence.editable) { month.deleteRequested(chip, occurrence); event.accepted = true }
                                }
                                TapHandler { acceptedButtons: Qt.RightButton; onTapped: eventPoint => month.menuRequested(chip, chip.occurrence, eventPoint.position) }
                                Keys.onReturnPressed: month.openEvent(chip,occurrence,null)
                                Keys.onSpacePressed: month.openEvent(chip,occurrence,null)
                                TapHandler { onTapped: eventPoint => month.openEvent(chip, chip.occurrence, eventPoint.position) }
                                HoverHandler { id: chipHover }
                                Label {
                                    id: eventLabel; anchors { fill: parent; leftMargin: 5; rightMargin: 3 }
                                    verticalAlignment: Text.AlignVCenter; elide: Text.ElideRight
                                    style: Theme.text.micro; color: chip.colors.ink
                                    text: (chip.occurrence.allDay ? "" : month.timeText(chip.occurrence.startMinute) + "  ") + chip.occurrence.title
                                }
                                FocusRing { visible: chip.activeFocus; radius: parent.radius }
                            }
                        }
                        Button {
                            id: more
                            objectName: month.front ? "monthMore_" + cell.index : ""
                            visible: cell.entries.length > cell.shown
                            size: "sm"; variant: "ghost"; text: qsTr("+%1 more").arg(cell.entries.length-cell.shown)
                            tooltip: qsTr("Show all events for this day")
                            Keys.onReturnPressed: month.showDay(cell, more)
                            Keys.onEnterPressed: month.showDay(cell, more)
                            Keys.onSpacePressed: month.showDay(cell, more)
                            Accessible.onPressAction: month.showDay(cell, more)
                            onClicked: month.showDay(cell, more, more.mapToItem(cell, pressX, pressY))
                        }
                        Item { Layout.fillHeight: true }
                    }
                }
            }
        }
    }
    Loader {
        id: overflow; active: false; visible: false
        sourceComponent: CalendarPopover {
            id: dayList
            objectName: "calendarMonthOverflow"
            anchorItem: anchorCell
            property Item anchorCell: null
            property Item trigger: null
            property bool openingEvent: false
            property bool keyboardFocus: false
            readonly property var rows: anchorCell?.entries ?? []
            function show(cell, button, point) {
                anchorPoint = point
                anchorCell = cell
                trigger = button
                openingEvent = false
                place()
                keyboardFocus = button.visualFocus
                list.currentIndex = 0
                list.positionViewAtBeginning()
                open()
            }
            function selectEvent(event, point = null, action = "open") {
                if (!anchorCell || !event) return
                const cell = anchorCell
                cell.occurrence = event
                openingEvent = true
                close()
                if (action === "menu") month.menuRequested(cell, event, point)
                else if (action === "delete") month.deleteRequested(cell, event)
                else month.openEvent(cell, event, point)
            }
            focus: true; padding: 0
            width: Math.min(348, (parent?.width ?? 364) - 16)
            height: Math.min(92 + 32 * rows.length, (parent?.height ?? 800) - 24)
            closePolicy: Controls.Popup.CloseOnEscape | Controls.Popup.CloseOnPressOutside
            onOpened: list.forceActiveFocus(Qt.PopupFocusReason)
            onClosed: {
                if (!openingEvent && trigger?.visible) trigger.forceActiveFocus(Qt.PopupFocusReason)
                anchorCell = null; trigger = null
            }
            // M13: the day list comes 4 px from its cell and fades in; it fades out.
            enter: Transition {
                ParallelAnimation {
                    OpacityAnimator { from: 0; to: 1; duration: Theme.fade(Theme.duration.base); easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter }
                    YAnimator { target: dayList.contentItem; from: 4; to: 0; duration: Theme.duration.base * Theme.motionScale; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter }
                }
            }
            exit: Transition { OpacityAnimator { from: 1; to: 0; duration: Theme.fade(Theme.duration.exit); easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit } }
            background: Surface { radius: Theme.radiusLg; level: Theme.shadow.popover; color: Theme.surfaceRaised }
            contentItem: ColumnLayout {
                spacing: 0
                RowLayout {
                    Layout.fillWidth: true; Layout.leftMargin: 17; Layout.rightMargin: 12; Layout.topMargin: 10
                    Label {
                        Layout.fillWidth: true; style: Theme.text.caption; color: Theme.fgMuted
                        text: dayList.anchorCell ? Format.locale.toString(dayList.anchorCell.date, "MMMM yyyy") : ""
                    }
                    IconButton { size: "sm"; icon.name: "x"; text: qsTr("Close day events"); onClicked: dayList.close() }
                }
                Label {
                    Layout.fillWidth: true; Layout.leftMargin: 17; Layout.bottomMargin: 12; style: Theme.text.title
                    text: dayList.anchorCell ? Format.locale.toString(dayList.anchorCell.date, "dddd, MMMM d") : ""
                }
                Rectangle { Layout.fillWidth: true; implicitHeight: 1; color: Theme.line }
                ListView {
                    id: list
                    objectName: "calendarMonthOverflowList"
                    Layout.fillWidth: true; Layout.fillHeight: true
                    Layout.margins: 5; clip: true
                    model: dayList.rows; reuseItems: true
                    keyNavigationWraps: true
                    Keys.onPressed: event => {
                        const selected = dayList.rows[currentIndex]
                        if (selected && month.wantsMenu(event)) { event.accepted = true; dayList.selectEvent(selected, null, "menu"); return }
                        if (selected?.editable && event.key === Qt.Key_Delete) { event.accepted = true; dayList.selectEvent(selected, null, "delete"); return }
                        if (event.key === Qt.Key_Down || event.key === Qt.Key_Up) dayList.keyboardFocus = true
                        event.accepted = false
                    }
                    Keys.onReturnPressed: if (currentIndex >= 0) dayList.selectEvent(dayList.rows[currentIndex])
                    Keys.onSpacePressed: if (currentIndex >= 0) dayList.selectEvent(dayList.rows[currentIndex])
                    delegate: T.AbstractButton {
                        id: row
                        required property var modelData
                        objectName: "monthOverflowEvent_" + modelData.key
                        width: list.width; height: 32; hoverEnabled: true
                        leftPadding: 12; rightPadding: 12
                        Accessible.name: time.text + ", " + modelData.title
                        background: Rectangle {
                            radius: Theme.radiusSm
                            color: row.down ? Theme.surfacePressed : row.hovered ? Theme.surfaceRaisedHover : "transparent"
                            FocusRing { visible: row.ListView.isCurrentItem && list.activeFocus && dayList.keyboardFocus; radius: parent.radius }
                        }
                        contentItem: RowLayout {
                            spacing: 8
                            AccountMark { tone: row.modelData.tone; dotSize: 7 }
                            Label {
                                id: time; Layout.preferredWidth: 60; style: Theme.text.caption; color: Theme.fgMuted
                                text: row.modelData.allDay ? qsTr("All day")
                                    : month.timeText(row.modelData.startMinute)
                            }
                            Label {
                                Layout.fillWidth: true; style: Theme.text.label; elide: Text.ElideRight
                                text: row.modelData.title
                            }
                        }
                        Accessible.onPressAction: dayList.selectEvent(modelData)
                        TapHandler {
                            acceptedButtons: Qt.RightButton
                            onTapped: eventPoint => dayList.selectEvent(row.modelData, row.mapToItem(dayList.anchorCell, eventPoint.position.x, eventPoint.position.y), "menu")
                        }
                        onClicked: dayList.selectEvent(modelData, row.mapToItem(dayList.anchorCell, pressX, pressY))
                    }
                    WheelScroller { flickable: list; enabled: list.contentHeight > list.height }
                }
            }
        }
    }

}
