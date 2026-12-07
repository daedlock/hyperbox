import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The Inbox screen on the mail engine: the newest thread opens,
// selecting a row opens it, and actions change the list at once (local-first).
Item {
    id: test
    readonly property bool busy: driver.busy
    TestEvent { id: events }

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    // The reader's MessageCard for message `index` of the open thread.
    function card(item, index) {
        for (const c of item.children) {
            if (c.expandClicked !== undefined && c.from === shell.messages[index].from
                    && c.time === Format.displayTime(shell.messages[index].date)) return c
            const found = card(c, index)
            if (found) return found
        }
        return null
    }
    function row(subject) {
        for (let i = 0; i < shell.threads.threadCount; i++)
            if (shell.threads.data(shell.threads.index(i, 0), 0x0100 + 2) === subject) return i
        return -1
    }

    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    // Each step waits until `until` holds (at most 3 s), then runs `then`.
    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the first thread opens", until: () => shell.thread?.subject === "Flight change for Friday"
                  && card(shell, 0)?.width > 0 && card(shell, 1)?.y > card(shell, 0).y,
              then: () => {
                  check(shell.messages.length === 3, "three messages in the reader")
                  check(shell.messages[2].to_line === "to you, Omar", "to you, Omar")
                  check(shell.messages[1].from === "You", "your own message says You")
                  check(shell.thread.folders.join() === "Inbox,Travel", "Folder chips: Inbox, Travel")
                  const first = card(shell, 0)
                  check(first && first.collapsed, "an older read message is collapsed")
                  check(!card(shell, 2).collapsed, "the newest message is open")
                  events.mouseClick(first, first.width / 2, first.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "a click on a collapsed message opens it", until: () => !card(shell, 0).collapsed,
              then: () => {
                  const first = card(shell, 0)
                  const toggle = find(first, b => b.clicked !== undefined && b.Accessible.name === "Collapse message from " + first.from)
                  check(!!toggle, "expanded message has a collapse control")
                  if (toggle) {
                      toggle.forceActiveFocus(Qt.TabFocusReason)
                      events.keyClick(Qt.Key_Space, Qt.NoModifier, -1)
                  }
              } },
            { what: "keyboard folds only that message", until: () => card(shell, 0).collapsed,
              then: () => {
                  check(!card(shell, 2).collapsed, "the newest message stays open")
                  const second = shell.listPane.listView.itemAtIndex(1)
                  events.mouseClick(second, second.width / 2, second.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "selecting the second thread opens it", until: () => shell.thread && shell.thread.subject === "Re: March invoice",
              then: () => {} },
            { what: "an open unread thread is read after a moment", until: () => shell.threads.unreadCount === 0,
              then: () => {
                  check(shell.listPane.footerEnd === "16 threads", "the footer counts threads in words, got " + shell.listPane.footerEnd)
                  shell.toggleStar()
              } },
            { what: "S stars the open thread", until: () => shell.messages.some(m => m.starred),
              then: () => {
                  test.archived = row("[hyperbox] Review requested on #12")
                  check(test.archived >= 0, "the Codeyard thread is in the list")
                  shell.threads.archive(shell.threads.threadId(test.archived))
                  check(shell.threads.threadCount === 15 && row("[hyperbox] Review requested on #12") < 0,
                        "archive takes the row out at once (local-first)")
              } },
            { what: "archive takes the thread out of the Unified Inbox", until: () => shell.threads.threadCount === 15 && row("[hyperbox] Review requested on #12") < 0,
              then: () => {
                  check(shell.thread.subject === "Re: March invoice", "the open thread stays open")
                  // Archive the open thread with the real toolbar button.
                  const i = shell.listPane.currentIndex
                  test.archived = shell.currentThread
                  test.next = shell.threads.data(shell.threads.index(i + 1, 0), 0x0100 + 2)
                  test.clickedAt = Date.now()
                  find(shell.readerPane.toolbar, b => b.text === "Archive" && b.clicked !== undefined).clicked()
              } },
            { what: "archiving the open thread opens the next older one (triage.md T1)",
              until: () => shell.thread !== null && shell.thread.subject === test.next,
              then: () => {
                  check(shell.threads.rowOf(test.archived) < 0, "the archived row leaves the list when the action completes")
                  check(Date.now() - test.clickedAt < 250, "the next thread shows within 250 ms, took " + (Date.now() - test.clickedAt))
                  check(shell.threadShown === shell.currentThread && shell.currentThread !== test.archived,
                        "the reader never shows the archived thread")
                  check(shell.listPane.listView.activeFocus, "the keyboard focus stays in the list")
                  check(shell.readerPane.following, "the reader follows the new thread's newest message")
                  shell.listPane.search.text = "receipt"
              } },
            { what: "a search shows its results", until: () => shell.threads.searching && shell.threads.threadCount === 1,
              then: () => {
                  check(shell.listPane.title === "Search" && shell.listPane.meta === "1 result", "title Search, meta 1 result")
                  check(shell.listPane.footerStart === "Searched this computer", "the footer says where it searched")
                  check(row("Your receipt from Flyrail") === 0, "the Ledgerly receipt matches")
                  shell.listPane.search.text = "from:ledgerly "
              } },
            { what: "an operator becomes a chip", until: () => shell.listPane.search.chips.length === 1 && shell.listPane.search.text === "",
              then: () => {
                  check(shell.listPane.search.chips[0] === "from:ledgerly", "the chip is from:ledgerly")
                  shell.listPane.search.text = "zzqqxx"
              } },
            { what: "no match shows the empty state", until: () => shell.threads.searching && shell.threads.threadCount === 0
                  && shell.listPane.listView.children.some(c => c.item && c.item.title === "No mail matches"),
              then: () => {
                  shell.listPane.search.text = ""
                  shell.listPane.search.chips = []
              } },
            { what: "clearing the search shows the Unified Inbox again", until: () => !shell.threads.searching && shell.threads.threadCount === 14,
              then: () => {
                  check(shell.listPane.title === "Unified Inbox", "the title is Unified Inbox again")
                  shell.listPane.search.input.forceActiveFocus()
                  shell.listPane.listView.itemAtIndex(2).clicked()
              } },
            { what: "a click on a row moves the focus out of search", until: () => shell.listPane.listView.activeFocus,
              then: () => {
                  check(!shell.listPane.search.input.activeFocus, "the search field lost focus")
                  MailService.notice("The server refused the change.")
              } },
            { what: "a refused action shows a toast", until: () => shell.toast.visible,
              then: () => { check(shell.toast.message === "The server refused the change.", "the toast says what the engine said")
                           check(shell.toast.error, "a refused action is an error toast") } },
            // The test must not end while a popup is open.
            { what: "the toast closes", then: () => shell.toast.dismiss() },
            { what: "the toast is closed", until: () => !shell.toast.visible },
        ]
    }
    property real archived: -1
    property string next
    property real clickedAt: 0
    // The first item under `item` for which `test` is true.
    function find(item, test) {
        for (const c of item.children) {
            if (test(c)) return c
            const found = find(c, test)
            if (found) return found
        }
        return null
    }
}
