// env: HYPERBOX_DEMO_STATE=older
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The Board over Inboxes longer than a page (64 threads in
// Fastmail). The mailbox list hidden behind the board never takes a column's folder: with it, the
// column stopped at its first 50 threads and said that no older mail exists. And Back to the board
// finds a thread that is further down than the first page.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property var shell: workspace.shell
    readonly property var board: shell.board
    readonly property var fastmail: board?.columnList().find(c => c.title === "Fastmail") ?? null
    readonly property var account: shell.nav.accounts.find(a => a.name === "Fastmail")
    property real thread: -1
    property double changed: 0
    // The board's own status said that a column fetches its older mail.
    property bool fetchSaid: false
    Connections {
        target: shell.mailStatus
        function onSyncActivitiesChanged() {
            if (board && shell.mailStatus.syncActivities.some(a => a.name === "Fastmail" && a.detail.includes("Fetching older messages in Inbox"))) test.fetchSaid = true
        }
    }

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function find(item, name) {
        for (const c of item.children) {
            if (c.objectName === name) return c
            const found = find(c, name)
            if (found) return found
        }
        return null
    }
    TestEvent { id: events }
    RailedShell { id: workspace; width: 1440; height: 900 }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the demo is up", until: () => shell.nav.accounts.length === 3 && shell.threads.threadCount > 0,
              then: () => MailService.setAccountUnified(test.account.id, false) },
            { what: "Fastmail is out of the unified mailboxes", until: () => test.account.unified === false,
              then: () => shell.go(-1, "sent", "") },
            { what: "Sent is behind the board", until: () => shell.localRead, then: () => shell.go(-1, "board", "") },
            { what: "Fastmail has a column all the same", until: () => fastmail?.localRead && fastmail.listView.count >= 50,
              then: () => {
                  MailService.setAccountUnified(test.account.id, true)
                  test.changed = Date.now()
              } },
            // The hidden list would read its mailbox again now (at most 230 ms later) and take the folder.
            { what: "Fastmail is in the unified mailboxes again", until: () => test.account.unified === true && Date.now() - test.changed > 600,
              then: () => check(shell.threads.paused, "the list behind the board rests") },
            // This demo's server fails the first older page once: a click on Try again goes on.
            { what: "the column loads its older mail", until: () => {
                  if (fastmail.listView.count === 64) return true
                  fastmail.listView.positionViewAtEnd()
                  const link = find(fastmail, "listEndAction")
                  if (fastmail.end.state === "error" && link?.visible && link.width > 0)
                      events.mouseClick(link, link.width / 2, link.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
                  return false
              },
              then: () => {
                  check(test.fetchSaid, "the board says that Fastmail fetches older mail")
                  fastmail.currentIndex = 60
                  fastmail.threadOpened(60, -1)
              } },
            { what: "a thread below the first page", until: () => shell.thread !== null && shell.readerPane.visible,
              then: () => {
                  test.thread = shell.currentThread
                  shell.go(-1, "starred", "")
              } },
            { what: "another mailbox", until: () => !board && shell.localRead && !shell.threads.paused, then: () => shell.navigateBack() },
            { what: "Back finds it", until: () => shell.readerPane.visible && shell.currentThread === test.thread && fastmail?.currentIndex === 60 },
            { what: "nothing loads any more", until: () => board.columnList().every(c => c.end.state !== "loading" && find(c, "listEndSkeleton")?.status !== Loader.Loading) },
        ]
    }
}
