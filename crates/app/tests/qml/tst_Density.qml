import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The list density (HB-097): Compact rows are one line, Comfortable
// rows have a larger avatar and a second line. A change keeps the open thread and the top row.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property var view: shell.listPane.listView
    readonly property int openRow: 9
    readonly property int topRow: 5

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function find(item, test) {
        for (const c of item.children) {
            if (test(c)) return c
            const found = find(c, test)
            if (found) return found
        }
        return null
    }
    function label(row, text) {
        return find(row, c => c.text === text && c.style !== undefined && c.visible)
    }
    // Qt can change the delegate height one frame before its nested grid is polished.
    function densitySettled(density) {
        const row = view.itemAtIndex(topRow)
        if (!row) return false
        const sender = label(row, row.from)
        const subject = label(row, row.subject)
        if (!sender || !subject) return false
        const delta = subject.mapToItem(row, 0, 0).y - sender.mapToItem(row, 0, 0).y
        return density === "comfortable" ? delta >= sender.height : Math.abs(delta) < 2
    }
    function subjectAt(i) {
        return shell.threads.data(shell.threads.index(i, 0), 0x0100 + 2)
    }
    function topIndex() {
        return view.indexAt(1, view.contentY + view.topMargin + 1)
    }
    // Checks the rows on screen for the density, and that the open thread and the top row stay.
    function checkRows(density) {
        const comfortable = density === "comfortable"
        const height = comfortable ? Theme.rowComfortable : Theme.rowCompact
        for (let i = topIndex(); i < topIndex() + 3; i++) {
            const row = view.itemAtIndex(i)
            check(row && row.height === height, density + ": row " + i + " is " + height + " px high, got " + (row && row.height))
            if (!row) continue
            // Both densities show the sender's avatar (HB-125): 20 px in Compact, 32 px in Comfortable.
            const avatar = find(row, c => c.initials !== undefined && c.visible)
            const avatarSize = comfortable ? 32 : 20
            check(avatar && avatar.name === row.from && avatar.width === avatarSize,
                  density + ": row " + i + " has the sender's " + avatarSize + " px avatar, got " + (avatar && avatar.width))
            const name = label(row, row.from)
            const subject = label(row, row.subject)
            check(name && subject, density + ": row " + i + " shows its sender and subject")
            if (!name || !subject) continue
            const nameY = name.mapToItem(row, 0, 0).y
            const subjectY = subject.mapToItem(row, 0, 0).y
            check(comfortable ? subjectY >= nameY + name.height : Math.abs(subjectY - nameY) < 2,
                  density + ": row " + i + (comfortable ? " has the subject on a second line" : " is one line")
                  + " (sender at " + nameY + ", subject at " + subjectY + ")")
        }
        check(shell.listPane.currentIndex === openRow, density + ": the open thread stays selected")
        check(shell.thread && shell.thread.subject === subjectAt(openRow),
              density + ": the reader keeps the open thread")
        check(topIndex() === topRow, density + ": the top row stays " + topRow + ", got " + topIndex())
    }

    // Short, so the list scrolls in both densities.
    Item {
        width: 1280
        height: 420
        AppShell { id: shell; anchors.fill: parent }
    }

    // Each step waits until `until` holds (at most 3 s), then runs `then`.
    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the demo mail is in the list", until: () => shell.threads.threadCount === 16 && view.count === 16,
              then: () => {
                  shell.density = "compact"
                  shell.listPane.currentIndex = openRow
                  view.positionViewAtIndex(topRow, ListView.Beginning)
              } },
            { what: "compact rows", until: () => shell.thread && shell.thread.subject === subjectAt(openRow) && topIndex() === topRow,
              then: () => {
                  checkRows("compact")
                  shell.density = "comfortable"
              } },
            { what: "comfortable rows", until: () => densitySettled("comfortable"),
              then: () => {
                  checkRows("comfortable")
                  shell.density = "compact"
              } },
            { what: "compact rows again", until: () => densitySettled("compact"),
              then: () => checkRows("compact") },
        ]
    }
}
