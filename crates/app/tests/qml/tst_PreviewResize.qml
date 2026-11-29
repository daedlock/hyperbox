import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The owner's crash (2026-11-12): the app window resized to a
// phone's width while the attachment previewer was open crashed in
// QQuickShaderEffectSource::itemGeometryChanged. This test opens the previewer on the image and
// on the PDF of "Contract draft v3" in the real app window (Main.qml) and resizes the window
// across width-medium (892 px) and down to 380 px several times, with frames in between. A
// crash fails the run (the capture tool exits without its image).
Item {
    id: test
    readonly property bool busy: driver.busy
    property int round: 0

    Main { id: main }

    property var shell: null
    function findShell() {
        const loader = find(main.contentItem, c => c.item?.listPane !== undefined && c.item?.compose !== undefined)
        return loader ? loader.item : null
    }
    readonly property var stack: shell ? shell.messageStack : null
    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function find(item, predicate) {
        if (!item) return null
        if (predicate(item)) return item
        for (const child of item.children) {
            const result = find(child, predicate)
            if (result) return result
        }
        return null
    }
    function rowOf(subject) {
        const threads = shell.threads
        for (let i = 0; i < threads.threadCount; i++)
            if (threads.data(threads.index(i, 0), 0x0100 + 2) === subject) return i
        return -1
    }
    function attachments() {
        const m = stack.messages
        return m.length > 0 ? (m[m.length - 1].attachments ?? []) : []
    }
    function indexOf(ext) { return attachments().findIndex(f => f.name.endsWith(ext)) }
    // Widths that cross width-medium both ways and reach a phone's width.
    readonly property var widths: [1280, 880, 900, 600, 380, 1000, 420, 892, 891, 1440, 380]
    property int widthStep: 0

    StepDriver {
        id: driver
        windows: [main]
        timeout: 8000
        steps: [
            { what: "the inbox shows", until: () => (shell = shell ?? findShell()) !== null && main.visible && rowOf("Contract draft v3") >= 0,
              then: () => {
                  main.width = 1280
                  main.height = 800
                  shell.listPane.listView.currentIndex = rowOf("Contract draft v3")
              } },
            { what: "the thread opens with its files", until: () => stack !== null && indexOf(".jpg") >= 0 && indexOf(".pdf") >= 0,
              then: () => stack.preview(stack.messages[stack.messages.length - 1].id, indexOf(".jpg")) },
            { what: "the image shows in the previewer", until: () => stack.previewer.visible && stack.previewer.phase === "ready",
              then: () => { widthStep = 0; resizer.start() } },
            { what: "the window resizes with the image open", until: () => !resizer.running,
              then: () => {
                  check(stack.previewer.visible, "the previewer stays open")
                  stack.previewer.navigate(indexOf(".pdf"))
              } },
            { what: "the PDF shows in the previewer", until: () => stack.previewer.phase === "ready" && stack.previewer.kind === "pdf",
              then: () => { widthStep = 0; resizer.start() } },
            { what: "the window resizes with the PDF open", until: () => !resizer.running,
              then: () => {
                  check(stack.previewer.visible, "the previewer stays open")
                  stack.previewer.close()
              } },
            { what: "the previewer closes", until: () => !stack.previewer.visible,
              then: () => { widthStep = 0; resizer.start() } },
            { what: "the window resizes after the previewer closed", until: () => !resizer.running,
              then: () => {} },
        ]
    }

    // One width each 120 ms: the layouts, the stack motion and the grow animation run between.
    Timer {
        id: resizer
        interval: 120
        repeat: true
        onTriggered: {
            if (test.widthStep >= test.widths.length) return stop()
            main.width = test.widths[test.widthStep++]
        }
    }
}
