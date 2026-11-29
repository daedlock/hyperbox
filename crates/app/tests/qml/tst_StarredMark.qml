import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The S key stars the open thread: its row shows the filled yellow
// star, and the reader toolbar's Star is on, filled and yellow (HB-139). S again takes them away.
Item {
    id: test
    readonly property bool busy: driver.busy
    TestEvent { id: events }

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
    // The open thread's row and its star icon.
    function openRow() {
        const list = shell.listPane.listView
        return list.itemAtIndex(list.currentIndex)
    }
    function rowStar() { return find(openRow(), c => c.objectName === "rowStar") }
    function toolbarStar() {
        return find(shell, c => c.clicked !== undefined && c.kbd === "S" && c.active !== undefined && c.visible)
    }
    function headerStar() { return find(shell.readerPane, c => c.objectName === "headerStar") }

    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the first thread opens unstarred", until: () => shell.thread !== null && openRow() !== null && toolbarStar() !== null,
              then: () => {
                  check(!rowStar().visible, "an unstarred row shows no star")
                  check(toolbarStar().icon.name === "star" && !toolbarStar().active, "the toolbar Star is off and outlined")
                  check(!headerStar().visible, "an unstarred thread header shows no star")
                  shell.listPane.listView.forceActiveFocus()
                  events.keyClick(Qt.Key_S, Qt.NoModifier, -1)
              } },
            { what: "S stars the open thread", until: () => shell.messages.some(m => m.starred) && rowStar().visible,
              then: () => {
                  const star = rowStar()
                  check(star.name === "star-fill" && Qt.colorEqual(star.ink, Theme.star), "the row star is filled in Theme.star")
                  const button = toolbarStar()
                  check(button.active && button.icon.name === "star-fill", "the toolbar Star is on and filled")
                  check(button.text === "Unstar", "the toolbar button reads Unstar, got " + button.text)
                  const icon = find(button, c => c.ink !== undefined)
                  check(icon && Qt.colorEqual(icon.ink, Theme.star), "the toolbar star is yellow")
                  check(headerStar().visible, "the thread header shows the star")
                  events.keyClick(Qt.Key_S, Qt.NoModifier, -1)
              } },
            { what: "S again unstars it", until: () => !shell.messages.some(m => m.starred) && !rowStar().visible,
              then: () => {
                  check(toolbarStar().icon.name === "star" && !toolbarStar().active, "the toolbar Star is off again")
                  check(!headerStar().visible, "the header star is gone")
              } },
        ]
    }
}
