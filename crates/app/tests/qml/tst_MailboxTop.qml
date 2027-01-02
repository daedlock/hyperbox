// env: HYPERBOX_DEMO_COPIES=40
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Another mailbox shows its newest thread at the top of the list and in the reader, also when the
// list was scrolled far down in the last mailbox and the two have threads in common.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 1440
    height: 900

    RailedShell { id: window; anchors.fill: parent }
    readonly property var shell: window.shell
    readonly property var view: shell.listPane.listView
    readonly property real first: shell.nav.accounts[0]?.id ?? -1

    function scrollDown() { view.contentY = view.originY + view.contentHeight - view.height }
    function atTop() {
        const top = view.itemAtIndex(0)
        return shell.localRead && view.count >= 50 && view.currentIndex === 0 && shell.threadShown === shell.threads.threadId(0)
            && top !== null && Math.round(top.y - view.contentY) === view.topMargin
    }

    StepDriver {
        id: driver
        steps: [
            { what: "the inbox is in", until: () => shell.threads.threadCount === 640 && shell.thread !== null, then: () => { scrollDown(); shell.go(first, "sent", "") } },
            { what: "Sent starts at its top", until: () => shell.mailbox === "sent" && atTop(), then: () => { scrollDown(); shell.go(-1, "inbox", "") } },
            { what: "the inbox starts at its top", until: () => shell.mailbox === "inbox" && atTop() }
        ]
    }
}
