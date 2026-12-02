import QtCore
import QtQuick
import QtQuick.Layouts
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Zoom in the previewer (artboard AttachmentPreview) with the input
// a desktop sends, through Qt's platform path: Ctrl and the wheel, Ctrl and a two-finger scroll, a
// touchpad pinch. Each one zooms the file shown, anywhere on the stage, and none reaches the
// reader below the previewer (its mail page zoomed in place of the file).
Item {
    id: test
    readonly property bool busy: driver.busy
    // Zoom input that went below the previewer.
    property int leaked: 0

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
        }
    }

    TestCase { id: input; when: false }

    // Stands where the reader's mail page is: an item below the previewer that takes zoom input.
    Item {
        anchors.fill: parent
        WheelHandler {
            acceptedModifiers: Qt.ControlModifier
            acceptedDevices: PointerDevice.Mouse | PointerDevice.TouchPad
            onWheel: test.leaked++
        }
        PinchHandler {
            target: null
            onActiveChanged: if (active) test.leaked++
        }
    }

    function stage() { return byName(preview().contentItem, "previewStage") }
    // A point of the stage, in the window: `fx`, `fy` are shares of its size.
    function at(fx, fy) { return stage().mapToItem(null, stage().width * fx, stage().height * fy) }
    function ctrlWheel(fx, fy, notches) {
        const p = at(fx, fy)
        WheelInput.sendCtrl(p.x, p.y, 0, 120 * notches, Qt.NoScrollPhase, false)
    }
    function ctrlFingers(fx, fy, pixels) {
        const p = at(fx, fy)
        WheelInput.sendCtrl(p.x, p.y, 0, 0, Qt.ScrollBegin, true)
        WheelInput.sendCtrl(p.x, p.y, pixels, 12 * pixels, Qt.ScrollUpdate, true)
        WheelInput.sendCtrl(p.x, p.y, 0, 0, Qt.ScrollEnd, true)
    }
    function pinch(fx, fy, scale) {
        const p = at(fx, fy)
        WheelInput.pinch(p.x, p.y, scale)
    }
    // Each zoom input on the viewer `what`, from fit each time.
    function zoomEach(what) {
        const v = viewer()
        const fit = v.scale
        ctrlWheel(0.5, 0.5, 1)
        check(v.zoom > fit, what + ": Ctrl and the wheel zoom in, got " + v.zoomLabel)
        ctrlWheel(0.5, 0.5, -3)
        check(v.zoom > 0 && v.zoom < fit, what + ": Ctrl and the wheel zoom out, got " + v.zoomLabel)
        v.fit()
        ctrlFingers(0.5, 0.5, 20)
        check(v.zoom > fit, what + ": Ctrl and two fingers zoom in, got " + v.zoomLabel)
        v.fit()
        pinch(0.5, 0.5, 1.5)
        check(Math.abs(v.zoom - Math.min(fit * 1.5, v.steps[v.steps.length - 1])) < 0.01, what + ": a pinch to 150% of fit, got " + v.zoom + " from " + fit)
        v.fit()
        // In the stage's padding, beside the file.
        ctrlWheel(0.005, 0.5, 1)
        check(v.zoom > fit, what + ": Ctrl and the wheel zoom from the stage's edge, got " + v.zoomLabel)
        v.fit()
        pinch(0.005, 0.5, 1.5)
        check(v.zoom > fit, what + ": a pinch zooms from the stage's edge, got " + v.zoomLabel)
        v.fit()
        check(test.leaked === 0, what + ": no zoom input below the previewer, got " + test.leaked)
    }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the demo syncs", until: () => inbox.threadCount === 16,
              then: () => test.openThread("Contract draft v3") },
            { what: "the message shows its files", until: () => test.message()?.attachments.length === 8 && test.tile(7) !== null,
              then: () => pane.flickable.contentY = pane.flickable.contentHeight - pane.flickable.height },
            { what: "the tile is in view", until: () => test.tile(1).mapToItem(test, 0, 0).y + 140 < test.height,
              then: () => {
                  input.mouseMove(test.tile(1), 84, 50)
                  test.click(test.tile(1).previewButton)
              } },
            { what: "the previewer shows the image", until: () => test.preview().opened && test.preview().phase === "ready"
                  && test.viewer() && test.viewer().status === Image.Ready,
              then: () => {
                  test.zoomEach("image")
                  test.key(Qt.Key_Right)
              } },
            { what: "Right shows the PDF", until: () => test.preview().index === 2 && test.viewer()?.pageCount === 3,
              then: () => {
                  test.zoomEach("PDF")
                  test.key(Qt.Key_Right)
              } },
            { what: "Right shows the text file, which has no zoom", until: () => test.preview().index === 3 && test.preview().phase !== "loading" && test.viewer(),
              then: () => {
                  test.ctrlWheel(0.5, 0.5, 1)
                  test.ctrlFingers(0.5, 0.5, 20)
                  test.pinch(0.5, 0.5, 1.5)
                  // The scrim, outside the panel.
                  WheelInput.sendCtrl(10, 10, 0, 120, Qt.NoScrollPhase, false)
                  WheelInput.pinch(10, 10, 1.5)
                  check(test.leaked === 0, "no zoom input below the previewer from a file with no zoom or from the scrim, got " + test.leaked)
                  test.key(Qt.Key_Escape)
              } },
            { what: "Esc closes", until: () => !test.preview().visible,
              then: () => {} }
        ]
    }
}
