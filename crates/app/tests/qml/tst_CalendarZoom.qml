import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Calendar zoom through Qt's platform input path (WheelInput): a
// pinch over a day of the week opens that day; a pinch in the day makes the hours taller and keeps
// the time under the fingers; Ctrl+wheel makes them shorter again; Ctrl+- goes out to the week and
// the month; a pinch over a week row of the month opens that week; a pinch too small to pass
// gesture-commit changes nothing.
Item {
    id: test
    width: 1400
    height: 860
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function find(item, predicate) {
        if (!item) return null
        if (predicate(item)) return item
        for (const child of item.children) {
            const match = find(child, predicate)
            if (match) return match
        }
        return null
    }
    function day(value) { return Qt.formatDate(value, "yyyy-MM-dd") }

    TestEvent { id: input }
    CalendarWeekPage { id: week; anchors.fill: parent }

    readonly property Item range: find(week, i => i.rangesRequested !== undefined && i.daysRequested !== undefined)
    readonly property Item monthStrip: find(week, i => i.followAcross !== undefined && i.anchor !== undefined)
    readonly property real step: Theme.gesture.zoomStep

    // The middle of column `col` of the week, in the window.
    function columnAt(col) {
        const colWidth = (range.width - range.gutter) / 7
        return range.mapToItem(null, range.gutter + (col + 0.5) * colWidth, range.height * 0.6)
    }
    property string expected: ""
    property real minuteBefore: 0
    property point at

    StepDriver {
        id: driver
        timeout: 6000
        steps: [
            { what: "the week shows", until: () => range && range.front && !range.moving && week.viewMode === "week",
              then: () => {
                  Theme.motionScale = 0
                  test.expected = day(week.addDays(week.frame.start, week.frame.first + 2))
                  const p = columnAt(2)
                  WheelInput.pinch(p.x, p.y, Math.pow(test.step, 0.2))
              } },
            { what: "a small pinch changes nothing", until: () => !range.moving,
              then: () => {
                  check(week.viewMode === "week", "still the week: " + week.viewMode)
                  const p = columnAt(2)
                  WheelInput.pinch(p.x, p.y, test.step)
              } },
            { what: "a pinch over a day opens that day", until: () => week.shownMode === "day" && !range.moving,
              then: () => {
                  check(day(week.viewDate) === test.expected, "the day under the fingers: " + day(week.viewDate) + ", want " + test.expected)
                  test.at = range.mapToItem(null, range.width / 2, range.height / 2)
                  const local = range.mapFromItem(null, test.at.x, test.at.y)
                  test.minuteBefore = (range.contentY + local.y - range.headerHeight - range.laneHeight) / range.hourHeight * 60
                  WheelInput.pinch(test.at.x, test.at.y, test.step)
              } },
            { what: "a pinch in the day makes the hours taller", until: () => range.hourZoom === 1,
              then: () => {
                  const local = range.mapFromItem(null, test.at.x, test.at.y)
                  const minute = (range.contentY + local.y - range.headerHeight - range.laneHeight) / range.hourHeight * 60
                  check(Math.abs(minute - test.minuteBefore) < 2, "the time under the fingers stays: " + minute + ", was " + test.minuteBefore)
                  WheelInput.sendAt(test.at.x, test.at.y, 0, 0, 0, -120, Qt.NoScrollPhase, false, Qt.ControlModifier, 100000)
              } },
            { what: "Ctrl+wheel makes them shorter again", until: () => range.hourZoom === 0,
              then: () => {
                  week.forceActiveFocus()
                  input.keyClick(Qt.Key_Minus, Qt.ControlModifier, -1)
              } },
            { what: "Ctrl+- goes out to the week", until: () => week.shownMode === "week" && !range.moving,
              then: () => input.keyClick(Qt.Key_Minus, Qt.ControlModifier, -1) },
            { what: "Ctrl+- goes out to the month", until: () => week.shownMode === "month" && monthStrip.frame && !monthStrip.moving,
              then: () => {
                  // The third week row, fifth day.
                  const p = monthStrip.mapToItem(null, monthStrip.width * 4.5 / 7, monthStrip.headerHeight + monthStrip.unit * 2.5)
                  test.expected = day(week.addDays(week.frame.start, 2 * 7 + 4))
                  WheelInput.pinch(p.x, p.y, test.step)
              } },
            { what: "a pinch over a week row of the month opens that week",
              until: () => week.shownMode === "week" && !range.moving,
              then: () => {
                  check(day(week.viewDate) === test.expected, "the date under the fingers: " + day(week.viewDate) + ", want " + test.expected)
                  Theme.motionScale = 1
              } },
        ]
    }
}
