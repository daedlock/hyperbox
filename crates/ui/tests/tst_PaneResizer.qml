import QtQuick
import Hyperbox.Ui

// Run by crates/app/tests/qml.rs. The list's resize handle: arrow steps, limits, reset, and the
// list following its chosen width.
Item {
    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function find(item, test) {
        for (const child of item.children) {
            if (test(child)) return child
            const found = find(child, test)
            if (found) return found
        }
        return null
    }

    Item {
        id: host
        width: 1400
        height: 600
        AppFrame {
            anchors.fill: parent
            Rail {}
            ListPane { id: list; resizable: true; title: "Unified Inbox" }
            ReaderPane {}
        }
    }

    Timer {
        running: true
        interval: 50
        onTriggered: {
            const handle = find(list, c => c.moveTo !== undefined && c.reset !== undefined)
            check(handle !== null && handle.visible, "a resizable list shows its handle")
            check(handle.Accessible.role === Accessible.Separator, "the handle is a separator for screen readers")
            const tip = Array.from(handle.data).find(k => k.kbd !== undefined && k.delay !== undefined)
            check(tip.kbd === "Left Right", "the tooltip names the keys as words")
            tip.delay = 0
            tip.open()
            tipPlace.start()
            check(list.width === Theme.listWidth, "the list starts at list-width")

            handle.moveTo(list.width + handle.step)
            check(list.paneWidth === Theme.listWidth + 16, "Right makes the chosen width 16 px wider, got " + list.paneWidth)
            afterLayout.start()
        }
    }

    // Layouts update on the next polish pass, so the rendered width is checked a moment later.
    Timer {
        id: afterLayout
        interval: 50
        onTriggered: {
            check(list.width === Theme.listWidth + 16, "the list follows its chosen width, got " + list.width)
            const handle = find(list, c => c.moveTo !== undefined && c.reset !== undefined)
            handle.moveTo(10000)
            check(list.paneWidth === Theme.listWidthMax, "the width stops at list-width-max, got " + list.paneWidth)
            handle.moveTo(0)
            check(list.paneWidth === Theme.listWidthMin, "the width stops at list-width-min, got " + list.paneWidth)
            handle.reset()
            check(list.paneWidth === Theme.listWidth, "reset returns to list-width, got " + list.paneWidth)

            // A narrow window: 1100 − 52 − 600 leaves the list 448 px. A move to 600 must store 448.
            host.width = 1100
            handle.moveTo(Theme.listWidthMax)
            afterSettle.start()
        }
    }

    // A Popup takes its place when it opens: checked a moment later.
    Timer {
        id: tipPlace
        interval: 50
        onTriggered: {
            const handle = find(list, c => c.moveTo !== undefined && c.reset !== undefined)
            const tip = Array.from(handle.data).find(k => k.kbd !== undefined && k.delay !== undefined)
            check(tip.x === 5 + Theme.space2, "the tooltip is 8 px from the visible line, got x " + tip.x)
            check(Math.abs(tip.y + tip.height / 2 - handle.height / 2) <= 1, "without a pointer it is centered on the handle, got y " + tip.y)
            tip.close()
        }
    }

    Timer {
        id: afterSettle
        interval: 200
        onTriggered: {
            check(list.width === 1100 - Theme.railWidth - Theme.readerWidthMin, "the list shows what fits, got " + list.width)
            check(list.paneWidth === list.width, "the stored width snaps to the width on screen, got " + list.paneWidth)
        }
    }
}
