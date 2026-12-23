// env: HYPERBOX_DEMO_STATE=older
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Older mail at the list's end (old-mail.md O2–O6),
// with real input: wheel notches through Qt's platform path (WheelInput) scroll the Unified
// Inbox to its end; the older pages load with skeleton rows; the first server page of each
// account fails once ("Older Work mail did not load." · Try again) and the rows that came
// stay; a click on "Try again" loads it; the list ends with "No older mail.".
Item {
    id: test
    width: 1280
    height: 800
    readonly property bool busy: driver.busy
    // The host's time limit: about 6 s on a desktop, over 15 s on the CI runner's slower cores.
    readonly property int timeout: 45000

    AppShell { id: shell; anchors.fill: parent }
    TestEvent { id: events }

    readonly property var list: shell.listPane.listView
    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function find(item, match) {
        for (const c of item.children) {
            if (match(c)) return c
            const found = find(c, match)
            if (found) return found
        }
        return null
    }
    function named(name) { return find(list, c => c.objectName === name) }
    function lineText() { return named("listEndLine")?.Accessible.name ?? "" }
    // Mouse wheel notches over the list, as the platform sends them: towards the end.
    function scrollDown() {
        const p = list.mapToItem(null, list.width / 2, list.height / 2)
        for (let i = 0; i < 10; i++) WheelInput.send(p.x, p.y, 0, -120, Qt.NoScrollPhase, false)
    }
    function state() { return shell.listEnd.state ?? "" }

    property int rowsAtError: 0
    property bool sawSkeleton: false
    property bool sawError: false

    // The skeleton rows show only while a page loads: look for them on each tick.
    Timer {
        interval: 50
        repeat: true
        running: test.busy
        onTriggered: if (test.named("listEndSkeleton")?.shown) test.sawSkeleton = true
    }

    // Each step waits until `until` holds, then runs `then`; a step that waits too long fails.
    StepDriver {
        id: driver
        interval: 50
        timeout: 20000
        steps: [
            { what: "the first rows", until: () => list.count > 20, then: () => scrollDown() },
            { what: "an older server page fails", until: () => { if (test.state() !== "error") scrollDown(); return test.state() === "error" && lineText() !== "" },
              then: () => {
                  test.sawError = true
                  test.rowsAtError = list.count
                  check(test.sawSkeleton, "skeleton rows showed while older mail loaded")
                  check(/^Older .+ mail did not load\.$/.test(lineText()), "the line names the account: " + lineText())
                  check(list.count > 50, "the rows that came stay: " + list.count)
                  const link = test.named("listEndAction")
                  check(link && link.visible && link.text === "Try again", "the line offers Try again")
                  list.positionViewAtEnd()
              } },
            { what: "Try again on screen", until: () => { const l = named("listEndAction"); return l && l.visible && l.width > 0 },
              then: () => {
                  const link = named("listEndAction")
                  events.mouseClick(link, link.width / 2, link.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "the end of the mail", until: () => {
                  if (test.state() === "error") {
                      // The rows that Try again loaded push the next account's line below the
                      // view: bring it back before the click, or the click lands on nothing.
                      if (!list.atYEnd) list.positionViewAtEnd()
                      const link = named("listEndAction")
                      if (link?.visible && list.atYEnd) events.mouseClick(link, link.width / 2, link.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
                  } else if (test.state() !== "end") scrollDown()
                  return test.state() === "end" && lineText() !== ""
              },
              then: () => {
                  check(lineText() === "No older mail.", "the Unified Inbox end line: " + lineText())
                  check(list.count > test.rowsAtError, "Try again loaded older rows: " + test.rowsAtError + " → " + list.count)
              } },
        ]
    }
}
