// serial
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The native menu follows the active window. Another test opening a window can take its focus.
// QtTest sends keys straight to Qt. Check the native menu's key equivalents too: Cocoa can
// take a press before Qt sees it, even when the focused item cannot run the menu action.
Item {
    id: test
    readonly property bool busy: driver.busy
    Loader { id: app; active: Platform.nativeMenuBar; sourceComponent: Main {} }
    TestEvent { id: events }
    readonly property var main: app.item
    readonly property var shell: main?.contentItem.children[0].children.find(c => c.item?.compose)?.item
    readonly property var view: shell?.listPane.listView
    readonly property var search: shell?.listPane.search.input
    readonly property var preview: shell?.messageStack.previewer
    readonly property var signature: main?.signatureWindow

    function check(ok, reason) {
        if (!ok) throw Error(reason)
    }
    function edit(name) {
        return main.menuBar.menus.find(m => m.title === "Edit").items.find(i => i.text === name)
    }
    function key(value, modifiers = Qt.ControlModifier) { events.keyClick(value, modifiers, -1) }

    StepDriver {
        id: driver
        windows: [main]
        timeout: 6000
        steps: !Platform.nativeMenuBar ? [] : [
            { what: "the inbox loads", until: () => main?.active && main.menuBar && view?.count === 16,
              then: () => {
                  events.mouseClick(view.currentItem, view.currentItem.width / 2, view.currentItem.height / 2,
                                    Qt.LeftButton, Qt.NoModifier, -1)
                  check(!edit("Select All").shortcut, "the menu takes Select All from the list")
                  key(Qt.Key_A)
              } },
            { what: "all threads are checked", until: () => shell.threads.checkedCount === view.count && shell.actionBar.opened,
              then: () => {
                  shell.threads.clearChecked()
                  search.forceActiveFocus()
                  search.text = "sample"
              } },
            { what: "the search field has focus", until: () => search.activeFocus && search.text === "sample" && shell.threads.checkedCount === 0,
              then: () => {
                  check(edit("Select All").shortcut === StandardKey.SelectAll, "the field needs Select All")
                  edit("Select All").triggered()
                  check(search.selectedText === "sample" && shell.threads.checkedCount === 0, "only the search text is selected")
                  search.text = ""
                  view.forceActiveFocus()
                  check(!edit("Select All").shortcut, "the menu kept Select All after leaving the field")
              } },
            { what: "the inbox is back", until: () => view.count === 16 && !shell.threads.searching,
              then: () => {
                  view.forceActiveFocus()
                  Keymap.setPreset("superhuman")
                  key(Qt.Key_A)
                  check(shell.threads.checkedCount === 0, "Ctrl A must follow the preset")
                  key(Qt.Key_A, Qt.ControlModifier | Qt.ShiftModifier)
              } },
            { what: "the preset's key checks all threads", until: () => shell.threads.checkedCount === view.count,
              then: () => {
                  shell.threads.clearChecked()
                  Keymap.setPreset("hyperbox")
                  for (let i = 0; i < view.count; i++)
                      if (shell.threads.data(shell.threads.index(i, 0), 258) === "Contract draft v3")
                          shell.listPane.currentIndex = i
              } },
            { what: "the thread has files", until: () => shell.messages.some(m => m.attachments.length === 8),
              then: () => shell.messageStack.attachmentActions.preview(shell.messages.find(m => m.attachments.length === 8).id, 1) },
            { what: "the image opens", until: () => preview.opened && preview.viewer?.status === Image.Ready,
              then: () => {
                  main.requestActivate()
                  preview.focusStage()
              } },
            { what: "the preview has focus", until: () => main.active && preview.viewer.activeFocus,
              then: () => {
                  check(!edit("Copy").shortcut, "the menu takes Copy from the preview")
                  key(Qt.Key_C)
              } },
            { what: "the preview copied the file", until: () => preview.toast.visible && preview.toast.message === "Copied balcony.jpg",
              then: () => preview.close() },
            { what: "the preview closes", until: () => !preview.visible,
              then: () => {
                  const account = JSON.parse(MailService.accountsJson)[0]
                  main.editSignature(account.id, account.tone, account.address, "")
              } },
            { what: "the signature opens", until: () => signature?.opened && !signature.busy && !signature.editor.looking,
              then: () => {
                  const before = signature.editor.modelJson
                  signature.editor.setField("name", "Demo Signature")
                  signature.contentItem.forceActiveFocus()
                  check(signature.editor.canUndo && signature.editor.modelJson !== before, "the edit is undoable")
                  check(!edit("Undo").shortcut, "the menu takes Undo from the signature")
                  key(Qt.Key_Z)
                  check(signature.editor.modelJson === before, "the signature did not undo the edit")
                  signature.leave()
              } },
            { what: "the signature closes", until: () => !signature.visible }
        ]
    }
}
