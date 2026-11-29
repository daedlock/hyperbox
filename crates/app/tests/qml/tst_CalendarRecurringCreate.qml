import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

Item {
    id: test
    readonly property bool busy: driver.busy
    property var form
    property var preset
    property var first
    TestEvent { id: input }
    CalendarWeekPage { id: page; anchors.fill: parent }
    function find(i, predicate) {
        if (!i) return null
        if (predicate(i)) return i
        for (const child of i.children) { const hit=find(child,predicate); if (hit) return hit }
        return null
    }
    // A failed check stops the test, as the rest of a step builds on it.
    function check(pass,message) {
        if (!pass) throw new Error(message)
    }
    function key(code) {input.keyClick(code,Qt.NoModifier,-1)}
    function card() { return find(page, i => i.item?.objectName === "calendarQuickCreate")?.item }

    StepDriver {
        id: driver
        interval: 40
        timeout: 5600
        steps: [
            { what: "the week has a default calendar", until: () => page.defaultCalendar && page.week.startDate,
              then: () => page.createOnDate(page.rangeStart,9*60) },
            { what: "quick create opens", until: () => card()?.opened,
              then: () => {
                  card().title = "Recurring creation fixture"
                  test.form = find(card().contentItem,i => i.objectName === "calendarDraftRecurrence")
                  test.preset = find(test.form,i => i.objectName === "calendarRepeatPreset")
                  check(test.preset && !test.form.rule,"default is a single event")
                  test.preset.trigger.forceActiveFocus(Qt.TabFocusReason)
                  key(Qt.Key_Return)
              } },
            { what: "the repeat list opens", until: () => test.preset.list.opened,
              then: () => {
                  test.preset.list.contentItem.forceActiveFocus(Qt.TabFocusReason)
                  key(Qt.Key_End); key(Qt.Key_Return)
              } },
            { what: "the preset is custom", until: () => test.form.preset === "custom",
              then: () => {
                  test.form.ending = "until"
                  const untilButton = find(test.form, i => i.objectName === "calendarRepeatUntil")
                  untilButton.forceActiveFocus(Qt.TabFocusReason); key(Qt.Key_Space)
              } },
            { what: "the date picker opens", until: () => test.form.pickerVisible,
              then: () => key(Qt.Key_Escape) },
            { what: "the date picker closes", until: () => !test.form.pickerVisible,
              then: () => {
                  check(card().opened && test.form.ending === "until", "date picker Escape retains the series draft")
                  const weekday = find(test.form,i => i.Accessible.name === Format.locale.dayName(3,Locale.LongFormat) && i.clicked !== undefined)
                  check(weekday, "weekly options can receive keyboard input")
                  weekday.forceActiveFocus(Qt.TabFocusReason);key(Qt.Key_Space)
                  test.form.intervalText = "2"
                  test.form.ending = "count";test.form.countText = "731"
                  check(!card().canSave && test.form.error, "730 occurrence limit")
                  test.form.countText = "3"
                  check(card().canSave && test.form.rule.weekdays.length === 2 && test.form.rule.count === 3,"valid biweekly schedule")
                  card().submit()
              } },
            { what: "the series is created", until: () => !card()?.visible && page.events.some(e => e.title === "Recurring creation fixture"),
              then: () => {
                  const created = page.events.filter(e => e.title === "Recurring creation fixture")
                  check(created.length === 2 && created.every(e => e.recurringInstance && e.seriesId === created[0].seriesId)
                          && created[0].seriesId && created[0].key !== created[1].key, "first-week occurrences share a series")
                  test.first = page.rangeStart
                  page.selectDate(page.addDays(test.first,14))
              } },
            { what: "the week two weeks on loads", until: () => page.rangeStart.getTime() !== test.first.getTime(),
              then: () => {
                  const remaining = page.events.filter(e => e.title === "Recurring creation fixture")
                  check(remaining.length === 1 && remaining[0].day === 0,"third and final occurrence in chronological order")
                  console.info("PASS: keyboard creates a bounded biweekly series and SQLite supplies occurrences in subsequent weeks")
              } },
        ]
    }
}
