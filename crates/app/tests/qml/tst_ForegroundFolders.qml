// env: HYPERBOX_DEMO_STATE=folders
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The account request stays pending for the entire test. Only the selected
// folder can deliver these headers; a second Sent batch arrives on reopening.
Item {
    id: test
    width: 1280
    height: 800
    readonly property bool busy: driver.busy
    property int cachedCount: 0

    AppShell { id: shell; anchors.fill: parent; Component.onCompleted: sidebarExpanded = true }
    TestEvent { id: events }

    function control(item, text) {
        for (const c of item.children) {
            if (!c.visible || c.opacity === 0) continue
            if (c.text === text && c.clicked !== undefined) return c
            const nested = control(c, text)
            if (nested) return nested
        }
        return null
    }
    function click(text) {
        const c = control(shell, text)
        if (!c) return console.error("FAIL: missing sidebar control " + text)
        events.mouseClick(c, c.width / 2, c.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function emptyTitle() {
        const loader = shell.listPane.listView.children.find(c => c.item && c.item.visible && c.item.title !== undefined)
        return loader ? loader.item.title : ""
    }

    StepDriver {
        id: driver
        steps: [
            { what: "open Sent during account sync",
              until: () => shell.nav.accounts.length === 3 && control(shell, "Sent"),
              then: () => click("Sent") },
            { what: "Sent delivers its own rows",
              until: () => shell.mailbox === "sent" && shell.threads.threadCount > 0 && !shell.threads.folderLoading,
              then: () => { test.cachedCount = shell.threads.threadCount; click("Drafts") } },
            { what: "Drafts answers empty during account sync",
              until: () => shell.mailbox === "drafts" && !shell.threads.folderLoading && emptyTitle() === "No drafts",
              then: () => {
                  if (shell.threads.threadCount !== 0 || MailService.status === "Synced just now")
                      console.error("FAIL: Drafts must be empty while the account is still syncing")
                  click("Sent")
              } },
            { what: "cached Sent rows show during refresh",
              until: () => shell.mailbox === "sent" && shell.threads.threadCount === test.cachedCount && shell.threads.folderLoading && shell.listPane.syncActivities.some(a => a.detail.includes("Refreshing Sent")) },
            { what: "reopened Sent receives additional headers",
              until: () => shell.mailbox === "sent" && shell.threads.threadCount > test.cachedCount && !shell.threads.folderLoading,
              then: () => {
                  if (MailService.status === "Synced just now" || shell.threads.folderError || shell.listPane.syncActivities.some(a => a.detail.includes("Refreshing Sent")))
                      console.error("FAIL: the folder refresh must complete independently of account sync")
              } },
        ]
    }
}
