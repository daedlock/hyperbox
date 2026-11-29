import QtQuick
import QtTest
import QtQuick.Templates as T
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The Outbox (compose.md C12–C15, artboard Outbox) with real
// clicks: a sent message waits in the Outbox, the sidebar shows the Outbox while it has mail, its
// list names the recipients, the reader shows the message, and "Delete draft" discards it with
// Undo; the empty Outbox gives way to the Unified Inbox.
Item {
    id: test
    readonly property bool busy: driver.busy
    property real outboxId: -1

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function control(item, text) {
        for (const c of item.children) {
            if (!c.visible || c.opacity === 0) continue
            if (c.text === text && c.clicked !== undefined) return c
            const found = control(c, text)
            if (found) return found
        }
        return null
    }
    function click(item) {
        check(item !== null, "a control to click")
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    TestEvent { id: events }

    AppShell {
        id: shell
        width: 1280
        height: 800
        Component.onCompleted: { sidebarExpanded = true; openAccounts = {} }
    }

    Connections {
        target: Composer
        function onSent(key, id) {
            if (key !== 91) return
            test.outboxId = id
            // Hold the undo window, so the message waits while the test looks at it.
            Composer.setUndoHeld(id, true)
        }
    }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "the Unified Inbox", until: () => shell.threads.threadCount === 16,
              then: () => {
                  check(test.control(shell, "Outbox") === null, "no Outbox while it is empty")
                  Composer.send(91, JSON.stringify({
                      kind: "new", message: -1, account: shell.accounts[0].id,
                      recipients: [{ name: "Lina Haddad", email: "lina@example.com", field: "to", invalid: false }],
                      subject: "Car for Friday", text: "Booked the car for 10."
                  }))
              } },
            { what: "the Outbox shows in the sidebar", until: () => test.outboxId >= 0 && test.control(shell, "Outbox")?.count === 1,
              then: () => test.click(test.control(shell, "Outbox")) },
            { what: "the Outbox list and reader", until: () => shell.outboxView && shell.listPane.listView.count === 1 && shell.outboxReader.body !== null,
              then: () => {
                  const row = shell.listPane.listView.itemAtIndex(0)
                  check(row.from === "To Lina Haddad" && row.subject === "Car for Friday", "the row names the recipient, got " + row.from)
                  check(shell.listPane.title === "Outbox", "the title, got " + shell.listPane.title)
                  check(shell.listPane.footerEnd === "1 waiting", "the footer, got " + shell.listPane.footerEnd)
                  check(shell.outboxReader.body.text.includes("Booked the car for 10."), "the reader shows the message")
                  check(test.control(shell.outboxReader, "Archive") === null, "no thread actions in the Outbox")
                  check(test.control(shell.outboxReader, "More actions") === null && test.control(shell.outboxReader, "Reply") === null, "the message has no actions of its own")
                  test.click(test.control(shell.outboxReader, "Delete draft"))
              } },
            { what: "Delete draft discards it, with Undo", until: () => shell.compose.toast.visible && shell.compose.toast.message === "Draft discarded",
              then: () => check(shell.compose.toast.action === "Undo", "the toast offers Undo") },
            { what: "the empty Outbox gives way to the Unified Inbox",
              until: () => !shell.outboxView && shell.mailbox === "inbox" && test.control(shell, "Outbox") === null,
              then: () => shell.compose.toast.close() },
        ]
    }
}
