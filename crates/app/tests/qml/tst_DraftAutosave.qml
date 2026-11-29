import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// A pending address is still editable text. Saving the body must neither commit the
// address nor wait until typing stops.
Item {
    id: test
    readonly property bool busy: driver.busy
    property int edits: 0
    property string firstId
    readonly property var drafts: JSON.parse(Composer.draftsJson || "[]")
    readonly property var flow: shell.compose
    readonly property var sheet: flow.sheet
    AppShell { id: shell; anchors.fill: parent }

    function check(ok, detail) { if (!ok) console.error("FAIL: " + detail) }
    StepDriver {
        id: driver
        interval: 40
        // As long as hyperbox-capture waits: this test has no shorter limit of its own.
        timeout: 15000
        steps: [
            { what: "the inbox loads", until: () => shell.threads.threadCount !== 0,
              then: () => flow.newMessage() },
            { what: "Compose opens", until: () => sheet.opened,
              then: () => {
                  test.firstId = flow.sheetState.draftId
                  sheet.subject = "Summer plans"
                  sheet.recipientEditor.bccShown = true
                  sheet.recipientEditor.bccInput.text = "unfinished@"
              } },
            { what: "continuous typing saves the draft",
              until: () => {
                  sheet.bodyEditor.insert(sheet.bodyEditor.length, "a")
                  test.edits++
                  return test.edits >= 45
              },
              then: () => {
                  check(test.drafts.some(d => d.id === test.firstId), "continuous edits saved before typing stopped")
                  check(sheet.recipients.length === 0 && sheet.recipientEditor.bccInput.text === "unfinished@", "autosave preserves an uncommitted Bcc")
                  sheet.close()
              } },
            { what: "Compose closes", until: () => !sheet.visible,
              then: () => flow.newMessage() },
            { what: "a new Compose opens", until: () => sheet.opened,
              then: () => {
                  check(flow.sheetState.draftId !== test.firstId && sheet.subject === "", "Compose starts a separate draft")
                  sheet.close()
              } },
            { what: "the empty Compose closes", until: () => !sheet.visible,
              then: () => {
                  check(test.drafts.length === 1, "an empty composition leaves no row")
                  flow.resumeDraft(test.firstId)
              } },
            { what: "the draft opens again", until: () => sheet.opened,
              then: () => {
                  check(sheet.bodyEditor.getText(0, sheet.bodyEditor.length) === "a".repeat(test.edits), "close flushes the last keystroke")
                  check(sheet.subject === "Summer plans" && sheet.recipientEditor.bccShown && sheet.recipientEditor.bccInput.text === "unfinished@", "reopened subject and address input")
                  sheet.discardClicked()
              } },
            { what: "Discard deletes the draft", until: () => !sheet.visible && test.drafts.length === 0,
              then: () => flow.toast.actionClicked() },
            { what: "Undo restores the draft", until: () => sheet.opened && test.drafts.length === 1,
              then: () => {
                  check(test.drafts[0].id === test.firstId && sheet.bodyEditor.length >= test.edits, "discard Undo restores the same composition")
                  console.info("Draft autosave and recovery verified")
                  sheet.close()
              } },
            { what: "the restored draft closes", until: () => !sheet.visible },
        ]
    }
}
