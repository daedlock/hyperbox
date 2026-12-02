import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// A mailto: link that the desktop opened with Hyperbox: the launcher (instance.cpp) calls the
// window's composeFromMailto with the fields that the app read from the link
// (hyperbox_desktop::mailto), and the compose sheet opens with them. Text that is not JSON opens
// nothing and never throws.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var main
    property var shell

    Component { id: windowComponent; Main {} }
    Component.onCompleted: main = windowComponent.createObject(test)
    onBusyChanged: if (!busy) main.destroy()
    function findShell(item) {
        if (item?.item?.compose) return item.item
        for (const child of item.children) {
            const shell = findShell(child)
            if (shell) return shell
        }
        return null
    }
    function check(ok, reason) { if (!ok) throw Error(reason) }

    StepDriver {
        id: driver
        interval: 30
        timeout: 3600
        windows: [test.main]
        steps: [
            { what: "the app window shows its mailbox", until: () => (shell = findShell(main.contentItem))?.mailboxChosen && main.visible,
              then: () => {
                  main.composeFromMailto("{not json")
                  main.composeFromMailto(JSON.stringify({
                      to: "lina@example.com, omar@example.com", cc: "sara@example.com", bcc: "",
                      subject: "Dinner Thursday?", body: "Line 1\nLine 2" }))
              } },
            { what: "the compose sheet opens with the link's fields", until: () => shell.compose.sheet.opened,
              then: () => {
                  const state = shell.compose.sheetState
                  check(state.kind === "new", "a new message: " + state.kind)
                  const recipients = state.recipients.map(r => r.field + ":" + r.email)
                  check(JSON.stringify(recipients) === JSON.stringify(["to:lina@example.com", "to:omar@example.com", "cc:sara@example.com"]),
                        "the recipients with their fields: " + JSON.stringify(recipients))
                  check(shell.compose.sheet.subject === "Dinner Thursday?", "the subject: " + shell.compose.sheet.subject)
                  check(state.text === "Line 1\nLine 2", "the body: " + JSON.stringify(state.text))
                  shell.compose.sheet.close()
              } },
            { what: "the sheet closes", until: () => !shell.compose.sheet.visible,
              then: () => { if (shell.toast.visible) shell.toast.dismiss() } },
            { what: "its toast goes", until: () => !shell.toast.visible },
        ]
    }
}
