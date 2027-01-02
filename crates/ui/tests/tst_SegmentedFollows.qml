import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. A Segmented shows the value of its owner, also after a pick: the
// calendar's switch follows a view that a key chose after a click, and a click then works again. A
// pick that the owner does not take changes nothing.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 1200
    height: 300
    property string mode: "week"
    property var asked: []
    property string kept: "Dark"

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function find(item, match) {
        if (match(item)) return item
        for (const child of item.children) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }
    function option(control, text) { return find(control, i => i.text === text && i.clicked !== undefined) }
    function click(control, text) {
        const item = option(control, text)
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    readonly property Item views: find(bar, i => i.objectName === "calendarViewMode")
    TestEvent { id: events }

    CalendarToolbar {
        id: bar
        width: 1200
        compact: false
        pageWidth: 1200
        gutter: 16
        viewMode: test.mode
        title: new Date(2026, 10, 11)
        rangeStart: new Date(2026, 10, 9)
        onViewRequested: mode => { test.asked.push(mode); test.mode = mode }
    }
    Segmented { id: refused; y: 100; label: "Theme"; options: ["System", "Dark", "Light"]; value: test.kept }

    StepDriver {
        id: driver
        steps: [
            { what: "a click chooses Month", until: () => test.option(test.views, "Month").width > 0, then: () => test.click(test.views, "Month") },
            { what: "the switch shows Month", until: () => test.mode === "month",
              then: () => {
                  test.check(test.views.value === "month", "after the click the switch shows " + test.views.value)
                  test.mode = "week"
                  test.check(test.views.value === "week", "the page went to the week, and the switch shows " + test.views.value)
              } },
            { what: "a click on Month works again", then: () => {
                  test.click(test.views, "Month")
                  test.check(test.asked.join() === "month,month", "the clicks asked for " + test.asked.join())
                  test.check(test.mode === "month" && test.views.value === "month", "the page shows " + test.mode + ", the switch " + test.views.value)
              } },
            { what: "a pick that the owner does not take", then: () => {
                  test.click(refused, "Light")
                  test.check(refused.value === "Dark", "the owner kept Dark, and the control shows " + refused.value)
                  test.kept = "System"
                  test.check(refused.value === "System", "the owner went to System, and the control shows " + refused.value)
              } }
        ]
    }
}
