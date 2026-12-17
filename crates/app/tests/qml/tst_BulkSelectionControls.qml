import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

Item {
    id: test
    width: 1440
    height: 900
    readonly property bool busy: driver.busy
    property int loadedCount: 0
    property int unreadCount: 0
    AppShell {
        id: shell
        anchors.fill: parent
        frameWidth: test.width
        readingVisible: false
    }
    TestEvent { id: input }
    function check(ok, text) { if (!ok) console.error("FAIL: " + text) }
    function find(item, name) {
        if (item.objectName === name && item.visible) return item
        for (const child of item.children) {
            const found = find(child, name)
            if (found) return found
        }
        return null
    }
    function click(name) {
        const parent = shell.listPane.selectionMenu.visible ? shell.listPane.selectionMenu.contentItem : shell.listPane
        const item = find(parent, name)
        check(item !== null, name + " is visible")
        if (item) input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    StepDriver {
        id: driver
        timeout: 15000
        steps: [
            { what: "demo list is ready", until: () => shell.threads.threadCount === 16
                    && shell.threads.unreadCount > 0 && test.find(shell.listPane, "listSelectionButton") !== null,
              then: () => test.Window.window.requestActivate() },
            { what: "window is active", until: () => test.Window.active,
              then: () => {
                  test.loadedCount = shell.threads.threadCount
                  test.unreadCount = shell.threads.unreadCount
                  test.click("listSelectionButton")
              } },
            { what: "selection menu opens", until: () => shell.listPane.selectionMenu.opened,
              then: () => {
                  test.check(!shell.mailKeys, "mail shortcuts are blocked while selecting")
                  test.click("selectAllInList")
              } },
            { what: "all loaded threads are selected", until: () => shell.threads.checkedCount === test.loadedCount
                    && !shell.listPane.selectionMenu.visible,
              then: () => {
                  test.check(shell.selecting, "bulk action bar is available")
                  shell.listPane.selectionMenu.popupFromKeyboard(test.find(shell.listPane, "listSelectionButton"))
              } },
            { what: "menu reopens", until: () => shell.listPane.selectionMenu.opened,
              then: () => {
                  input.keyClick(Qt.Key_Down, Qt.NoModifier, -1)
                  input.keyClick(Qt.Key_Return, Qt.NoModifier, -1)
              } },
            { what: "only unread threads are selected", until: () => shell.threads.checkedCount === test.unreadCount
                    && !shell.listPane.selectionMenu.visible,
              then: () => {
                  for (const id of shell.selection.ids) {
                      const row = shell.threads.rowOf(id)
                      test.check(shell.threads.data(shell.threads.index(row, 0), 0x0100 + 7), "selected thread is unread")
                  }
                  test.click("listSelectionButton")
              } },
            { what: "clear selection menu", until: () => shell.listPane.selectionMenu.opened,
              then: () => test.click("clearListSelection") },
            { what: "selection is cleared", until: () => shell.threads.checkedCount === 0 && !shell.selecting,
              then: () => {
                  test.check(shell.threads.threadCount === test.loadedCount, "selection does not move or delete mail")
                  test.check(shell.threads.unreadCount === test.unreadCount, "selection does not change read state")
                  shell.listPane.search.text = "no-such-message-xyz"
                  shell.applySearch()
              } },
            { what: "empty results cannot be selected", until: () => shell.threads.searching
                    && shell.threads.threadCount === 0,
              then: () => {
                  shell.threads.checkUnread()
                  test.check(shell.threads.checkedCount === 0, "empty list has no unread selection")
              } }
        ]
    }
}
