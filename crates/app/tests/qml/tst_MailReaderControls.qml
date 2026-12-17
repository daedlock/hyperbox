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
    AppShell {
        id: shell
        anchors.fill: parent
        frameWidth: test.width
    }
    TestCase { id: input; when: false }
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
        const button = find(shell, name)
        check(button !== null && button.visible, name + " is visible")
        if (button) input.mouseClick(button)
    }
    StepDriver {
        id: driver
        timeout: 15000
        steps: [
            { what: "selected mail is open", until: () => shell.thread !== null && shell.readerPane.visible
                    && shell.listPane.listView.currentItem !== null,
              then: () => {
                  input.mouseClick(shell.listPane.listView.currentItem)
                  test.check(shell.readerClosed && !shell.readerPane.visible, "clicking the selected mail closes its reader")
              } },
            { what: "list fills closed reader", until: () => shell.readerClosed && shell.listPane.width > 1000,
              then: () => {
                  input.mouseClick(shell.listPane.listView.currentItem)
                  test.check(!shell.readerClosed, "clicking the same mail again reopens its reader")
              } },
            { what: "demo mail opens", until: () => shell.thread !== null && shell.messages.length > 0
                    && test.find(shell, "maximizeReaderButton") !== null,
              then: () => {
                  test.click("maximizeReaderButton")
                  test.check(shell.readerMaximized, "reader expands")
                  test.check(!shell.listPane.visible, "expanded reader hides list")
              } },
            { what: "expanded reader laid out", until: () => shell.readerPane.width > 1000,
              then: () => {
                  test.click("maximizeReaderButton")
                  test.check(!shell.readerMaximized && shell.listPane.visible, "split view returns")
                  test.click("closeReaderButton")
                  test.check(shell.readerClosed && !shell.readerPane.visible, "reader closes")
              } },
            { what: "closed reader laid out", until: () => shell.listPane.width > 1000,
              then: () => {
                  shell.openPage(shell.listPane.currentIndex, shell.listPane.currentIndex)
                  test.check(!shell.readerClosed, "same selected row reopens reader")
              } },
            { what: "reader reopens", until: () => shell.thread !== null && shell.readerPane.visible,
              then: () => {
                  test.check(shell.listPane.visible, "reopened reader preserves split view")
              } }
        ]
    }
}
