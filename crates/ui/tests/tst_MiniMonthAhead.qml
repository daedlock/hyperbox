import QtQuick
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. At rest the mini month holds the months before and after the one
// on the screen, built, and a month step shows that page: building 42 days took about 2 ms of the
// month step (M17).
Item {
    width: 260
    height: 240
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function key(d) { return Qt.formatDate(d, "yyyy-MM") }
    // The hidden page that holds `month`, or null.
    function holder(month) {
        for (const page of mini.front.parent.children)
            if (page !== mini.front && page.month !== undefined && key(page.month) === key(month)) return page
        return null
    }

    CalendarMiniMonth {
        id: mini
        width: 260
        month: new Date(2026, 10, 1, 12)
        today: new Date(2026, 10, 12, 12)
        firstDay: 1
        busy: (date, day) => 4
    }
    property var ready: null

    StepDriver {
        id: driver
        steps: [
            { what: "the months beside are built at rest",
              until: () => holder(new Date(2026, 9, 1, 12)) && holder(new Date(2026, 11, 1, 12)),
              then: () => {
                  // The page on the screen shows its busy dots: 4 events are 2 dots.
                  const dots = mini.front.dots.children[0]?.children[0]?.children ?? []
                  check(dots.filter(d => d.visible && d.width === 2).length === 2, "a busy day shows its dots: " + dots.filter(d => d.visible && d.width === 2).length)
                  ready = holder(new Date(2026, 11, 1, 12))
                  mini.month = new Date(2026, 11, 1, 12)
                  check(mini.front === ready, "the step shows the page built for December")
              } },
            { what: "after the step, the next months are built again",
              until: () => holder(new Date(2026, 10, 1, 12)) && holder(new Date(2027, 0, 1, 12)) },
        ]
    }
}
