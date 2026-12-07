import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. ThreadListModel shows the Unified Inbox from the store: the demo
// mail arrives through the sync engine, with one role per ThreadRow property.
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }

    ThreadListModel { id: threads }

    Repeater {
        id: rows
        model: threads
        delegate: Item {
            required property real threadId
            required property string senderEmail
            required property real accountId
            required property string from
            required property string subject
            required property real date
            required property int account
            required property int count
            required property bool unread
            required property bool automated
            required property bool attachment
            required property bool checked
        }
    }

    StepDriver {
        id: driver
        steps: [
            { what: "the first sync fills the Unified Inbox", until: () => threads.threadCount >= 16, timeout: 4000,
              then: () => {
                  check(rows.count === 16, "16 demo threads, got " + rows.count)
                  const first = rows.itemAt(0)
                  check(first && first.from === "Lina Haddad" && first.subject === "Flight change for Friday",
                        "the newest thread is Lina's flight change, got " + (first && first.from + " / " + first.subject))
                  check(first && first.account === 1 && first.count === 3 && !first.unread && first.attachment,
                        "first thread: account 1, 3 messages, read, with an attachment")
                  const account = JSON.parse(MailService.accountsJson).find(a => a.id === first?.accountId)
                  check(account?.tone === first?.account && first.senderEmail === "lina.haddad@example.com",
                        "the avatar lookup identifies the displayed sender in the row’s account")
                  check(first && first.date === Date.UTC(2026, 10, 10, 9, 41) / 1000, "first thread at 09:41 on the demo day")
                  check(threads.threadId(0) === first.threadId && threads.threadId(99) === -1, "threadId(row)")
                  const second = rows.itemAt(1)
                  check(second && second.unread && second.attachment && second.account === 2, "second thread: unread, attachment, account 2")
                  check(rows.itemAt(2) && rows.itemAt(2).automated, "third thread (Codeyard) is automated")
                  check(threads.unreadCount === 1, "one unread thread, got " + threads.unreadCount)
              } },
            // The checked role changes through a QList of roles that cxx-qt-lib's C++ fills: a
            // cxx-qt-lib built with other Qt headers than the app crashed here (2026-11-28).
            { what: "checking a thread publishes the selection",
              then: () => {
                  threads.toggleChecked(0)
                  check(threads.checkedCount === 1, "one checked thread, got " + threads.checkedCount)
                  check(rows.itemAt(0).checked && !rows.itemAt(1).checked, "the checked role of the first row only")
                  const ids = JSON.parse(threads.selectionJson).ids
                  check(ids.length === 1 && ids[0] === rows.itemAt(0).threadId, "selectionJson holds the first thread, got " + ids)
                  threads.clearChecked()
                  check(threads.checkedCount === 0 && !rows.itemAt(0).checked, "clearChecked unchecks it")
              } },
        ]
    }
}
