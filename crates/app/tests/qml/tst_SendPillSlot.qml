// env: HYPERBOX_DEMO_STATE=send-reject
import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. What a send's pill sets on its slot's toast stays with the pill
// (the server refuses every send here). A countdown that the quit question holds and that then
// leaves its countdown (sent now, and refused) holds the time of no pill; an error toast that takes
// the failed pill's place wraps up to 560 px with Dismiss, with no light on its rim and its time
// running.
Item {
    id: test
    readonly property bool busy: driver.busy
    // The host's own limit: the steps wait for a countdown.
    readonly property int timeout: 40000

    readonly property var compose: shell.compose
    readonly property var stage: compose.stage
    readonly property var sends: compose.sends
    readonly property var sheet: compose.sheet
    readonly property var toast: compose.toast
    readonly property string reason: "Hyperbox could not send all queued messages. Check the Outbox and try again: the server does not take mail for this address now"

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    TestEvent { id: events }
    function key(k, modifiers) { events.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    function record() { return sends.records.find(r => r.state.subject === "Slot check") ?? null }
    function control(item, text) {
        for (const c of item.children) {
            if (!c.visible) continue
            if ((c.text === text || c.Accessible.name === text) && c.clicked !== undefined) return c
            const found = control(c, text)
            if (found) return found
        }
        return null
    }

    Settings { id: composeFile; location: AppInfo.settingsFile; category: "compose" }
    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    StepDriver {
        id: driver
        timeout: 15000
        steps: [
            { what: "the inbox shows", until: () => shell.threads.threadCount > 0 && compose.accounts.length > 0 && stage?.pills, then: () => {
                composeFile.setValue("undoSend", 5)
                compose.newMessageTo("lina@example.com")
            } },
            { what: "the sheet opens", until: () => sheet.opened, then: () => {
                sheet.subject = "Slot check"
                sheet.bodyEditor.insert(0, "Refused.")
                sheet.bodyEditor.forceActiveFocus()
                test.key(Qt.Key_Return, Qt.ControlModifier)
            } },
            { what: "the pill counts down; the quit question holds it",
              until: () => test.record()?.shown === "pending" && toast.opened && toast.counting && stage.idle,
              then: () => test.check(!compose.mayQuit(), "Hyperbox asks before it quits") },
            { what: "held; the message leaves its countdown", until: () => compose.quitDialog.opened && toast.held,
              then: () => Composer.retry(test.record().outbox) },
            { what: "refused while the question shows", until: () => test.record()?.phase === "failed" && toast.error, then: () => {
                test.check(!toast.held, "the failed pill's time is not held")
                compose.quitDialog.reject()
            } },
            { what: "the failed pill, its rim lit", timeout: 8000,
              until: () => !compose.quitDialog.visible && toast.opened && toast.errorLine && toast.edge === "failed" && !stage.pills.busy,
              then: () => compose.notify(test.reason) },
            { what: "an error toast takes the slot", until: () => toast.message === test.reason, then: () => {
                test.check(!toast.errorLine && toast.wraps, "it wraps, as an error toast does")
                test.check(toast.contentItem.width <= 560, "at most 560 px wide, got " + toast.contentItem.width)
                test.check(test.control(toast.contentItem, "Dismiss") !== null, "with Dismiss")
                test.check(toast.edge === "", "no send light on its rim, got " + toast.edge)
                test.check(!toast.held && toast.timed, "its time runs")
                toast.dismiss()
            } },
            { what: "the failed pill shows again", until: () => toast.opened && toast.message.startsWith("Gmail rejected") && !stage.pills.busy,
              then: () => {
                  test.check(toast.edge === "failed" && toast.errorLine, "lit, in its one line")
                  toast.close()
              } },
            { what: "closed", until: () => !toast.visible },
        ]
    }
}
