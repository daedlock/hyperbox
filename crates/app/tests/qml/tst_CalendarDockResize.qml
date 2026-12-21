// quarantine: it samples the panel's motion in windows of 80 px; on the CI runner's slower cores a frame jumps past one and the step waits until the host's limit
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The calendar follows the docked panel's edge on every frame while it opens or closes, as the
// mail panes do: the grid and its events take the width of that frame, not the end width.
Item {
    id: test
    width: 1400
    height: 900
    readonly property bool busy: driver.busy
    property var block
    property var panel
    property var samples: []

    CalendarWeekPage { id: week; anchors.fill: parent }
    function find(item, predicate) {
        if (!item) return null
        if (predicate(item)) return item
        for (const child of item.children) {
            const match = find(child, predicate)
            if (match) return match
        }
        return null
    }
    function check(value, reason) { if (!value) throw Error(reason) }
    function named(name) { return find(week, i => i.objectName === name) }
    // Mid-motion: the content starts at the panel's painted edge, and the grid and the block are
    // laid out at the content's width of this frame.
    function sample(what) {
        const nav = named("calendarNavigationSurface")
        const content = named("calendarWorkspaceContent")
        const grid = named("calendarWeekTimeGrid")
        const left = content.mapToItem(week, 0, 0).x
        const right = content.mapToItem(week, content.width, 0).x
        const expected = test.panel.rectFor(test.block.occurrence)
        check(left === nav.width, what + ": the content starts at the panel edge (" + left + " vs " + nav.width + ")")
        check(right === week.width - week.islandGap, what + ": the content ends at the window edge")
        check(grid.width === test.panel.width && Math.abs(grid.mapToItem(week, grid.width, 0).x - right) < 0.5,
               what + ": the grid fills the content")
        check(Math.abs(test.block.x - expected.x) < 0.5 && Math.abs(test.block.width - expected.w) < 0.5,
               what + ": the event is placed for this width (" + test.block.x + " vs " + expected.x + ")")
        test.samples.push(grid.width)
    }
    function mid(low, high) {
        const nav = named("calendarNavigationSurface")
        return nav.width > low && nav.width < high
    }
    StepDriver {
        id: driver
        interval: 4
        timeout: 6000
        steps: [
            { what: "the week shows beside the open panel",
              until: () => {
                  test.block = test.find(week, i => i.occurrence?.title === "Product sync" && i.visible)
                  test.panel = test.find(week, i => i.objectName !== undefined && i.rectFor !== undefined && i.front === true)
                  return week.docked && week.sidebarExpanded && week.contentLeft === 240 && !!test.block && !!test.panel
              },
              then: () => {
                  test.sample("open")
                  // The test runner turns motion off; this test samples the motion's frames.
                  Theme.motionScale = 1
                  week.toggleNavigation()
              } },
            { what: "collapse: early frame", layout: false, until: () => test.mid(140, 220), then: () => test.sample("collapse early") },
            { what: "collapse: late frame", layout: false, until: () => test.mid(1, 100), then: () => test.sample("collapse late") },
            { what: "collapsed", until: () => week.contentLeft === 0,
              then: () => { test.sample("collapsed"); week.toggleNavigation() } },
            { what: "expand: early frame", layout: false, until: () => test.mid(1, 100), then: () => test.sample("expand early") },
            { what: "expand: late frame", layout: false, until: () => test.mid(140, 220), then: () => test.sample("expand late") },
            { what: "expanded", until: () => week.contentLeft === 240,
              then: () => {
                  test.sample("expanded")
                  // Each sampled frame had its own width: the layout moved with the panel.
                  const w = test.samples
                  Theme.motionScale = 0
                  check(w[0] < w[1] && w[1] < w[2] && w[2] < w[3] && w[3] > w[4] && w[4] > w[5] && w[5] > w[6],
                         "the grid width follows the panel: " + w.join(", "))
              } },
        ]
    }
}
