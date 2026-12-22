import QtQuick

// The mail's back and forward: the compact pages, then the mailboxes and threads left on a wide
// screen. NavRouter (side buttons, Alt+Left/Right) and the two-finger swipe (MailSwipe) use it.
QtObject {
    id: nav
    required property Item shell

    // Keep the chosen single pane when a resize briefly shows all three.
    property bool hasCompactPage: false
    property var previous: []
    property var next: []
    readonly property bool available: shell.readingVisible && shell.mailKeys && !shell.sidebarOverlay.visible
        && !shell.listOptions.popover.visible && !shell.messageStack.previewer.visible
        && !shell.compose.quitDialog.visible
    readonly property bool backToParent: shell.compact && shell.page > 0
    readonly property bool canBack: backToParent || previous.length > 0
    readonly property bool canForward: next.length > 0

    function clear() {
        hasCompactPage = false
        previous = []
        next = []
    }

    // A compact page already has a parent. On a wide screen all panes show at once,
    // so save the mailbox and thread that an explicit navigation action leaves.
    function leaving(thread) {
        if (!shell.compact) {
            previous = previous.concat(shell.mailLocation(thread)).slice(-100)
            hasCompactPage = false
        }
        next = []
    }

    function back() {
        if (!canBack) return
        const current = shell.mailLocation()
        current.fromCompactBack = backToParent
        next = next.concat(current)
        if (backToParent) {
            shell.openedThread = -1
            shell.showPage(shell.page - 1)
        } else {
            const target = previous[previous.length - 1]
            previous = previous.slice(0, -1)
            hasCompactPage = true
            shell.restoreLocation(target)
        }
    }

    function forward() {
        if (!next.length) return
        const target = next[next.length - 1]
        next = next.slice(0, -1)
        if (shell.compact && target.fromCompactBack) {
            if (target.page !== 2 || shell.restoreReader(target.thread, target.place)) shell.showPage(target.page)
            return
        }
        previous = previous.concat(shell.mailLocation()).slice(-100)
        hasCompactPage = true
        shell.restoreLocation(target)
    }
}
