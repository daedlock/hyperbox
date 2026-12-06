// env: HYPERBOX_DEMO_STATE=paged
import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// A real first-sync page arrives. The footer keeps the saved count through list resizes.
Item {
    id: test
    readonly property bool busy: driver.busy

    readonly property var list: shell.listPane

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }

    Item {
        id: frame
        width: 1280
        height: 4000
        AppShell { id: shell; anchors.fill: parent }
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            // The paged demo answers the Inbox refresh after 1.5 s, and the account's first page 1.5 s
            // after it (an account runs one operation at a time): about 3.3 s in all.
            { what: "a first sync page arrives", timeout: 6000, until: () => shell.firstSyncs.length && shell.threads.threadCount > 0 && test.list.syncActivities.some(a => a.detail.includes("30")),
              then: () => {
                  check(shell.banner.parent.height === 0, "the header stays closed in a tall list")
                  check(test.list.syncActivities.some(a => a.name === shell.firstSyncs[0].name && a.detail.includes("30") && a.detail.includes("message")), "saved count belongs to its account")
                  check(test.list.footerStart === "Syncing…", "footer keeps its short label")
                  check(/threads so far$/.test(test.list.footerEnd), "the visible thread count is separate")
                  frame.height = 800
              } },
            { what: "progress stays in the footer in a shorter list", until: () => shell.height === 800,
              then: () => {
                  check(shell.banner.parent.height === 0 && test.list.syncActivities.length > 0, "resizing does not add a card")
              } },
        ]
    }
}
