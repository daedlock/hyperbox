import QtCore
import QtQuick
import QtQuick.Layouts
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Attachment tiles and the previewer (HB-142,
// product/journeys/attachments.md, artboards AttachmentChips and AttachmentPreview) on the demo
// thread "Contract draft v3", which has one file of each kind. It uses real input: the tile's
// preview icon, Space on a focused tile, Left and Right, the header's Next, Ctrl S, Esc, and
// presses on the scrim. Opened folders are recorded, not launched.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var opened: []
    property var toasts: []

    width: 1280
    height: 800

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function openThread(subject) {
        for (let i = 0; i < inbox.threadCount; i++)
            if (inbox.data(inbox.index(i, 0), 0x0100 + 2) === subject) return reader.open(inbox.threadId(i))
        console.error("FAIL: no thread " + subject)
    }
    function find(item, type, match) {
        if (!item) return null
        if (item.toString().startsWith(type) && (!match || match(item))) return item
        for (const child of item.children) {
            const found = find(child, type, match)
            if (found) return found
        }
        return null
    }
    function byName(item, name) { return find(item, "", i => i.objectName === name) }
    function cards() { return stack.children.filter(c => c.toString().startsWith("MessageCard") && c.visible) }
    function card() { return cards()[cards().length - 1] }
    function message() { return stack.messages.length > 0 ? stack.messages[stack.messages.length - 1] : null }
    function tile(i) { return card() ? card().attachmentTile(i) : null }
    function preview() { return stack.previewer }
    function viewer() { return preview().viewer }
    function key(k, modifiers) { input.keyClick(k, modifiers ?? Qt.NoModifier) }
    function click(item) {
        check(item !== null && item.visible, "a control to click")
        if (item) input.mouseClick(item)
    }

    ThreadListModel { id: inbox }
    ThreadReader { id: reader }

    ReaderPane {
        id: pane
        anchors.fill: parent
        MessageStack {
            id: stack
            Layout.fillWidth: true
            messages: reader.json.length > 0 ? JSON.parse(reader.json).messages : []
            openMessages: {
                const open = {}
                if (messages.length > 0) open[messages[messages.length - 1].id] = true
                return open
            }
            reader: reader
            flickable: pane.flickable
            onOpenUrl: link => test.opened = test.opened.concat([link.toString()])
            onToast: options => test.toasts = test.toasts.concat([options.message])
        }
    }

    TestCase { id: input; when: false }

    readonly property string saveTo: "file:///tmp/hyperbox-preview-test-redlines.txt"

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the demo syncs", until: () => inbox.threadCount === 16,
              then: () => test.openThread("Contract draft v3") },
            { what: "the message shows its 8 files as tiles", until: () => test.message()?.attachments.length === 8 && test.tile(7) !== null,
              then: () => {
                  const names = test.card().attachments.map(a => a.name)
                  check(names[1] === "balcony.jpg" && names[2] === "lease-2027.pdf", "the files in order, got " + names)
                  check(test.card().attachments[1].kind === "image" && test.card().attachments[2].kind === "pdf", "kinds from the names")
                  check(test.card().attachments[5].runsCode && test.card().attachments[5].kind === "code", "the script is text that can run")
                  check(test.tile(1).width === 168 && test.tile(1).height === 140, "a 168px tile with a 104px thumbnail and a 36px foot, got " + test.tile(1).width + "×" + test.tile(1).height)
                  check(test.byName(test.card(), "saveAll").text === "Save all (8)", "Save all with the count")
                  // The pointer over the tile shows its actions; the preview icon opens the previewer.
                  pane.flickable.contentY = pane.flickable.contentHeight - pane.flickable.height
              } },
            { what: "the tile is in view", until: () => test.tile(1).mapToItem(test, 0, 0).y + 140 < test.height,
              then: () => {
                  input.mouseMove(test.tile(1), 84, 50)
                  test.click(test.tile(1).previewButton)
              } },
            { what: "the preview icon opens the previewer, with the image", until: () => test.preview().visible && test.preview().phase === "ready"
                  && test.viewer() && test.viewer().status === Image.Ready,
              then: () => {
                  const p = test.preview()
                  check(p.index === 1 && p.files.length === 8, "file 2 of 8")
                  check(p.meta === "JPEG · 1600 × 1200 · 29 KB" || p.meta === "JPEG · 1600 × 1200 · 29 KB", "the meta with the image size, got " + JSON.stringify(p.meta))
                  check(p.viewer.zoomLabel === "Fit", "the image fits")
                  test.key(Qt.Key_Equal, Qt.ControlModifier)
                  check(p.viewer.zoom > 0 && p.viewer.zoomLabel !== "Fit", "Ctrl + zooms in, got " + p.viewer.zoomLabel)
                  test.key(Qt.Key_0, Qt.ControlModifier)
                  check(p.viewer.zoomLabel === "Fit", "Ctrl 0 fits again")
                  // Ctrl C with no selection copies the file.
                  test.key(Qt.Key_C, Qt.ControlModifier)
                  check(p.toast.visible && p.toast.message === "Copied balcony.jpg", "the copy toast, got " + p.toast.message)
                  test.key(Qt.Key_Right)
              } },
            { what: "Right shows the next file, the PDF", until: () => test.preview().index === 2 && test.viewer()?.pageCount === 3,
              then: () => {
                  check(test.preview().meta.startsWith("PDF · 3 pages"), "the page count, got " + test.preview().meta)
                  // Space acts on the file (pages down) and never closes the previewer (owner).
                  test.key(Qt.Key_Space)
                  check(test.preview().visible, "Space does not close")
                  test.click(test.byName(test.preview().contentItem, "previewNext"))
              } },
            { what: "Next shows the text file", until: () => test.preview().index === 3 && test.preview().phase !== "loading",
              then: () => {
                  // After this step ends: the save dialog runs its own event loop.
                  Qt.callLater(() => test.key(Qt.Key_S, Qt.ControlModifier))
              } },
            { what: "Ctrl S asks where to save", until: () => stack.saveDialog.visible,
              then: () => {
                  check(/\/redlines\.txt$/.test(stack.saveDialog.selectedFile.toString()), "the dialog offers the name")
                  // Never the real Downloads folder: the test saves to its own file, as Accept does.
                  stack.saveDialog.reject()
                  // The dialog was its own window; without a window manager nothing activates ours.
                  test.Window.window.requestActivate()
                  stack.save(test.message().id, test.message().attachments[3].part, "redlines.txt", test.saveTo)
              } },
            { what: "the save shows its toast in the previewer", until: () => test.preview().toast.visible
                  && test.preview().toast.message === "Saved redlines.txt",
              then: () => {
                  check(test.byName(test.preview().contentItem, "previewStage").activeFocus, "focus is back on the stage")
                  test.key(Qt.Key_Escape)
              } },
            { what: "Esc closes, and focus goes to the tile of the file shown", until: () => !test.preview().visible && test.tile(3).activeFocus,
              then: () => {
                  check(test.tile(3).focusWithin, "the tile shows its actions")
                  test.key(Qt.Key_Left)
                  check(test.tile(2).activeFocus, "Left moves to the previous tile")
                  test.key(Qt.Key_Space)
              } },
            { what: "Space on a focused tile opens the previewer", until: () => test.preview().visible && test.preview().index === 2,
              then: () => {
                  // A press on the panel that ends on the scrim does not close it.
                  const stage = test.byName(test.preview().contentItem, "previewStage")
                  input.mousePress(stage, 40, 40)
                  input.mouseRelease(test.preview().contentItem, 10, 10)
                  check(test.preview().visible, "a press on the panel keeps it open")
                  // A press and a release on the scrim close it.
                  input.mouseClick(test.preview().contentItem, 10, 10)
              } },
            { what: "a click on the scrim closes", until: () => !test.preview().visible && test.tile(2).activeFocus,
              then: () => {
                  // The attached message, by the keyboard: Right to its tile, then Enter.
                  for (let i = 2; i < 7; i++) test.key(Qt.Key_Right)
                  check(test.tile(7).activeFocus, "Right walks the tiles to the last one")
                  test.key(Qt.Key_Return)
              } },
            { what: "an attached message shows as a card with its own file", until: () => test.preview().visible && test.preview().index === 7
                  && test.viewer()?.mail?.subject === "Re: Lease renewal 2027",
              then: () => {
                  check(test.viewer().mail.files.length === 1 && test.viewer().mail.files[0].name === "heating-check.txt", "its file")
                  const inner = test.find(test.viewer(), "AttachmentTile")
                  input.mouseMove(inner, 84, 50)
                  test.click(inner.previewButton)
              } },
            { what: "its file previews one level down", until: () => test.preview().nested !== null && test.viewer()?.text?.startsWith("Heating check"),
              then: () => {
                  check(test.byName(test.preview().contentItem, "previewBack").visible, "Back shows")
                  check(!test.byName(test.preview().contentItem, "previewNext").visible, "no Next one level down")
                  test.key(Qt.Key_Escape)
              } },
            { what: "Esc goes back one level first", until: () => test.preview().nested === null && test.viewer()?.mail !== undefined,
              then: () => {
                  check(test.preview().visible, "the previewer stays open")
                  test.key(Qt.Key_Escape)
              } },
            { what: "then Esc closes", until: () => !test.preview().visible && test.tile(7).activeFocus,
              then: () => Qt.callLater(() => test.click(test.byName(test.card(), "saveAll"))) },
            { what: "Save all asks for a folder", until: () => stack.folderDialog.visible,
              then: () => {
                  stack.folderDialog.reject()
                  // The test's own temporary folder, never the real Downloads.
                  stack.saveAllTo(test.message().id, StandardPaths.writableLocation(StandardPaths.TempLocation))
              } },
            { what: "Save all saves every file", until: () => test.toasts[test.toasts.length - 1] === "Saved 8 files",
              then: () => {} },
        ]
    }
}
