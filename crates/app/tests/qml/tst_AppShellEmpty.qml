// env: HYPERBOX_DEMO_STATE=empty
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs (HB-079). A sync that finds no mail: the list says "Inbox clear"
// with the time of the sync under the brand's empty box, the reader stays empty, and a real click
// on Compose opens the sheet (artboard InboxClear).
Item {
    id: test
    readonly property bool busy: driver.busy

    readonly property var list: shell.listPane

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function button(item, text) {
        for (const c of item.children) {
            if (c.text === text && c.clicked !== undefined) return c
            const found = button(c, text)
            if (found) return found
        }
        return null
    }
    function emptyState() {
        const loader = list.listView.children.find(c => c.item && c.item.title !== undefined)
        return loader ? loader.item : null
    }
    TestEvent { id: events }

    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the inbox is clear", until: () => MailService.status === "Synced just now" && test.emptyState() !== null,
              then: () => {
                  const empty = test.emptyState()
                  check(empty.title === "Inbox clear", "the title is Inbox clear, got " + empty.title)
                  const box = empty.contentItem.children[0]
                  check(empty.emptyBox && box.visible && box.status === Image.Ready, "the brand's empty box shows (Hyperbox Brand hand-off)")
                  check(/^Nothing new since \d\d:\d\d\. New mail will show up here\.$/.test(empty.body), "the body says since when, got " + empty.body)
                  check(test.list.footerStart === "Synced just now" && test.list.footerEnd === "0 threads", "the footer: Synced just now, 0 threads")
                  check(!shell.banner.visible && !test.list.syncActivities.length && !test.list.showsSkeleton, "no banner, progress or skeleton")
                  check(!shell.pickPane.visible, "the reader stays empty (artboard InboxClear)")
                  const compose = test.button(empty, "Compose")
                  check(compose !== null, "the empty state has Compose")
                  events.mouseClick(compose, compose.width / 2, compose.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "Compose opens the sheet", until: () => shell.compose.sheet.visible,
              then: () => shell.compose.sheet.close() },
            // The window must not close while the sheet is open or fades out (HB-141).
            { what: "the sheet closes", until: () => !shell.compose.sheet.visible },
        ]
    }
}
