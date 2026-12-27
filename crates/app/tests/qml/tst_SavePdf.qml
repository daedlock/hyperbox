import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Save as PDF in the demo window: the thread menu (a row's and the reader's More) and a message's
// More offer it; the message's entry opens the save dialog named after the subject, and an
// accepted dialog writes the PDF and says so.
Item {
    id: test
    readonly property bool busy: driver.busy
    property int receipt: -1
    property var saved: null
    readonly property string target: StandardPaths.writableLocation(StandardPaths.TempLocation) + "/hyperbox-tst-save.pdf"
    // writableLocation gives a file: URL.
    Main { id: main }
    TestEvent { id: pointer }
    readonly property var shell: main.contentItem.children[0].children.find(c => c.item?.compose)?.item ?? null
    function find(item, predicate) {
        if (!item || !item.visible) return null
        if (predicate(item)) return item
        for (const child of item.children) {
            const found = find(child, predicate)
            if (found) return found
        }
        return null
    }
    function entry(id) {
        const menu = shell.readerActions.menu
        if (!menu.visible) return null
        for (let i = 0; i < menu.count; i++) {
            if (menu.itemAt(i).entry?.id === id) return menu.itemAt(i)
        }
        return null
    }
    function click(button) { Scroll.reveal(button); pointer.mouseClick(button, button.width/2, button.height/2, Qt.LeftButton, Qt.NoModifier, -1) }
    function htmlBody() { return find(shell.messageStack, item => item.rendered !== undefined && item.rendered.length > 0) }
    function more() {
        const newest = shell.messages[shell.messages.length - 1]?.id
        const card = find(shell.messageStack, item => item.messageId === newest && newest !== undefined)
        return find(card, item => item.clicked !== undefined && item.text === "More actions")
    }
    function check(ok, message) { if (!ok) console.error("FAIL: " + message) }
    Connections {
        target: test.shell?.messageStack?.reader ?? null
        function onPdfSaved(ok, detail) { test.saved = { ok, detail } }
    }
    StepDriver {
        id: driver
        interval: 40
        timeout: 20000
        windows: [main]
        steps: [
            { what: "the receipt is listed", until: () => {
                  if (!main.visible || !test.shell) return false
                  const s = test.shell
                  for (let i = 0; i < s.threads.threadCount; i++) {
                      if (s.threads.data(s.threads.index(i, 0), 0x0102) === "Your receipt from Flyrail") test.receipt = i
                  }
                  return test.receipt >= 0
              }, then: () => test.shell.listPane.currentIndex = test.receipt },
            { what: "the receipt opens", until: () => htmlBody()?.rendered.includes("Receipt from Flyrail") && htmlBody().ready && more(),
              then: () => test.shell.readerActions.showThread(test.shell.currentThread, test.shell, 10, 10, false, "toolbar") },
            { what: "the reader's More offers the thread as a PDF", until: () => test.shell.readerActions.menu.visible,
              then: () => {
                  check(entry("savePdf")?.entry.label === "Save as PDF", "the thread menu has Save as PDF")
                  test.shell.readerActions.menu.close()
              } },
            { what: "the menu closes", until: () => !test.shell.readerActions.menu.visible,
              then: () => click(more()) },
            { what: "the message's More offers it", until: () => entry("savePdf"),
              then: () => click(entry("savePdf")) },
            { what: "the save dialog opens with the subject", until: () => test.shell.readerActions.pdfDialog?.visible,
              then: () => {
                  const dialog = test.shell.readerActions.pdfDialog
                  check(decodeURIComponent(dialog.selectedFile.toString()).endsWith("/Your receipt from Flyrail.pdf"), "named after the subject: " + dialog.selectedFile)
                  check(dialog.request.message > 0, "the message, not the thread")
                  check(dialog.request.blockRemote === test.shell.messageStack.blockRemoteImages, "the reader's image rule")
                  // Qt's own dialog takes its selection from its file view: the test sends the
                  // answer ReaderActions handles.
                  dialog.selectedFile = test.target
                  dialog.accepted()
                  dialog.close()
              } },
            { what: "the PDF is written", until: () => test.saved !== null,
              then: () => {
                  check(test.saved.ok, "saved: " + test.saved.detail)
                  check(test.saved.detail.endsWith("/hyperbox-tst-save.pdf"), "the file's URL: " + test.saved.detail)
              } },
            { what: "the accepted dialog is destroyed", timeout: 5000, until: () => test.shell.readerActions.pdfDialog === null,
              then: () => test.shell.readerActions.savePdf(test.shell.currentThread, -1, "Another subject") },
            { what: "the next save suggests the new subject", until: () => test.shell.readerActions.pdfDialog?.visible,
              then: () => {
                  const dialog = test.shell.readerActions.pdfDialog
                  check(decodeURIComponent(dialog.selectedFile.toString()).endsWith("/Another subject.pdf"), "the new subject: " + dialog.selectedFile)
                  dialog.reject()
              } },
            { what: "the rejected dialog is destroyed", timeout: 5000, until: () => test.shell.readerActions.pdfDialog === null,
              then: () => console.info("Save as PDF verified") },
        ]
    }
}
