import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

Item {
    id: test
    readonly property bool busy: driver.busy
    property real first: -1
    property real digest: -1
    AppShell { id: shell; width: parent.width; height: parent.height; commandCenter: commands }
    CommandCenter { id: commands; sources: shell.commandSources; keysEnabled: shell.paletteKeys }
    // As Main wires it: the side buttons go to the mail.
    NavRouter { anchors.fill: parent; z: 10; surface: shell }

    function find(item, matches) {
        if (!item || !item.visible) return null
        if (matches(item)) return item
        for (const child of item.children) {
            const hit = find(child, matches)
            if (hit) return hit
        }
        return null
    }
    function click(item, button = Qt.LeftButton) {
        const p = item.mapToItem(null, item.width / 2, Math.min(32, item.height / 2))
        WheelInput.click(p.x, p.y, button)
    }
    function side(button) { click(shell, button) }
    function row(subject) {
        return find(shell.listPane, item => item.subject === subject && item.clicked !== undefined)
    }
    function html() {
        return find(shell.readerPane, item => item.pageHeight !== undefined && item.ready === true)
    }
    function check(ok, message) { if (!ok) console.error("FAIL: " + message) }

    StepDriver {
        id: driver
        interval: 30
        timeout: 4000
        steps: [
            { what: "the digest row shows", until: () => shell.thread && row("Your weekly digest"), then: () => {
                first = shell.currentThread
                click(row("Your weekly digest"))
            } },
            { what: "the digest opens", until: () => shell.thread?.subject === "Your weekly digest" && html(), then: () => {
                digest = shell.currentThread
                click(html(), Qt.BackButton)
            } },
            { what: "Back returns to the first thread", until: () => shell.currentThread === first, then: () => {
                shell.width = 600
                side(Qt.ForwardButton)
            } },
            { what: "Forward opens the digest on the compact reader page", until: () => shell.page === 2 && shell.currentThread === digest, then: () => {
                shell.width = 1280
                side(Qt.BackButton)
            } },
            { what: "Back returns to the first thread on a wide window", until: () => shell.currentThread === first, then: () => side(Qt.ForwardButton) },
            { what: "Forward opens the digest again", until: () => shell.currentThread === digest, then: () => shell.goHere("starred") },
            { what: "the starred mailbox opens", until: () => shell.mailbox === "starred" && !shell.pickFirst, then: () => side(Qt.BackButton) },
            { what: "Back returns to the inbox and the digest", until: () => shell.mailbox === "inbox" && shell.currentThread === digest, then: () => {
                click(row("Flight change for Friday"))
            } },
            { what: "the flight thread opens", until: () => shell.currentThread === first && shell.mailbox === "inbox", then: () => {
                side(Qt.ForwardButton)
                check(shell.mailbox === "inbox" && shell.currentThread === first, "new wide selection clears Forward")
                click(row("Your weekly digest"))
            } },
            { what: "the digest opens with its page", until: () => shell.currentThread === digest && html(), then: () => {
                shell.width = 600
            } },
            { what: "the compact reader page shows", until: () => shell.page === 2 && html(), then: () => click(html(), Qt.BackButton) },
            { what: "Back goes to the compact list", until: () => shell.page === 1, then: () => {
                shell.width = 1280
                shell.width = 600
                check(shell.page === 1, "a resize keeps the compact list and its Forward entry")
                side(Qt.BackButton)
            } },
            { what: "Back goes to the Mailboxes page", until: () => shell.page === 0, then: () => {
                side(Qt.BackButton)
            } },
            { what: "Back opens the first thread on the reader page", until: () => shell.page === 2 && shell.currentThread === first, then: () => side(Qt.ForwardButton) },
            { what: "Forward goes to the Mailboxes page", until: () => shell.page === 0, then: () => side(Qt.ForwardButton) },
            { what: "Forward goes to the list", until: () => shell.page === 1, then: () => {
                shell.listPane.currentIndex = 0
                side(Qt.ForwardButton)
            } },
            { what: "Forward opens the digest", until: () => shell.page === 2 && shell.currentThread === digest, then: () => {
                side(Qt.ForwardButton)
                check(shell.page === 2, "Forward stops at the reader")
                click(find(shell.readerPane, item => item.text === "Back to list" && item.clicked !== undefined))
            } },
            { what: "Back to list goes to the list", until: () => shell.page === 1, then: () => {
                click(row("Flight change for Friday"))
            } },
            { what: "the flight thread opens on the reader page", until: () => shell.page === 2 && shell.currentThread === first, then: () => {
                side(Qt.ForwardButton)
                check(shell.currentThread === first, "opening another thread clears Forward")
                shell.openCommandPalette()
                side(Qt.BackButton)
                check(shell.page === 2, "Back leaves the mail behind the palette alone")
            } },
        ]
    }
}
