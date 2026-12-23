// env: HYPERBOX_DEMO_STATE=send-offline
import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A new message on the pill path, with no network at its send: the
// countdown pill, then "Queued “x” until you are back online" with Undo and a dim light. A
// hover holds it while the network comes back (a person's refresh); it then says "Sending “x”"
// in place, then "Sent “x”" with View, and View opens Sent. Screen readers hear each sentence
// once. A new message never shows in the thread list. A compose window that sends with its own
// pill shows Sent, and the window goes 1.2 s later.
Item {
    id: test
    readonly property bool busy: driver.busy
    // The host's own limit: the steps wait for two countdowns.
    readonly property int timeout: 60000

    readonly property var compose: shell.compose
    readonly property var stage: compose.stage
    readonly property var sends: compose.sends
    readonly property var sheet: compose.sheet
    readonly property var toast: compose.toast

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
    function record() { return sends.records.find(r => r.state.subject === "Pill flow") ?? null }

    Settings { id: composeFile; location: AppInfo.settingsFile; category: "compose" }
    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    // What screen readers heard of the app's pill, and the thread list's rows on the way.
    property var heard: []
    property var rowCounts: []
    Connections {
        target: test.toast
        function onAnnounced(text) { test.heard = test.heard.concat([text]) }
    }
    Connections {
        target: shell.threads
        function onThreadCountChanged() { test.rowCounts = test.rowCounts.concat([shell.threads.threadCount]) }
    }
    property int rows0: 0
    // When the window's pill said Sent: a step's own check comes a frame or more later.
    Connections {
        target: test.win?.toast ?? null
        function onMessageChanged() { if (test.win.toast.message === "Sent “Window flow”" && test.sentAt === 0) test.sentAt = Date.now() }
    }
    property var win: null
    property real sentAt: 0

    StepDriver {
        id: driver
        windows: test.compose.windows.concat(test.win ? [test.win] : [])
        timeout: 15000
        steps: [
            { what: "the inbox shows", until: () => shell.threads.threadCount > 0 && compose.accounts.length > 0 && test.stage?.pills,
              then: () => {
                  composeFile.setValue("undoSend", 5)
                  test.rows0 = shell.threads.threadCount
                  compose.newMessageTo("lina@example.com")
              } },
            { what: "the sheet opens", until: () => sheet.opened, then: () => {
                sheet.subject = "Pill flow"
                sheet.bodyEditor.insert(0, "Sent while offline.")
                sheet.bodyEditor.forceActiveFocus()
                test.heard = []
                test.rowCounts = []
                test.key(Qt.Key_Return, Qt.ControlModifier)
            } },
            { what: "the pill counts down", until: () => test.record()?.outbox >= 0 && toast.visible && toast.counting && !sheet.visible,
              then: () => {
                  check(toast.message === "Sending “Pill flow”" && toast.action === "Undo", "the countdown pill: " + toast.message)
                  check(test.record().presented !== "card", "a new message has no card")
              } },
            { what: "queued until the network is back", until: () => toast.message.startsWith("Queued") && !test.stage.pills.busy,
              then: () => {
                  check(toast.message === "Queued “Pill flow” until you are back online" && toast.icon === "clock", "the queued sentence: " + toast.message)
                  check(toast.action === "Undo" && toast.kbd === "Z" && !toast.error, "Undo, with Z")
                  check(toast.edge === "queued", "a dim light: " + toast.edge)
                  check(test.heard.filter(t => t.startsWith("Queued")).length === 1, "heard once: " + JSON.stringify(test.heard))
                  check(test.sends.pillFor(compose)?.key === test.record().key, "the slot's pill belongs to the queued send")
                  // The pointer holds the pill while the network comes back.
                  toast.forceState = "hover"
                  MailService.retry()
              } },
            // A server that takes it at once (the demo's) leaves no Sending to show: the next words
            // are Sent.
            { what: "it says Sending, or Sent at once, in place",
              until: () => toast.visible && (toast.message === "Sending “Pill flow”" || toast.message === "Sent “Pill flow”"),
              then: () => check(!toast.counting && (toast.action === "" || toast.action === "View"), "no Undo and no seconds once it left the window") },
            { what: "Sent with View", until: () => toast.message === "Sent “Pill flow”" && !test.stage.pills.busy, then: () => {
                check(toast.action === "View" && toast.icon === "check" && toast.glyph.name === "check", "the check and View")
                const said = s => test.heard.filter(t => t === s).length
                check(said("Sending “Pill flow”") <= 1 && said("Sent “Pill flow”") === 1 && test.heard.filter(t => t.startsWith("Queued")).length === 1,
                      "each sentence heard once: " + JSON.stringify(test.heard))
                check(test.rowCounts.every(n => n === test.rows0) && shell.threads.threadCount === test.rows0,
                      "a new message never shows in the thread list: " + test.rows0 + " " + JSON.stringify(test.rowCounts))
                toast.forceState = ""
                test.click(test.control(toast.contentItem, "View"))
            } },
            { what: "View opens Sent", until: () => shell.mailbox === "sent" && !toast.visible, then: () => {
                compose.newMessageTo("omar@example.com")
            } },
            { what: "a new message for a window", until: () => sheet.opened, then: () => {
                sheet.subject = "Window flow"
                sheet.bodyEditor.insert(0, "From its own window.")
                compose.popOut(compose.sheet)
            } },
            { what: "it pops out", until: () => compose.windows.length === 1 && compose.windows[0].visible, then: () => {
                test.win = compose.windows[0]
                test.win.requestActivate()
            } },
            { what: "the window is active", until: () => test.win.active, then: () => test.key(Qt.Key_Return, Qt.ControlModifier) },
            { what: "the window's own pill", until: () => test.win.toast.visible && test.win.toast.counting, then: () => {
                check(test.win.toast.message === "Sending “Window flow”" && !test.win.form.enabled, "the countdown in the window, its form waits")
                check(!toast.visible, "the main window shows no pill for it")
            } },
            { what: "Sent in the window", until: () => test.win.toast.message === "Sent “Window flow”", then: () => {
                check(test.win.toast.action === "", "a window's Sent pill has no View: the window goes")
            } },
            { what: "the window goes after 1.2 s", until: () => !test.win.visible, then: () => {
                const after = Date.now() - test.sentAt
                check(after >= 900, "it showed Sent first, for " + after + " ms")
                check(!toast.visible, "the main window shows no pill for it")
            } },
        ]
    }
}
