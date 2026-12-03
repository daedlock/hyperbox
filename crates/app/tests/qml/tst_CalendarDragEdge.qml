import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A dragged event held at the right edge of the week turns the
// range after delay-spring, stays under the pointer, and a drop puts it on the day under the
// pointer in the new week (the last day of the next week).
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

    CalendarWeekPage { id: week; anchors.fill: parent }

    readonly property Item range: find(week, i => i.rangesRequested !== undefined && i.daysRequested !== undefined)
    property Item block
    property var moved: null
    property real startMs: 0
    property int days: 0
    property string before: ""
    property point edge
    Connections {
        target: test.range
        function onEventMoved(occurrence, startMs, endMs) { test.moved = { startMs: startMs, endMs: endMs } }
    }

    StepDriver {
        id: driver
        timeout: 6000
        steps: [
            { what: "a movable event shows",
              until: () => {
                  test.block = find(range.front, i => i.movable === true && i.visible && !i.occurrence.allDay)
                  return !!test.block && !range.moving
              },
              then: () => {
                  Theme.motionScale = 0
                  test.before = day(week.rangeStart)
                  test.startMs = test.block.occurrence.startMs
                  test.days = 6 - test.block.occurrence.day + 7
                  // Through the platform path (WheelInput.mouse): a DragHandler does not take
                  // synthetic QML mouse events. To the right edge of the week, in a few moves.
                  const from = test.block.mapToItem(null, 10, 10)
                  const right = range.mapToItem(null, range.width - 12, 0).x
                  WheelInput.mouse(from.x, from.y, Qt.LeftButton, 0)
                  for (let i = 1; i <= 8; i++)
                      WheelInput.mouse(from.x + (right - from.x) * i / 8, from.y, Qt.LeftButton, 1)
                  test.edge = Qt.point(right, from.y)
              } },
            { what: "held at the edge, the range turns to the next week",
              until: () => day(week.rangeStart) === day(week.addDays(new Date(test.before), 7)) && !range.moving,
              timeout: 3000,
              then: () => {
                  const onScreen = test.block.mapToItem(null, test.block.width / 2, 0).x
                  check(Math.abs(onScreen - test.edge.x) < test.block.width,
                        "the block stays under the pointer: " + onScreen + ", pointer " + test.edge.x)
                  // A small move away from the edge, then the drop.
                  WheelInput.mouse(test.edge.x - 30, test.edge.y, Qt.LeftButton, 1)
                  WheelInput.mouse(test.edge.x - 30, test.edge.y, Qt.LeftButton, 2)
              } },
            { what: "the drop moves it to the last day of the next week", until: () => test.moved !== null,
              then: () => {
                  const days = (test.moved.startMs - test.startMs) / 86400000
                  check(Math.abs(days - test.days) < 0.01, test.days + " days on, got " + days)
                  Theme.motionScale = 1
                  test.moved = null
              } },
            { what: "with motion: a movable event shows, then a drag to the left edge",
              until: () => {
                  test.block = find(range.front, i => i.movable === true && i.visible && !i.occurrence.allDay)
                  return !!test.block && !range.moving
              },
              then: () => {
                  test.before = day(week.rangeStart)
                  test.startMs = test.block.occurrence.startMs
                  test.days = -test.block.occurrence.day - 7
                  const from = test.block.mapToItem(null, 10, 10)
                  const left = range.mapToItem(null, range.gutter + 12, 0).x
                  WheelInput.mouse(from.x, from.y, Qt.LeftButton, 0)
                  for (let i = 1; i <= 8; i++)
                      WheelInput.mouse(from.x + (left - from.x) * i / 8, from.y, Qt.LeftButton, 1)
                  test.edge = Qt.point(left, from.y)
              } },
            { what: "the range slides to the previous week with the block under the pointer",
              until: () => day(week.rangeStart) === day(week.addDays(new Date(test.before), -7)) && !range.moving,
              timeout: 3000,
              then: () => {
                  const onScreen = test.block.mapToItem(null, test.block.width / 2, 0).x
                  check(Math.abs(onScreen - test.edge.x) < test.block.width,
                        "the block stays under the pointer: " + onScreen + ", pointer " + test.edge.x)
                  WheelInput.mouse(test.edge.x + 30, test.edge.y, Qt.LeftButton, 1)
                  WheelInput.mouse(test.edge.x + 30, test.edge.y, Qt.LeftButton, 2)
              } },
            { what: "the drop moves it to the first day of the previous week", until: () => test.moved !== null,
              then: () => {
                  const days = (test.moved.startMs - test.startMs) / 86400000
                  check(Math.abs(days - test.days) < 0.01, test.days + " days, got " + days)
              } },
        ]
    }
}
