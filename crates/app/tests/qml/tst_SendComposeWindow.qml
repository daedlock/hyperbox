// env: HYPERBOX_DEMO_STATE=send-reject
import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A compose window sends with its own pill, and every send of
// this demo is refused: the pill comes in with the countdown while the form waits, and its Undo
// gives the form back in the same window. The refusal keeps its error pill in the window ("Gmail
// rejected “x”", Edit, no lifetime); Edit closes it at once and gives the form back there. Closing
// a window that shows its error gives the failure to the main window. Closing a window during the
// countdown moves its pill (the time left and Undo) to the main window, and that Undo opens the
// composition in a window again. A window closed as it sends, before the app has the message,
// keeps no draft and shows no pill: the pill comes in the main window. One taken back before the
// app has it opens in a window again.
Item {
    id: test
    readonly property bool busy: driver.busy
    // The host's own limit: the steps wait for two countdowns.
    readonly property int timeout: 60000

    readonly property var compose: shell.compose
    readonly property var sends: compose.sends
    readonly property var sheet: compose.sheet
    readonly property var toast: compose.toast
    readonly property var outbox: JSON.parse(Composer.outboxJson).filter(m => !m.scheduled)
    property var win: null

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    TestEvent { id: events }
    function key(k, modifiers) { events.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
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
    function text() { return win.form.bodyEditor.getText(0, win.form.bodyEditor.length) }
    // The window with the composition `subject`, shown.
    function windowOf(subject) { return compose.windows.find(w => w.visible && w.form.subject === subject) ?? null }
    function newWindow(subject) {
        compose.newMessageTo("lina@example.com")
        test.pendingSubject = subject
    }
    property string pendingSubject

    Settings { id: composeFile; location: AppInfo.settingsFile; category: "compose" }
    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    StepDriver {
        id: driver
        windows: test.compose.windowPool
        timeout: 15000
        steps: [
            { what: "the inbox shows", until: () => shell.threads.threadCount > 0 && compose.accounts.length > 0, then: () => {
                composeFile.setValue("undoSend", 5)
                test.newWindow("Window reject")
            } },
            { what: "the sheet opens", until: () => sheet.opened, then: () => {
                sheet.subject = test.pendingSubject
                sheet.bodyEditor.insert(0, "Kept in its window.")
                compose.popOut(compose.sheet)
            } },
            { what: "it pops out", until: () => test.windowOf("Window reject") !== null, then: () => {
                test.win = test.windowOf("Window reject")
                test.win.requestActivate()
            } },
            { what: "the window is active", until: () => test.win.active, then: () => test.key(Qt.Key_Return, Qt.ControlModifier) },
            { what: "the window's pill counts down", until: () => test.win.toast.visible && test.win.toast.counting && !test.win.pills.busy,
              then: () => {
                  check(test.win.toast.message === "Sending “Window reject”" && test.win.toast.action === "Undo", "the countdown with Undo")
                  check(!test.win.form.enabled && !toast.visible, "the form waits; the main window shows nothing")
                  test.click(test.control(test.win.toast.contentItem, "Undo"))
              } },
            { what: "Undo gives the form back in the same window", until: () => test.outbox.length === 0 && test.win.form.enabled && !test.win.toast.visible,
              then: () => {
                  check(test.windowOf("Window reject") === test.win && test.text().startsWith("Kept in its window."), "the same window, with its text")
                  test.win.requestActivate()
              } },
            { what: "the window is active again", until: () => test.win.active, then: () => test.key(Qt.Key_Return, Qt.ControlModifier) },
            { what: "the refusal keeps its error pill in the window", until: () => test.win.toast.visible && test.win.toast.error && !test.win.pills.busy,
              then: () => {
                  const pill = test.win.toast
                  check(pill.message === "Gmail rejected “Window reject”" && pill.action === "Edit" && pill.errorLine, "the 40 px error tone with Edit: " + pill.message)
                  check(pill.edge === "failed", "the failed rim")
                  check(pill.sendRecord && !pill.timed && !pill.escDismisses, "it has no lifetime and Esc keeps it")
                  check(!toast.visible, "the failure shows in the window, not in the main window")
              } },
            { what: "it stays", until: () => driver.waited >= 1500, then: () => {
                check(test.win.toast.visible && test.win.visible, "the error pill and its window stay")
                test.click(test.control(test.win.toast.contentItem, "Edit"))
                check(!test.win.toast.visible, "Edit closes the pill at once")
            } },
            { what: "Edit gives the form back in the same window", until: () => test.outbox.length === 0 && test.win.form.enabled,
              then: () => {
                  check(test.windowOf("Window reject") === test.win && test.text().startsWith("Kept in its window."), "the same window, with its text")
                  test.win.requestActivate()
              } },
            { what: "the window is active once more", until: () => test.win.active, then: () => test.key(Qt.Key_Return, Qt.ControlModifier) },
            { what: "refused again", until: () => test.win.toast.visible && test.win.toast.error && !test.win.pills.busy,
              then: () => test.win.closeRequested() },
            { what: "a closed window gives its failure to the main window", until: () => !test.win.visible && toast.visible && toast.error,
              then: () => {
                  check(toast.message.startsWith("“Window reject”"), "the main window says which message: " + toast.message)
                  check(test.outbox.some(m => m.state === "failed"), "the message waits in the Outbox")
                  toast.dismiss()
              } },
            { what: "the failure toast closes", until: () => !toast.visible, then: () => test.newWindow("Window closed early") },
            { what: "another sheet opens", until: () => sheet.opened, then: () => {
                sheet.subject = test.pendingSubject
                sheet.bodyEditor.insert(0, "Closed while it counts.")
                compose.popOut(compose.sheet)
            } },
            { what: "another window", until: () => test.windowOf("Window closed early") !== null, then: () => {
                test.win = test.windowOf("Window closed early")
                test.win.requestActivate()
            } },
            { what: "it is active", until: () => test.win.active, then: () => test.key(Qt.Key_Return, Qt.ControlModifier) },
            { what: "its pill counts down", until: () => test.win.toast.visible && test.win.toast.counting && !test.win.pills.busy,
              then: () => test.win.closeRequested() },
            { what: "closed during the countdown: the pill moves to the main window",
              until: () => !test.win.visible && toast.visible && toast.counting, then: () => {
                  check(toast.message === "Sending “Window closed early”" && toast.action === "Undo", "the time left, with Undo: " + toast.message)
                  test.click(test.control(toast.contentItem, "Undo"))
              } },
            { what: "Undo opens it in a window again", until: () => test.windowOf("Window closed early") !== null && test.outbox.every(m => m.subject !== "Window closed early"),
              then: () => {
                  test.win = test.windowOf("Window closed early")
                  check(test.text().startsWith("Closed while it counts."), "with its text")
                  test.win.closeRequested()
              } },
            { what: "the window closes with its draft", until: () => !test.win.visible, then: () => toast.dismiss() },
            { what: "nothing shows", until: () => !toast.visible, then: () => test.newWindow("Window closed before its ack") },
            { what: "a third sheet opens", until: () => sheet.opened, then: () => {
                sheet.subject = test.pendingSubject
                sheet.bodyEditor.insert(0, "Closed as it sends.")
                compose.popOut(compose.sheet)
            } },
            { what: "a third window", until: () => test.windowOf("Window closed before its ack") !== null, then: () => {
                test.win = test.windowOf("Window closed before its ack")
                test.win.requestActivate()
            } },
            { what: "it sends, and closes before the app has the message", until: () => test.win.active, then: () => {
                test.click(test.control(test.win.form.sendButton, "Send"))
                check(test.win.form.inert, "the form waits for the app")
                test.win.closeRequested()
                check(!test.win.visible && !toast.visible, "the window goes, and says no Draft saved")
            } },
            { what: "its pill counts down in the main window", until: () => toast.visible && toast.counting && !compose.stage.pills.busy,
              then: () => {
                  check(toast.message === "Sending “Window closed before its ack”" && toast.action === "Undo", "the countdown with Undo: " + toast.message)
                  check(!test.win.visible && !test.win.toast.visible, "nothing in the window that closed")
                  test.click(test.control(toast.contentItem, "Undo"))
              } },
            { what: "Undo opens it in a window again", until: () => test.windowOf("Window closed before its ack") !== null && test.outbox.every(m => m.subject !== "Window closed before its ack"),
              then: () => {
                  test.win = test.windowOf("Window closed before its ack")
                  check(test.text().startsWith("Closed as it sends."), "with its text")
                  check(!test.win.toast.visible, "its window shows no old pill")
                  test.win.closeRequested()
              } },
            { what: "the third window closes with its draft", until: () => !test.win.visible, then: () => toast.dismiss() },
            { what: "nothing shows", until: () => !toast.visible, then: () => test.newWindow("Window undone before its ack") },
            { what: "a fourth sheet opens", until: () => sheet.opened, then: () => {
                sheet.subject = test.pendingSubject
                sheet.bodyEditor.insert(0, "Taken back as it sends.")
                compose.popOut(compose.sheet)
            } },
            { what: "a fourth window", until: () => test.windowOf("Window undone before its ack") !== null, then: () => {
                test.win = test.windowOf("Window undone before its ack")
                test.win.requestActivate()
            } },
            { what: "it sends, closes and is taken back before the app has the message", until: () => test.win.active, then: () => {
                test.click(test.control(test.win.form.sendButton, "Send"))
                test.win.closeRequested()
                compose.undoByKey()
            } },
            { what: "Undo opens it in a window again", until: () => test.windowOf("Window undone before its ack") !== null
                                                                 && test.outbox.every(m => m.subject !== "Window undone before its ack"),
              then: () => {
                  test.win = test.windowOf("Window undone before its ack")
                  check(test.text().startsWith("Taken back as it sends."), "with its text")
                  test.win.closeRequested()
              } },
            { what: "the fourth window closes with its draft", until: () => !test.win.visible, then: () => toast.dismiss() },
            { what: "nothing shows at the end", until: () => !toast.visible },
        ]
    }
}
