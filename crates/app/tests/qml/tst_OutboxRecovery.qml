import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Start the workspace *after* the initial failed-row snapshot. One fixture row points to
// an actual demo Outbox message so Edit draft also exercises the engine and the editor.
Item {
    id: test
    readonly property bool busy: driver.busy
    property bool ready: false
    property bool workspaceVisible: false
    property var rows: []
    property real editableId: -1
    function check(ok, message) { if (!ok) console.error("FAIL: " + message) }

    InlineReply { id: replyItem; visible: false }
    Toast { id: notice; parent: test }
    Loader {
        id: workspace
        active: test.ready
        sourceComponent: ComposeFlow {
            // Keep the real capture window free to close with the dismissed fixture row.
            window: null
            visible: test.workspaceVisible
            toast: notice
            replyEditor: replyItem
            outbox: test.rows
        }
    }
    Component.onCompleted: Composer.send(76, JSON.stringify({
        kind: "new", message: -1, account: JSON.parse(MailService.accountsJson)[0].id,
        recipients: [{ name: "Lina", email: "lina@example.com", field: "to", invalid: false }],
        subject: "Recovered reply", text: "Keep the original text."
    }))
    Connections {
        target: Composer
        function onSent(key, id, offline) {
            if (key !== 76) return
            test.editableId = id
            test.rows = [
                { id: id + 100, state: "failed", subject: "First reply", reason: "Delivery was not confirmed. Check Sent before you retry." },
                { id: id, state: "failed", subject: "Recovered reply", reason: "Recipient refused." }
            ]
            test.ready = true
        }
        function onUndone(id, json) {
            test.check(id === test.editableId, "Edit draft must take back the selected row")
            test.rows = test.rows.filter(row => row.id !== id)
        }
    }
    StepDriver {
        id: driver
        interval: 25
        steps: [
            { what: "the workspace loads", until: () => workspace.item,
              then: () => {
                  test.check(!notice.visible, "Wait for the workspace before showing recovered failures")
                  test.workspaceVisible = true
              } },
            { what: "the first failed row shows", until: () => notice.opened,
              then: () => {
                  test.check(notice.message.includes("First reply") && notice.message.includes("Check Sent before you retry."), "Show the first failed row and its reason")
                  notice.dismiss()
              } },
            { what: "the selected failed row shows", until: () => notice.opened && notice.message.includes("Recovered reply"),
              then: () => {
                  test.check(notice.action === "Edit draft", "Offer to recover the selected message")
                  notice.actionClicked()
              } },
            { what: "Edit draft opens the sheet", until: () => workspace.item.sheet.opened,
              then: () => {
                  const flow = workspace.item
                  test.check(flow.sheet.subject === "Recovered reply" && flow.sheet.bodyEditor.getText(0, flow.sheet.bodyEditor.length).includes("Keep the original text."), "Restore the original draft through the bridge")
                  flow.sheet.close()
                  flow.reopenFailures()
              } },
            { what: "the failures show again", until: () => notice.opened && notice.message.includes("First reply"),
              then: () => notice.dismiss() },
        ]
    }
}
