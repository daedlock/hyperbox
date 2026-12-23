// env: HYPERBOX_DEMO_STATE=send-reject
import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A reply in a compact window, from the reader page; every send of
// this demo is refused. The person goes back to the list during the countdown: the pill goes with
// the page (the toast's parent is the page that shows) and keeps counting. With the reader page
// gone, the send takes the pill path: the refusal shows as the error pill, "Gmail rejected “x”",
// with Open Outbox and the failed rim, heard once as an alert; Open Outbox opens the Outbox.
Item {
    id: test
    readonly property bool busy: driver.busy
    // The host's own limit: the steps wait for a countdown.
    readonly property int timeout: 60000

    readonly property var compose: shell.compose
    readonly property var sends: compose.sends
    readonly property var reply: compose.replyEditor
    readonly property var toast: compose.toast
    property real key: -1
    property string subject

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    TestEvent { id: events }
    function keyClick(k, modifiers) { events.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    function type(text) { for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1) }
    function click(item) {
        check(!!item, "a control to click")
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function control(item, text) {
        for (const c of item.children) {
            if (!c.visible) continue
            if (c.text === text && c.clicked !== undefined) return c
            const found = control(c, text)
            if (found) return found
        }
        return null
    }
    function record() { return sends.recordFor(test.key) }

    Settings { id: composeFile; location: AppInfo.settingsFile; category: "compose" }
    Item {
        width: 640
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    property var heard: []
    Connections {
        target: test.toast
        function onAnnounced(text) { test.heard = test.heard.concat([text]) }
    }

    StepDriver {
        id: driver
        timeout: 15000
        steps: [
            { what: "a compact window with its list", until: () => shell.compact && shell.threads.threadCount > 0 && compose.accounts.length > 0,
              then: () => {
                  composeFile.setValue("undoSend", 5)
                  shell.listPane.listView.forceActiveFocus()
                  shell.listPane.listView.currentIndex = 0
                  test.keyClick(Qt.Key_Return)
              } },
            { what: "the reader page shows the thread", until: () => shell.page === 2 && shell.thread !== null && compose.message >= 0,
              then: () => test.keyClick(Qt.Key_R) },
            { what: "the reply opens", until: () => compose.replying && reply.editor.activeFocus, then: () => {
                test.type("Sent from the reader page.")
                test.key = compose.replyState.key
                test.subject = compose.replyState.subject
                test.keyClick(Qt.Key_Return, Qt.ControlModifier)
            } },
            { what: "the pill counts down over the reader page", until: () => toast.visible && toast.counting && test.record()?.outbox >= 0 && !compose.replying,
              then: () => {
                  check(toast.parent === shell.readerArea && shell.page === 2, "the pill is over the reader page")
                  test.heard = []
                  shell.showPage(1)
              } },
            { what: "back on the list, the pill goes with the page", until: () => shell.page === 1 && toast.parent === shell.listPane,
              then: () => check(toast.visible && toast.counting, "it keeps counting on the list page") },
            { what: "the refusal shows as the error pill", until: () => toast.visible && toast.error && !compose.stage.pills.busy,
              then: () => {
                  check(toast.message === "Gmail rejected “" + test.subject + "”", "the provider's refusal: " + toast.message)
                  check(toast.action === "Open Outbox" && toast.errorLine && toast.edge === "failed", "Open Outbox, one line, the failed rim")
                  check(test.record()?.presented === "pill", "the reader page was gone: the pill path")
                  check(toast.parent === shell.listPane, "over the list page")
                  check(test.heard.filter(t => t === toast.message).length === 1 && toast.contentItem.Accessible.role === Accessible.AlertMessage,
                        "heard once, as an alert: " + JSON.stringify(test.heard))
                  test.click(test.control(toast.contentItem, "Open Outbox"))
              } },
            { what: "Open Outbox opens the Outbox", until: () => shell.mailbox === "outbox" && !toast.visible, then: () => {
                check(shell.outboxItems.some(m => m.state === "failed"), "the refused reply waits there")
            } },
        ]
    }
}
