import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. ActionFooter: the note and its mark on the left, the actions on
// the right edge of the page's column (the centered Settings column); a dot for "warn" and "bad", an icon for another mark.
Item {
    id: test
    width: 1200
    height: 200
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const child of item.children ?? []) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }

    ActionFooter {
        id: footer
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        mark: "check"
        note: "Saved on this computer as you go."
        Button { id: back; variant: "ghost"; text: "Back" }
        Button { id: next; variant: "primary"; text: "Continue" }
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the note, its icon, the actions at the column's right edge", then: () => {
                check(footer.height === 60, "60 px high")
                check(!!find(footer, i => i.name === "check"), "the check mark shows")
                const right = next.mapToItem(footer, next.width, 0).x
                const edge = (footer.width + footer.columnWidth) / 2
                check(Math.abs(right - edge) <= 1, "the last action ends at the column's edge: " + right + " (" + edge + ")")
                check(back.mapToItem(footer, 0, 0).x < next.mapToItem(footer, 0, 0).x, "the actions keep their order")
                footer.mark = "warn"
              } },
            { what: "a warning is a dot", then: () => {
                check(!find(footer, i => i.name === "check"), "no icon for a dot mark")
                check(!!find(footer, i => i.width === 6 && i.radius === 3 && i.color === Theme.warning), "a 6 px warning dot")
              } }
        ]
    }
}
