import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Calendar paging through Qt's platform input path (WheelInput,
// as the Wayland plugin sends it): in the week a sideways swipe follows the fingers and lands on a
// whole week (a slow short swipe returns, a slow long one or a flick commits), a vertical swipe
// scrolls the hours, Shift+wheel, the mouse's Back button and Alt+Left step a week. In the month a
// vertical swipe lands on a week row, a wheel notch moves one row, and a sideways swipe goes to the
// next month. In the sidebar a sideways swipe on the mini month changes its month.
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
    readonly property Item mini: find(week, i => i.monthStepped !== undefined)

    // A touchpad swipe: ScrollBegin, `count` updates of (dx, dy) finger px `dt` ms apart, ScrollEnd.
    property real clock: 1000
    function swipe(item, dx, dy, count, dt) {
        const p = item.mapToItem(null, item.width / 2, item.height / 2)
        WheelInput.sendAt(p.x, p.y, 0, 0, 0, 0, Qt.ScrollBegin, true, 0, clock)
        for (let i = 0; i < count; i++) {
            clock += dt
            WheelInput.sendAt(p.x, p.y, dx, dy, 12 * dx, 12 * dy, Qt.ScrollUpdate, true, 0, clock)
        }
        WheelInput.sendAt(p.x, p.y, 0, 0, 0, 0, Qt.ScrollEnd, true, 0, clock)
        clock += 1000
    }
    function notch(item, ax, ay, modifiers) {
        const p = item.mapToItem(null, item.width / 2, item.height / 2)
        clock += 50
        WheelInput.sendAt(p.x, p.y, 0, 0, ax, ay, Qt.NoScrollPhase, false, modifiers, clock)
    }
    // Slow: 1 finger px every 20 ms is 125 px/s, under Theme.gesture.flick. The count for a
    // fraction of the strip's width (2.5 content px per finger px).
    function slowCount(fraction) { return Math.ceil(range.width * fraction / 2.5) }

    property string before: ""
    property real hoursBefore: 0

    StepDriver {
        id: driver
        timeout: 6000
        steps: [
            { what: "the week shows", until: () => range && range.front && !range.moving && week.rangeStart,
              then: () => {
                  Theme.motionScale = 0 // a settle lands at once: the outcome is exact
                  test.before = day(week.rangeStart)
                  swipe(range, -1, 0, slowCount(0.2), 20)
              } },
            { what: "a slow short swipe returns to the same week", until: () => !range.moving,
              then: () => {
                  check(day(week.rangeStart) === test.before, "same week: " + day(week.rangeStart))
                  swipe(range, -1, 0, slowCount(0.5), 20)
              } },
            { what: "a slow swipe past the commit lands on the next week",
              until: () => day(week.rangeStart) === day(week.addDays(new Date(test.before), 7)) && !range.moving,
              then: () => {
                  test.before = day(week.rangeStart)
                  swipe(range, 6, 0, 6, 10)
              } },
            { what: "a short flick goes to the previous week",
              until: () => day(week.rangeStart) === day(week.addDays(new Date(test.before), -7)) && !range.moving,
              then: () => {
                  test.before = day(week.rangeStart)
                  test.hoursBefore = range.contentY
                  swipe(range, 0, -4, 8, 10)
              } },
            { what: "a vertical swipe scrolls the hours and keeps the week", until: () => range.contentY !== test.hoursBefore,
              then: () => {
                  check(day(week.rangeStart) === test.before, "the week stays: " + day(week.rangeStart))
                  notch(range, 0, -120, Qt.ShiftModifier)
              } },
            { what: "Shift+wheel moves one week later",
              until: () => day(week.rangeStart) === day(week.addDays(new Date(test.before), 7)) && !range.moving,
              then: () => {
                  test.before = day(week.rangeStart)
                  const p = range.mapToItem(null, range.width / 2, range.height / 2)
                  WheelInput.click(p.x, p.y, Qt.BackButton)
              } },
            { what: "the mouse's Back button goes one week earlier",
              until: () => day(week.rangeStart) === day(week.addDays(new Date(test.before), -7)) && !range.moving,
              then: () => {
                  test.before = day(week.rangeStart)
                  week.forceActiveFocus()
                  input.keyClick(Qt.Key_Left, Qt.AltModifier, -1)
              } },
            { what: "Alt+Left goes one week earlier",
              until: () => day(week.rangeStart) === day(week.addDays(new Date(test.before), -7)) && !range.moving,
              then: () => week.changeView("month") },
            { what: "the month shows", until: () => week.shownMode === "month" && monthStrip.frame && !monthStrip.moving,
              then: () => {
                  test.before = day(week.frame.start)
                  // Two week rows, slowly. The landing (at once: motionScale 0) moves the list
                  // only: the rows were given their weeks ahead, so it gives no row a week.
                  const p = monthStrip.mapToItem(null, monthStrip.width / 2, monthStrip.height / 2)
                  WheelInput.sendAt(p.x, p.y, 0, 0, 0, 0, Qt.ScrollBegin, true, 0, clock)
                  for (let i = 0; i < Math.round(monthStrip.unit * 2 / 2.5); i++) {
                      clock += 20
                      WheelInput.sendAt(p.x, p.y, 0, -1, 0, -12, Qt.ScrollUpdate, true, 0, clock)
                  }
                  const assigns = monthStrip.assigns, anchor = monthStrip.anchor
                  WheelInput.sendAt(p.x, p.y, 0, 0, 0, 0, Qt.ScrollEnd, true, 0, clock)
                  clock += 1000
                  check(monthStrip.anchor === anchor + 2, "the list landed at once: " + (monthStrip.anchor - anchor))
                  check(monthStrip.assigns === assigns, "a landing gives no row a week: " + (monthStrip.assigns - assigns))
              } },
            { what: "a vertical swipe in the month lands two week rows on",
              until: () => day(week.frame.start) === day(week.addDays(new Date(test.before), 14)) && !monthStrip.moving,
              then: () => {
                  test.before = day(week.frame.start)
                  notch(monthStrip, 0, -120, Qt.NoModifier)
              } },
            { what: "a wheel notch in the month moves one week row",
              until: () => day(week.frame.start) === day(week.addDays(new Date(test.before), 7)) && !monthStrip.moving,
              then: () => {
                  test.before = Qt.formatDate(week.viewDate, "yyyy-MM")
                  // Half a width to the left, by hand: the next month shows beside, following.
                  const p = monthStrip.mapToItem(null, monthStrip.width / 2, monthStrip.height / 2)
                  const n = Math.ceil(monthStrip.width * 0.5 / 2.5)
                  WheelInput.sendAt(p.x, p.y, 0, 0, 0, 0, Qt.ScrollBegin, true, 0, clock)
                  for (let i = 0; i < n; i++) {
                      clock += 20
                      WheelInput.sendAt(p.x, p.y, -1, 0, -12, 0, Qt.ScrollUpdate, true, 0, clock)
                  }
                  const beside = monthStrip.groupFor(1)
                  check(beside.visible && Math.abs(beside.x - monthStrip.groupFor(0).x - monthStrip.width) < 1,
                        "the next month follows beside the month: " + beside.visible + ", " + beside.x)
                  WheelInput.sendAt(p.x, p.y, 0, 0, 0, 0, Qt.ScrollEnd, true, 0, clock)
                  clock += 1000
              } },
            { what: "a sideways swipe in the month goes to the next month",
              until: () => Qt.formatDate(week.viewDate, "yyyy-MM") !== test.before && !monthStrip.moving,
              then: () => {
                  const next = new Date(test.before + "-15T12:00:00")
                  next.setMonth(next.getMonth() + 1)
                  check(Qt.formatDate(week.viewDate, "yyyy-MM") === Qt.formatDate(next, "yyyy-MM"),
                        "one month on: " + Qt.formatDate(week.viewDate, "yyyy-MM"))
                  check(monthStrip.groupFor(0).x === 0 && !monthStrip.groupFor(1).visible, "the month is back in place")
                  if (!mini || !mini.visible) { console.info("mini month not shown at this width"); return }
                  test.before = Qt.formatDate(mini.month, "yyyy-MM")
                  swipe(mini, 6, 0, 8, 10)
              } },
            { what: "a sideways flick on the mini month shows the previous month",
              until: () => !mini || !mini.visible || Qt.formatDate(mini.month, "yyyy-MM") !== test.before,
              then: () => {
                  Theme.motionScale = 1
              } },
        ]
    }
}
