// env: HYPERBOX_DEMO_STATE=slow-files
import QtQuick
import QtQuick.Layouts
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Real progress, cancel and the attachment cache, on the
// demo thread "Contract draft v3" whose files each take 4 s to arrive (`slow-files`). The tile
// shows "40%" and the previewer "Downloading · 12 KB of 29 KB" while the image arrives; closing
// the previewer on the PDF cancels its download; a second reader (as after a restart: it has
// nothing in its own state) finds the image in the cache with its thumbnail, and not the PDF.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var seenPercents: []
    property real cancelledAt: 0
    readonly property var threadReader: reader
    readonly property var firstStack: stack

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
    function cards(s) { return s.children.filter(c => c.toString().startsWith("MessageCard") && c.visible) }
    function tile(s, i) {
        const all = cards(s)
        return all.length > 0 ? all[all.length - 1].attachmentTile(i) : null
    }
    function messageId() { return stack.messages[stack.messages.length - 1].id }
    function part(i) { return stack.messages[stack.messages.length - 1].attachments[i].part }
    function stateOf(s, i) { return s.fileState(messageId(), part(i)) }

    ThreadListModel { id: inbox }
    ThreadReader { id: reader }

    RowLayout {
        anchors.fill: parent
        ReaderPane {
            id: pane
            Layout.fillWidth: true
            Layout.fillHeight: true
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
        // The second reader: made only after the first one is done.
        Loader {
            id: second
            active: false
            Layout.fillWidth: true
            Layout.fillHeight: true
            sourceComponent: ReaderPane {
                id: pane2
                readonly property alias stack: stack2
                MessageStack {
                    id: stack2
                    Layout.fillWidth: true
                    messages: test.firstStack.messages
                    openMessages: test.firstStack.openMessages
                    reader: test.threadReader
                    flickable: pane2.flickable
                }
            }
        }
    }

    TestCase { id: input; when: false }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the demo syncs", until: () => inbox.threadCount === 16,
              then: () => test.openThread("Contract draft v3") },
            { what: "the message shows its files", until: () => stack.messages.length > 0 && test.tile(stack, 2) !== null,
              then: () => {
                  check(test.tile(stack, 1).thumbnailSource.toString() === "", "no thumbnail before the download")
                  stack.preview(test.messageId(), 1)
              } },
            { what: "the previewer shows the image's real progress", until: () => stack.previewer.progressText.includes(" of "),
              then: () => check(/^\d+(\.\d)? (B|KB) of 29 KB$/.test(stack.previewer.progressText.replace(/ /g, " ")),
                                "the previewer counts bytes, got " + stack.previewer.progressText) },
            { what: "the tile shows a percent", until: () => {
                  const t = test.tile(stack, 1)
                  const p = t.phase === "downloading" ? t.progress : -1
                  if (p > 0 && p < 100 && !test.seenPercents.includes(p)) test.seenPercents = test.seenPercents.concat([p])
                  return test.seenPercents.length >= 2
              }, then: () => {} },
            { what: "the image arrives", until: () => stack.previewer.phase === "ready",
              then: () => {
                  // The tile needs no restart for it: a PDF tile shows no page without one.
                  check(test.tile(stack, 1).thumbnailSource.toString().startsWith("file:"), "the download brings the thumbnail")
                  stack.previewer.navigate(2)
              } },
            { what: "the PDF starts to download", until: () => (test.stateOf(stack, 2).received ?? 0) > 0,
              then: () => {
                  test.cancelledAt = Date.now()
                  input.keyClick(Qt.Key_Escape)
              } },
            { what: "closing the previewer stops the PDF", until: () => !stack.previewer.visible,
              then: () => check(test.stateOf(stack, 2).phase === "rest", "the PDF tile rests, got " + test.stateOf(stack, 2).phase) },
            // Longer than the rest of the PDF's 4 s: a download that went on would be cached now.
            { what: "the PDF's download time passes", until: () => Date.now() - test.cancelledAt > 4500,
              then: () => second.active = true },
            { what: "the second reader finds the image in the cache, with its thumbnail",
              until: () => second.item && test.tile(second.item.stack, 1)?.thumbnailSource.toString().startsWith("file:"),
              then: () => {
                  const s2 = second.item.stack
                  check(String(test.stateOf(s2, 1).source ?? "").startsWith("file:"), "the image file is here")
                  check(String(test.stateOf(s2, 2).source ?? "") === "", "the cancelled PDF is not in the cache")
              } },
        ]
    }
}
