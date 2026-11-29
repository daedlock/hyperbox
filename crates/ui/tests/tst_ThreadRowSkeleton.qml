import QtQuick
import Hyperbox.Ui
import "support"

// Compare against populated rows at the same pane width. Change density while the
// other pane is still loading, then let mail arrive in that pane.
Item {
    id: test
    readonly property bool busy: driver.busy
    property string density: "compact"
    property int paneWidth: 360
    property bool arrived: false
    ListModel {
        id: mail
        ListElement { from: "Lina"; subject: "Flight"; time: "09:41" }
        ListElement { from: "Omar"; subject: "Lunch"; time: "Tue" }
        ListElement { from: "Nour"; subject: "Letter"; time: "Wed" }
    }
    Row {
        ListPane {
            id: waiting
            width: test.paneWidth
            height: 380
            density: test.density
            model: test.arrived ? mail : null
            loading: !test.arrived
        }
        ListPane {
            id: filled
            width: test.paneWidth
            height: 380
            density: test.density
            model: mail
        }
    }
    function find(item, matches) {
        if (matches(item)) return item
        for (const child of item.children) {
            const hit = find(child, matches)
            if (hit) return hit
        }
        return null
    }
    function check(ok, description) {
        if (!ok) console.error("FAIL: " + density + " " + paneWidth + "px: " + description)
    }
    function close(a, b) { return Math.abs(a - b) <= 1 }
    function compareCell(pill, text, a, b, name) {
        const p = pill.mapToItem(a, 0, pill.height / 2)
        const t = text.mapToItem(b, 0, text.height / 2)
        check(close(p.x, t.x) && close(p.y, t.y), name + " " + p + " vs " + t)
    }
    function compare() {
        const skeleton = find(waiting, c => c instanceof ThreadRowSkeleton)
        const placeholders = skeleton.children.filter(c => c instanceof ThreadRowLayout)
        const comfortable = density === "comfortable"
        for (let i = 0; i < 3; i++) {
            const a = placeholders[i], b = filled.listView.itemAtIndex(i)
            check(a.width === b.width && a.height === b.height, "row " + i + " dimensions")
            const y = a.mapToItem(waiting, 0, 0).y, realY = b.mapToItem(filled, 0, 0).y
            check(y === realY, "row " + i + " starts at " + y + " vs " + realY)
            compareCell(a.senderItems[0].children[0], b.senderItems[0], a, b, "sender")
            compareCell(a.subjectItems[0].children[0], b.subjectItems[2], a, b, "subject")
            compareCell(a.metaItems[1].children[0], Array.from(b.metaItems).find(c => c instanceof MailTimestamp), a, b, "time")
            const size = comfortable ? 32 : 20
            const circle = find(a, c => c.visible && c.width === size && c.radius === size / 2)
            const avatar = find(b, c => c instanceof Avatar && c.visible)
            check(!!circle && !!avatar && avatar.size === size, "avatar density")
            if (circle && avatar) {
                check(circle.mapToItem(a, 0, 0).x === avatar.mapToItem(b, 0, 0).x &&
                      circle.mapToItem(a, 0, 0).y === avatar.mapToItem(b, 0, 0).y &&
                      circle.width === avatar.width && circle.height === avatar.height, "avatar bounds")
            }
        }
    }
    // The old limit was for the whole test, not for each step.
    Timer { interval: 4000; running: true; onTriggered: if (driver.busy) driver.fail("row geometry stalled") }
    function skeletonReady() { return waiting.showsSkeleton && filled.listView.itemAtIndex(2) }
    StepDriver {
        id: driver
        interval: 60
        timeout: 4000
        steps: [
            { what: "compact skeleton rows match", until: () => test.skeletonReady(),
              then: () => {
                  test.compare()
                  test.density = "comfortable"
              } },
            { what: "comfortable skeleton rows match", until: () => test.skeletonReady(),
              then: () => {
                  test.compare()
                  test.paneWidth = 520
              } },
            { what: "wide comfortable skeleton rows match", until: () => test.skeletonReady(),
              then: () => {
                  test.compare()
                  test.density = "compact"
              } },
            { what: "wide compact skeleton rows match", until: () => test.skeletonReady(),
              then: () => {
                  test.compare()
                  test.arrived = true
              } },
            { what: "the mail arrives", until: () => !waiting.showsSkeleton && waiting.listView.itemAtIndex(2),
              then: () => test.check(waiting.listView.itemAtIndex(2).height === Theme.rowCompact, "loaded row density") },
        ]
    }
}
