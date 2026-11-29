import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// Closing the actual app window flushes plain drafts without the Outbox quit warning.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var main
    property var shell
    property string draftId
    property var savedDraft

    Component { id: windowComponent; Main {} }
    Component.onCompleted: main = windowComponent.createObject(test)
    onBusyChanged: if (!busy) main.destroy()
    Connections {
        target: Composer
        function onDraftOpened(json) { test.savedDraft = JSON.parse(json) }
    }
    function findShell(item) {
        if (item?.item?.compose) return item.item
        for (const child of item.children) {
            const shell = findShell(child)
            if (shell) return shell
        }
        return null
    }
    StepDriver {
        id: driver
        interval: 30
        timeout: 3600
        windows: [test.main]
        steps: [
            { what: "the app window shows its mailbox", until: () => (shell = findShell(main.contentItem))?.mailboxChosen && main.visible,
              then: () => {
                  if (shell.compose.window !== main) throw Error("the editor does not watch the app window")
                  shell.compose.newMessage()
              } },
            { what: "the sheet opens and the window closes", until: () => shell.compose.sheet.opened,
              then: () => {
                  draftId = shell.compose.sheetState.draftId
                  shell.compose.sheet.bodyEditor.insert(0, "Not sent yet.")
                  main.close()
              } },
            { what: "the window hides", until: () => !main.visible,
              then: () => {
                  if (shell.compose.quitDialog.visible) throw Error("plain draft opened the Outbox quit warning")
                  Composer.openDraft(draftId)
              } },
            { what: "the saved draft opens", until: () => !!savedDraft,
              then: () => {
                  if (savedDraft.text !== "Not sent yet.") throw Error("close did not flush the last edit")
                  // The sheet stays open in the hidden window, and a hidden window runs no exit
                  // transition: show it again, so the sheet can close before Main is destroyed (HB-141).
                  main.show()
              } },
            { what: "the window shows again", until: () => main.visible, then: () => shell.compose.sheet.close() },
            { what: "the sheet closes with its Draft saved toast", until: () => !shell.compose.sheet.visible && shell.toast.opened,
              then: () => shell.toast.dismiss() },
            { what: "the toast closes", until: () => !shell.toast.visible },
        ]
    }
}
