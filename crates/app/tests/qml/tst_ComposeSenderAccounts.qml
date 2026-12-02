import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The capture uses a fresh in-memory demo. Change its actual configured Accounts
// after opening Compose, choose a sender in the popup and check the queued message.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var first
    property var second
    readonly property var sheet: flow.sheet
    readonly property var picker: sheet.fromSelect
    readonly property var outbox: JSON.parse(Composer.outboxJson)
    TestEvent { id: events }
    InlineReply { id: inline; visible: false }
    Toast { id: notice; parent: test }
    ComposeFlow {
        id: flow
        anchors.fill: parent
        window: null
        replyEditor: inline
        toast: notice
        outbox: test.outbox
    }
    function check(ok, reason) { if (!ok) console.error("FAIL: " + reason) }
    function clickPicker() {
        const t = picker.trigger
        events.mouseClick(t, t.width / 2, t.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function key(k, modifiers) { events.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    StepDriver {
        id: driver
        interval: 50
        timeout: 4000
        steps: [
            {until: () => flow.accounts.length >= 2, then: () => {
                first = flow.accounts[0]
                second = flow.accounts[1]
                flow.newMessageTo("lina@example.com")
            }},
            {until: () => sheet.opened, then: () => {
                check(sheet.fromAddress === first.address, "new compose displays its sending account")
                MailService.updateAccount(first.id, "Updated sender label", first.tone)
            }},
            {until: () => flow.accounts.some(a => a.name === "Updated sender label"), then: () => {
                check(sheet.fromAddress === first.address, "the open editor kept its sender on account refresh")
                check(picker.enabled && flow.accounts.every(a => picker.options.some(o => o.value === a.address)), "the From picker includes each configured account")
                clickPicker()
            }},
            {until: () => picker.list.opened, then: () => { key(Qt.Key_Home); key(Qt.Key_Down); key(Qt.Key_Return) }},
            {until: () => sheet.fromAddress === second.address && !picker.list.visible, then: () => {
                sheet.subject = "From second account"
                sheet.bodyEditor.text = "Check sender routing."
                sheet.bodyEditor.forceActiveFocus()
                key(Qt.Key_Return, Qt.ControlModifier)
            }},
            {until: () => outbox.some(m => m.subject === "From second account") && !sheet.visible, then: () => {
                check(outbox.find(m => m.subject === "From second account").account === second.id, "queued using the selected sending account")
                flow.newMessageTo("lina@example.com")
            }},
            {until: () => sheet.opened && sheet.fromAddress === second.address, then: () => {
                sheet.subject = "Retain after removal"
                sheet.bodyEditor.text = "Keep this text."
                MailService.removeAccount(second.id)
            }},
            {until: () => !flow.accounts.some(a => a.id === second.id) && sheet.fromAddress === "", then: () => {
                check(flow.sheetState.account < 0, "losing the selected account clears From in the draft")
                check(sheet.bodyEditor.text.includes("Keep this text."), "removing the sender preserves the written text")
                check(picker.enabled && !picker.options.some(a => a.value === second.address), "remaining senders are selectable")
                sheet.send()
            }},
            {until: () => driver.waited >= 1000, then: () => {
                check(!outbox.some(m => m.subject === "Retain after removal"), "Send waits for an explicit account")
                check(!JSON.parse(Composer.draftsJson).some(d => d.subject === "Retain after removal" && d.account !== second.id), "autosave did not change identity")
                clickPicker()
            }},
            {until: () => picker.list.opened, then: () => { key(Qt.Key_Home); key(Qt.Key_Return) }},
            {until: () => sheet.fromAddress === first.address && !picker.list.visible, then: () => {
                sheet.bodyEditor.forceActiveFocus()
                key(Qt.Key_Return, Qt.ControlModifier)
            }},
            // The sheet's exit ends first: the capture host deletes the window when the test ends, and
            // Qt crashes when a popup is still in its exit transition then.
            {until: () => outbox.some(m => m.subject === "Retain after removal") && !sheet.visible, then: () => {
                check(outbox.find(m => m.subject === "Retain after removal").account === first.id, "reselected sender queues the retained draft")
            }},
            // The toast would stay open past the end of the test.
            {then: () => notice.dismiss()},
            {until: () => !notice.visible}
        ]
    }
}
