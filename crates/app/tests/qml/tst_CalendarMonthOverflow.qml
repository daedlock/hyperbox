import QtQuick
import QtTest
import Hyperbox
import "../../../ui/tests/support"

Item {
    id: test
    readonly property bool busy: driver.busy
    property var selected: null
    property Item anchor: null
    property var activatedAt: null
    property var createdAt: null
    property var menuEvent: null
    // What the month asked for since the last click or key, each with its event: one thing only.
    property var asked: []
    property var menuPoint: null
    property point expectedPoint
    TestEvent { id: input }
    CalendarPalette { id: palette }
    CalendarMonth {
        id: month
        anchors.fill: parent
        today: new Date(2026,10,12,12); firstDay: 1
        paletteData: palette
        // The six weeks from Monday 26 October; day 17 is 12 November.
        Component.onCompleted: show({ start: new Date(2026,9,26,12), viewDate: new Date(2026,10,12,12),
            data: { events: Array.from({length:14}, (_, i) => ({key:"e:" + i, day:17, span:1, tone:1, shade:1,
                allDay:i === 13, editable:true, startMinute:600 + (12 - i) * 5, title:"Event " + i})) } })
        onMenuRequested: (item, event, point) => {
            test.asked.push("menu " + event.key)
            test.menuEvent = event.key
            test.menuPoint = point === null ? null : item.mapToItem(test, point.x, point.y)
        }
        onDeleteRequested: (item, event) => test.asked.push("delete " + event.key + " at " + item.occurrence.key)
        onOpenEvent: (item, event, point) => {
            test.asked.push("open " + event.key)
            test.anchor = item
            test.selected = event
            test.activatedAt = point === null ? null : item.mapToItem(test, point.x, point.y)
        }
        onNewEvent: (day, item, point) => { test.createdAt = item.mapToItem(test, point.x, point.y) }
    }
    function find(item, match) {
        if (!item) return null
        if (match(item)) return item
        for (const child of item.children) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }
    function button() { return find(month, item => item.objectName === "monthMore_" + Date.UTC(2026, 10, 12) / 86400000) }
    function card() { return find(month, item => item.item?.objectName === "calendarMonthOverflow")?.item }
    StepDriver {
        id: driver
        interval: 50
        timeout: 5500
        steps: [
            { what: "the more button shows", until: () => test.button()?.visible,
              then: () => {
                  test.expectedPoint = test.button().mapToItem(test, 8, 8)
                  input.mouseClick(test.button(), 8, 8, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "a click opens the overflow beside the cursor", until: () => test.card()?.opened,
              then: () => {
                  const card = test.card()
                  const expectedX = test.expectedPoint.x + 12 + card.width <= test.width - 8
                      ? test.expectedPoint.x + 12 : test.expectedPoint.x - 12 - card.width
                  const expectedY = Math.min(test.height - card.height - 8, test.expectedPoint.y)
                  if (Math.abs(card.x - expectedX) > 2 || Math.abs(card.y - expectedY) > 2) {driver.fail("overflow did not open beside the cursor"); return}
                  if (card.rows.length !== 14 || card.rows[0].key !== "e:13" || card.rows[1].key !== "e:12") {driver.fail("all-day then timed ordering"); return}
                  input.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
              } },
            { what: "Esc closes it and the focus is back on the button", until: () => !test.card().visible && test.button().activeFocus,
              then: () => input.keyClick(Qt.Key_Return, Qt.NoModifier, -1) },
            { what: "Enter opens it", until: () => test.card().opened,
              then: () => {
                  input.keyClick(Qt.Key_Down, Qt.NoModifier, -1)
                  input.keyClick(Qt.Key_Return, Qt.NoModifier, -1)
              } },
            { what: "Down and Enter open the event's details", until: () => !test.card().visible,
              then: () => {
                  if (test.selected?.key !== "e:12" || !test.anchor || test.anchor.occurrence.key !== "e:12") {driver.fail("selection must open details on live cell anchor");return}
                  if (test.activatedAt !== null) {driver.fail("keyboard selection used a previous pointer position"); return}
                  const chip = test.find(month, item => item.occurrence?.key === "e:13" && item.activeFocusOnTab)
                  if (!chip) {driver.fail("month chip is missing"); return}
                  test.expectedPoint = chip.mapToItem(test, 15, 5)
                  input.mouseClick(chip, 15, 5, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "a click on a chip keeps its pointer offset",
              then: () => {
                  const at = test.activatedAt
                  if (!at || test.selected.key !== "e:13" || Math.abs(at.x - test.expectedPoint.x) > 1 ||
                      Math.abs(at.y - test.expectedPoint.y) > 1) {driver.fail("month chip lost its pointer offset"); return}
                  const blank = test.find(month, item => item.dayNumber === Date.UTC(2026, 9, 30) / 86400000 && item.entries?.length === 0)
                  if (!blank) {driver.fail("empty month date is missing"); return}
                  test.expectedPoint = blank.mapToItem(test, 33, 53)
                  input.mouseClick(blank, 33, 53, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "a click on an empty day keeps its pointer offset",
              then: () => {
                  if (!test.createdAt || Math.abs(test.createdAt.x - test.expectedPoint.x) > 1 ||
                      Math.abs(test.createdAt.y - test.expectedPoint.y) > 1) {driver.fail("empty month day lost its pointer offset"); return}
                  const chipMenu = test.find(month, item => item.occurrence?.key === "e:13" && item.activeFocusOnTab)
                  test.expectedPoint = chipMenu.mapToItem(test, 8, 8)
                  input.mouseClick(chipMenu, 8, 8, Qt.RightButton, Qt.NoModifier, -1)
              } },
            { what: "a right click on a chip asks for its menu",
              then: () => {
                  if (test.menuEvent !== "e:13" || !test.menuPoint || Math.abs(test.menuPoint.x-test.expectedPoint.x)>1) { driver.fail("right-click month chip");return }
                  test.menuEvent = null
                  input.mouseClick(test.button(), 8, 8, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "the overflow opens again", until: () => test.card().opened
                  && test.find(test.card().contentItem, item => item.objectName === "monthOverflowEvent_e:12"),
              then: () => {
                  const row = test.find(test.card().contentItem, item => item.objectName === "monthOverflowEvent_e:12")
                  test.expectedPoint = row.mapToItem(test, 7, 8)
                  test.asked = []
                  input.mouseClick(row, 7, 8, Qt.RightButton, Qt.NoModifier, -1)
              } },
            { what: "a right click on an overflow row asks for its menu", until: () => !test.card().visible,
              then: () => {
                  if (test.menuEvent !== "e:12" || !test.menuPoint || Math.abs(test.menuPoint.y-test.expectedPoint.y)>1) { driver.fail("right-click overflow row lost position");return }
                  if (test.asked.join() !== "menu e:12") { driver.fail("one menu, of the row, got " + test.asked.join()); return }
                  test.menuEvent = null
                  input.mouseClick(test.button(), 8, 8, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "the overflow opens for the keyboard", until: () => test.card().opened,
              then: () => {
                  input.keyClick(Qt.Key_Down, Qt.NoModifier, -1)
                  input.keyClick(Qt.Key_F10, Qt.ShiftModifier, -1)
              } },
            { what: "Shift F10 asks for the selected row's menu", until: () => !test.card().visible,
              then: () => {
                  if (test.menuEvent !== "e:12" || test.menuPoint !== null) { driver.fail("keyboard context menu for selected overflow row"); return }
                  input.mouseClick(test.button(), 8, 8, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "the overflow opens for Delete", until: () => test.card().opened,
              then: () => {
                  test.asked = []
                  input.keyClick(Qt.Key_Down, Qt.NoModifier, -1)
                  input.keyClick(Qt.Key_Delete, Qt.NoModifier, -1)
              } },
            { what: "Delete asks for the selected row's event only", until: () => !test.card().visible,
              then: () => {
                  if (test.asked.join() !== "delete e:12 at e:12") { driver.fail("delete of the selected row, got " + test.asked.join()); return }
                  input.mouseClick(test.button(), 8, 8, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "the overflow opens for a click on a row", until: () => test.card().opened
                  && test.find(test.card().contentItem, item => item.objectName === "monthOverflowEvent_e:12"),
              then: () => {
                  test.asked = []
                  const row = test.find(test.card().contentItem, item => item.objectName === "monthOverflowEvent_e:12")
                  input.mouseClick(row, 7, 8, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "the click opens the details of that event only", until: () => !test.card().visible,
              then: () => {
                  if (test.asked.join() !== "open e:12" || test.anchor.occurrence.key !== "e:12") { driver.fail("details of the clicked row, got " + test.asked.join()); return }
                  console.info("PASS: month chip, overflow pointer and context actions, keyboard focus")
              } },
        ]
    }
}
