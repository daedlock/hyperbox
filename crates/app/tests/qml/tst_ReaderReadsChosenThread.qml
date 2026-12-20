import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. An unread thread is marked read only after the person chose it
// in the list or used it in the reader, with real clicks, keys and the wheel. A thread that
// Hyperbox opens by itself (the first load, a mailbox change, after an archive, for an agent)
// stays unread while it only shows, and one the person marked unread stays unread.
Item {
    id: test
    readonly property bool busy: driver.busy
    // The read delay passes many times: longer than the 15 s the host gives a test.
    readonly property int timeout: 45000
    readonly property var view: shell.listPane.listView
    width: 1280
    height: 800
    property real first: -1
    property real second: -1

    TestEvent { id: input }
    AppShell { id: shell; anchors.fill: parent }

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function click(item, x = item.width / 2, y = item.height / 2, button = Qt.LeftButton) {
        input.mouseClick(item, x, y, button, Qt.NoModifier, -1)
    }
    function scroll(item) { input.mouseWheel(item, 100, 40, Qt.NoButton, Qt.NoModifier, 0, -120, -1) }
    function key(value, modifiers = Qt.NoModifier) { input.keyClick(value, modifiers, -1) }
    function find(item, predicate) {
        if (!item || !item.visible) return null
        if (predicate(item)) return item
        for (const child of item.children) {
            const result = find(child, predicate)
            if (result) return result
        }
        return null
    }
    // The context menu's item `id`, while the menu shows.
    function choice(id) {
        const menu = shell.readerActions.menu
        for (let i = 0; menu.visible && i < menu.count; i++)
            if (menu.itemAt(i).entry?.id === id) return menu.itemAt(i)
        return null
    }
    function card() { return find(shell, c => c.messageStackCard === true) }
    function unread(thread) { return view.itemAtIndex(shell.threads.rowOf(thread))?.unread }
    function shows(thread) { return shell.currentThread === thread && shell.threadShown === thread && shell.thread !== null }

    // The thread shows for longer than the read delay (600 ms) and stays unread; then `then` runs.
    function staysUnread(what, thread, then) {
        return [
            { what: what + ": the thread shows", until: () => shows(thread()) && unread(thread()) === true },
            { what: what + ": the read delay passes", until: () => driver.waited > 900, then: () => {
                check(shows(thread()) && unread(thread()) === true, what + ": the thread stays unread")
                then()
            } },
        ]
    }
    // Another mailbox and back: the Inbox opens its newest thread, unread again.
    function reopen() {
        return [
            { what: "another mailbox", then: () => shell.go(-1, "archive", "") },
            { what: "the other mailbox shows", until: () => shell.mailbox === "archive" && shell.currentThread !== first, then: () => {
                MailService.setUnread(first, true)
                shell.go(-1, "inbox", "")
            } },
        ]
    }
    function isRead(what, thread) { return { what: what, until: () => unread(thread()) === false } }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "the newest thread opens", until: () => shell.thread !== null && shell.threads.threadCount === 16, then: () => {
                first = shell.threads.threadId(0)
                second = shell.threads.threadId(1)
                check(shell.currentThread === first, "the first load opens the newest thread")
                MailService.setUnread(first, true)
            } },
            ...staysUnread("first load", () => first, () => {}),

            ...reopen(),
            ...staysUnread("mailbox change", () => first, () => scroll(card())),
            isRead("a scroll in the reader reads it", () => first),

            // Marked unread by the person: more scrolls and clicks leave it unread.
            { what: "U marks it unread", then: () => { view.forceActiveFocus(); key(Qt.Key_U) } },
            { what: "the thread is unread", until: () => unread(first) === true, then: () => {
                scroll(card())
                click(card(), 100, 4)
            } },
            ...staysUnread("marked unread", () => first, () => click(view.itemAtIndex(0))),
            isRead("a click on its row reads it, also when it is open already", () => first),

            ...reopen(),
            ...staysUnread("before a press", () => first, () => click(card(), 100, 4)),
            isRead("a press in the reader reads it", () => first),

            ...reopen(),
            ...staysUnread("before a star", () => first, () => { view.forceActiveFocus(); shell.toggleStar() }),
            isRead("an action reads it", () => first),

            // A menu with no choice leaves the thread unread, on its message and on its row.
            ...reopen(),
            ...staysUnread("before a menu", () => first, () => click(card(), 100, 4, Qt.RightButton)),
            { what: "the message's menu opens", until: () => choice("reply") !== null },
            ...staysUnread("the message's menu is open", () => first, () => shell.readerActions.menu.close()),
            { what: "it closes", until: () => !shell.readerActions.menu.visible, then: () => {
                const row = view.itemAtIndex(0)
                click(row, row.width / 2, row.height / 2, Qt.RightButton)
            } },
            { what: "the row's menu opens", until: () => choice("reply") !== null },
            ...staysUnread("the row's menu is open", () => first, () => shell.readerActions.menu.close()),
            { what: "the row's menu closes", until: () => !shell.readerActions.menu.visible },
            ...staysUnread("after both menus", () => first, () => {
                const row = view.itemAtIndex(0)
                click(row, row.width / 2, row.height / 2, Qt.RightButton)
            }),
            { what: "the menu opens again, to take the star off", until: () => choice("unstar") !== null, then: () => click(choice("unstar")) },
            isRead("an action from the menu reads it", () => first),

            // An agent shows the thread; a notification click is the person's choice.
            ...reopen(),
            { what: "an agent opens the thread", until: () => shows(first), then: () => shell.openInboxNotification(-1, first, false) },
            ...staysUnread("opened by an agent", () => first, () => shell.openInboxNotification(-1, first, true)),
            isRead("a click on a notification reads it", () => first),

            // E: the next thread opens by itself.
            { what: "archive", then: () => { view.forceActiveFocus(); key(Qt.Key_E) } },
            ...staysUnread("after an archive", () => second, () => key(Qt.Key_R)),
            isRead("a reply reads it", () => second),

            // The keyboard cursor is the person's choice.
            { what: "the reply closes", then: () => { shell.compose.closeReply(); view.forceActiveFocus() } },
            { what: "the next thread is unread", until: () => !shell.compose.replying, then: () => {
                MailService.setUnread(shell.threads.threadId(1), true)
                MailService.setUnread(shell.threads.threadId(2), true)
            } },
            { what: "the arrow key", until: () => view.itemAtIndex(1).unread && view.itemAtIndex(2).unread, then: () => {
                view.forceActiveFocus()
                key(Qt.Key_Down)
            } },
            { what: "the arrow's thread is read", until: () => view.currentIndex === 1 && !view.itemAtIndex(1).unread, then: () => key(Qt.Key_J) },
            { what: "J's thread is read", until: () => view.currentIndex === 2 && !view.itemAtIndex(2).unread },
        ]
    }
}
