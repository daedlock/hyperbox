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
    property real previousThread: -1
    AppShell {
        id: shell
        anchors.fill: parent
        frameWidth: test.width
    }
    TestCase { id: input; when: false }
    function check(ok, text) { if (!ok) console.error("FAIL: " + text) }
    StepDriver {
        id: driver
        timeout: 15000
        steps: [
            { what: "mail has an open reader", until: () => shell.thread !== null && shell.readerPane.visible,
              then: () => {
                  test.previousThread = shell.currentThread
                  shell.listPane.search.text = "flight"
                  shell.applySearch()
              } },
            { what: "search has results and no selected thread", until: () => shell.threads.searching
                    && shell.currentThread < 0 && shell.threads.threadCount > 0 && shell.listPane.width > 1000,
              then: () => {
                  test.check(!shell.readerPane.visible, "empty search reader is hidden")
                  const rows = shell.listPane.listView
                  rows.positionViewAtIndex(0, ListView.Beginning)
                  rows.forceLayout()
                  input.mouseClick(rows.itemAtIndex(0))
                  test.check(shell.readerPane.visible, "selecting a result restores the reader before content loads")
              } },
            { what: "selected search result opens", until: () => shell.thread !== null && shell.readerPane.visible
                    && shell.listPane.width < 1000,
              then: () => {
                  test.check(shell.threads.searching, "opening a result keeps the search")
                  shell.listPane.search.clearQuery()
              } },
            { what: "clear restores the previous thread", until: () => !shell.threads.searching
                    && shell.currentThread === test.previousThread && shell.readerPane.visible,
              then: () => {
                  shell.listPane.search.text = "no-such-message-xyz"
                  shell.applySearch()
              } },
            { what: "empty results fill the list area", until: () => shell.threads.searching
                    && shell.threads.threadCount === 0 && shell.currentThread < 0 && shell.listPane.width > 1000,
              then: () => {
                  test.check(!shell.readerPane.visible, "zero results do not leave a blank reader")
                  shell.listPane.search.clearQuery()
              } },
            { what: "clearing empty results restores normal layout", until: () => !shell.threads.searching
                    && shell.thread !== null && shell.readerPane.visible && shell.listPane.width < 1000 }
        ]
    }
}
