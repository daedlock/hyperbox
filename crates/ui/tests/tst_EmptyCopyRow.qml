import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Drive the same hover and dismissal sequence in the compose sheet and inline reply.
Item {
    id: test
    readonly property bool busy: driver.busy
    property bool inSheet: false
    readonly property var editor: inSheet ? sheet : reply
    readonly property var fields: editor.recipientEditor
    InlineReply { id: reply; width: 340 }
    ComposeSheet { id: sheet }
    TestEvent { id: input }

    function find(item, name) {
        if (item.objectName === name) return item
        for (const child of item.children) {
            const hit = find(child, name)
            if (hit) return hit
        }
        return null
    }
    function available(name) {
        const button = find(fields, name)
        return !!button && button.visible && button.enabled && button.opacity > 0
    }
    function check(ok, label) {
        if (!ok) console.error("FAIL", inSheet ? "sheet" : "inline", label)
    }
    function point(item) {
        input.mouseMove(item, item.width / 2, item.height / 2, -1, Qt.NoButton, Qt.NoModifier)
    }
    function click(name) {
        const button = find(fields, name)
        if (!button || !available(name)) { check(false, name + " unavailable"); return }
        input.mouseClick(button, button.width / 2, button.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }

    // The same steps for the inline reply, then for the sheet.
    function walk() {
        return [
            { what: "Add Cc", then: () => test.click("addCc") },
            { what: "point at To", then: () => test.point(test.fields.toInput) },
            { what: "point at Cc",
              then: () => {
                  test.check(!test.available("hideCc"), "focus alone does not show close")
                  test.point(test.fields.ccInput)
              } },
            { what: "type in Cc",
              then: () => {
                  test.check(test.available("hideCc"), "hover on empty Cc")
                  test.fields.ccInput.text = "typing"
              } },
            { what: "a Cc recipient",
              then: () => {
                  test.check(!test.available("hideCc"), "pending address hides close")
                  test.fields.ccInput.clear()
                  test.editor.recipients = [{name: "Sam", email: "sam@example.com", field: "cc"}]
                  test.point(test.fields.ccInput)
              } },
            { what: "no recipient",
              then: () => {
                  test.check(!test.available("hideCc"), "recipient chip hides close")
                  test.editor.recipients = []
                  test.point(test.fields.ccInput)
              } },
            { what: "close Cc, add Bcc",
              then: () => {
                  test.click("hideCc")
                  test.check(!test.fields.ccInput.visible && test.available("addCc"), "closed Cc can reopen")
                  test.click("addBcc")
              } },
            // A new step: the pointer goes to the Bcc row after its layout.
            { what: "point at the new Bcc", then: () => test.point(test.fields.bccInput) },
            { what: "point at To again",
              then: () => {
                  test.check(test.available("hideBcc"), "hover on empty Bcc")
                  test.point(test.fields.toInput)
              } },
            { what: "point at Bcc",
              then: () => {
                  test.check(!test.available("hideBcc"), "pointer leaving hides close")
                  test.point(test.fields.bccInput)
              } },
            { what: "close Bcc",
              then: () => {
                  test.click("hideBcc")
                  test.check(!test.fields.bccInput.visible && test.available("addBcc"), "closed Bcc can reopen")
              } },
        ]
    }

    StepDriver {
        id: driver
        interval: 110
        steps: [
            ...test.walk(),
            { what: "open the sheet",
              then: () => {
                  test.inSheet = true
                  sheet.open()
              } },
            { what: "the sheet is open", until: () => sheet.opened },
            ...test.walk(),
            { what: "close the sheet", then: () => sheet.close() },
            { what: "the sheet is closed", until: () => !sheet.visible },
        ]
    }
}
