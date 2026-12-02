import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Images in the composer's text, with real keys and clicks. Ctrl V
// with an image on the clipboard puts it in the text at the caret, Best fit, as a part of the
// draft (no file chip); the send limit counts it. A click on it makes it Small. A pop out shows
// it in the window. Deleted, it leaves the draft; an undo brings it back and the draft takes it
// again from its file. A drop on the text puts images in it and attaches other files. A saved
// draft opens again with its images in the text. Plain text
// mode makes the image an attached file, and the send carries it.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property var compose: shell.compose
    readonly property var sheet: compose.sheet
    readonly property var outbox: JSON.parse(Composer.outboxJson)
    readonly property url wide: Qt.resolvedUrl("../../../ui/tests/fixtures/wide-image.png")
    readonly property url pdf: Qt.resolvedUrl("../../../demo/files/lease-2027.pdf")
    property var win: null
    property var queued: null
    property string draftId

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    TestEvent { id: events }
    AttachmentFiles { id: files }
    function key(k, modifiers = Qt.NoModifier) { events.keyClick(k, modifiers, -1) }
    function type(text) { for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1) }
    function find(item, match) {
        for (const c of item.children) {
            if (match(c)) return c
            const found = find(c, match)
            if (found) return found
        }
        return null
    }
    function current() { return test.win ? test.win.state : compose.sheetState }
    function inline() { return test.current()?.inlineFiles ?? [] }
    function editor() { return test.win ? test.win.form.bodyEditor : sheet.bodyEditor }
    function imageBox() { return test.editor().format.imageAt(test.editor().format.imageIds().length ? 6 : -1) }
    function clickImage() {
        const box = test.imageBox()
        events.mouseClick(test.editor(), test.editor().leftPadding + box.x + box.width / 2, test.editor().topPadding + box.y + box.height / 2,
                          Qt.LeftButton, Qt.NoModifier, -1)
    }
    function menu() { return test.editor().imageMenu.item }
    function choose(name) {
        const item = find(menu().contentItem, i => i.objectName === name)
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    Connections {
        target: Composer
        function onOutboxRead(id, json) { test.queued = json ? JSON.parse(json) : null }
    }

    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    StepDriver {
        id: driver
        windows: compose.windowPool
        timeout: 4000
        steps: [
            { what: "the first thread is open", until: () => shell.thread !== null && compose.message >= 0, then: () => key(Qt.Key_C) },
            { what: "C opens the sheet", until: () => sheet.opened, then: () => {
                  sheet.subject = "Screenshot"
                  sheet.recipientEditor.toInput.text = "lina@example.com"
                  sheet.bodyEditor.forceActiveFocus()
                  type("Look: ")
                  files.copyFile(test.wide, true)
              } },
            { what: "the image is on the clipboard", until: () => Composer.clipboardAttachments() !== "", then: () => key(Qt.Key_V, Qt.ControlModifier) },
            { what: "Ctrl V puts it in the text at the caret", until: () => sheet.bodyEditor.format.imageIds().length === 1, then: () => {
                  check(sheet.bodyEditor.format.html().startsWith("<p>Look: <img src=\"cid:") && sheet.bodyEditor.cursorPosition === 7,
                        "after the typed words, the caret after it: " + sheet.bodyEditor.format.html())
                  check((test.current().attachments ?? []).length === 0 && test.inline().length === 1, "a part of the draft, not a file chip")
              } },
            { what: "the draft stores it", until: () => test.inline()[0]?.state === "ready" && test.inline()[0].size > 0 && test.imageBox().width > 100, then: () => {
                  check(test.inline()[0].contentId === sheet.bodyEditor.format.imageIds()[0], "under the id the text shows")
                  check(compose.fileStatus(test.current()) === "", "it can be sent")
                  const big = Object.assign({}, test.current(), { inlineFiles: [Object.assign({}, test.inline()[0], { size: 400000000 })] })
                  check(compose.fileStatus(big).includes("sending limit"), "the send limit counts images in the text: " + compose.fileStatus(big))
                  clickImage()
              } },
            { what: "a click opens the image's menu", until: () => menu()?.opened, then: () => choose("imageSmall") },
            { what: "Small makes it at most 240 px", until: () => !menu().visible && sheet.bodyEditor.format.html().includes("max-width:240px"), then: () => {
                  key(Qt.Key_Return, Qt.ControlModifier | Qt.ShiftModifier)
              } },
            { what: "a pop out shows it in the window", until: () => compose.windows.length === 1 && compose.windows[0].visible, then: () => {
                  test.win = compose.windows[0]
                  check(test.editor().format.imageIds().length === 1 && test.editor().format.html().includes("max-width:240px"), "the image, Small: " + test.editor().format.html())
                  check(test.inline().length === 1 && test.inline()[0].state === "ready", "the window's draft holds it")
              } },
            { what: "the window shows the image", until: () => test.win.active && Math.round(test.imageBox().width) === 240, then: () => {
                  test.editor().remove(6, 7)
                  test.win.writer.flush()
              } },
            { what: "deleted, it leaves the draft", until: () => test.inline().length === 0 && test.win.writer.statusText === qsTr("Draft saved"), then: () => {
                  test.editor().undo()
                  test.win.writer.flush()
              } },
            { what: "an undo brings it back into the draft", until: () => test.inline().length === 1 && test.inline()[0].state === "ready", then: () => {
                  check(test.editor().format.imageIds().length === 1, "the text shows it again")
                  // A drop of an image and a document on the text.
                  const drop = find(test.win.form, i => i.objectName === "composeBodyDrop")
                  const event = { urls: [test.wide, test.pdf], formats: ["text/uri-list"], keys: [], x: 16, y: 20, accepted: false,
                                  accept: () => { event.accepted = true } }
                  drop.enterFiles(event)
                  check(drop.instruction === qsTr("Drop to attach 2 files"), "a mixed drop says it attaches: " + drop.instruction)
                  drop.dropFiles(event)
              } },
            { what: "the image goes in the text and the document is attached", until: () => test.editor().format.imageIds().length === 2 && (test.current().attachments ?? []).length === 1, then: () => {
                  check(test.current().attachments[0].name === "lease-2027.pdf", "the document is a chip: " + JSON.stringify(test.current().attachments))
                  check(test.editor().format.imageAt(0).id !== undefined, "the image goes where it was dropped: the text's start: " + test.editor().format.html())
              } },
            { what: "both images are stored", until: () => test.inline().length === 2 && test.inline().every(f => f.state === "ready") && test.current().attachments[0].state === "ready", then: () => {
                  test.draftId = test.current().draftId
                  test.win.closeRequested()
              } },
            { what: "the window closes with its draft", until: () => !test.win.visible && compose.windows.length === 0, then: () => {
                  compose.toast.close()
                  compose.resumeDraft(test.draftId)
              } },
            { what: "the draft opens again with its images in the text", until: () => compose.windows.length === 1 && compose.windows[0].visible
                  && compose.windows[0].form.bodyEditor.format.imageIds().length === 2, then: () => {
                  test.win = compose.windows[0]
                  check(test.inline().length === 2 && test.current().attachments.length === 1, "two images and one chip: " + JSON.stringify(test.inline()))
              } },
            { what: "they show", until: () => test.win.active && test.editor().format.imageAt(0).width > 100, then: () => {
                  compose.setPlainText(test.win, true)
              } },
            { what: "plain text makes the images attached files", until: () => (test.current().attachments ?? []).length === 3 && test.inline().length === 0, then: () => {
                  check(test.editor().plainText && test.editor().format.imageIds().length === 0, "no image in plain text")
                  check(test.current().attachments.filter(f => f.name === "wide-image.png" || f.name === "image.png").length === 2, "two image chips: " + JSON.stringify(test.current().attachments.map(f => f.name)))
              } },
            { what: "the chips are stored", until: () => test.current().attachments.every(f => f.state === "ready"), then: () => {
                  test.editor().forceActiveFocus()
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "the send carries them", until: () => test.outbox.length === 1, then: () => Composer.readOutbox(test.outbox[0].id) },
            { what: "as three files", until: () => test.queued !== null && test.win.toast.opened, then: () => {
                  check(test.queued.files.length === 3, "two images and the document: " + JSON.stringify(test.queued.files))
                  test.win.requestActivate()
                  key(Qt.Key_Z)
              } },
            { what: "Z takes it back", until: () => test.outbox.length === 0 && compose.windows.length === 1, then: () => test.win.form.discardClicked() },
            { what: "the window goes", until: () => !test.win.visible, then: () => compose.toast.close() },
        ]
    }
}
