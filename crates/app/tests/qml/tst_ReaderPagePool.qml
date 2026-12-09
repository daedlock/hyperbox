import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The page pool: the newest message of a thread likely next (a neighbor read ahead, the row under
// the pointer) gets its page on the stack's shelf before the thread opens; when it opens, its card
// takes that page (no new view), so the page shows in the next frame with no skeleton. The page of
// the thread you leave waits on the shelf too, and the page of the thread that opens is pinned:
// preparing its new neighbors never pushes it out. When the app gives memory back, the shelf lets
// its pages go.
Item {
    id: test
    width: 900
    height: 900
    readonly property bool busy: driver.busy

    function page(id) {
        return "<!doctype html><body style='margin:0;padding:16px;font:14px/22px sans-serif'>"
            + Array(10).fill("<p>Message " + id + " with a paragraph of text.</p>").join("") + "</body>"
    }
    // Threads 10, 20, 30 and 40, one message each (1, 2, 3, 4).
    ThreadReader {
        id: reader
        function requestBodies(thread, ids, preload) {}
        function html(message, images, look, themed) { return test.page(message) }
        function newestPage(thread) { return thread > 0 ? JSON.stringify({ message: thread / 10, plain: false }) : "" }
    }
    ReaderPane {
        id: pane
        anchors.fill: parent
        MessageStack {
            id: stack
            Layout.fillWidth: true
            reader: reader
            flickable: pane.flickable
            preparedPages: 2
            openMessages: messages.length ? ({ [messages[0].id]: true }) : ({})
        }
    }
    function message(id) {
        return { id, date: 1700000000 + id * 60, size: 4096, from: "Sender " + id, to_line: "to you",
                 images_from: "", remote_content: false, snippet: "Message " + id, loading: false,
                 html: true, plain: false, body: [], attachments: [],
                 sender: { name: "Sender " + id, email: "sender" + id + "@example.com" } }
    }
    function show(thread) { stack.messages = [message(thread / 10)] }
    function body() {
        const find = item => {
            if (item instanceof HtmlBody) return item
            for (const child of item.children) {
                const found = find(child)
                if (found) return found
            }
            return null
        }
        return find(stack.newestCard)
    }
    function shelved(id) { return stack.shelfPages.find(e => e.message === id)?.page ?? null }
    function check(ok, msg) { if (!ok) console.error("FAIL: " + msg) }
    property var prepared: null
    property int skeletonFrames: 0
    property bool watching: false
    FrameAnimation {
        running: test.watching
        onTriggered: {
            const skeleton = test.body()?.children.find(c => c.objectName === "bodyLoadingStatus")
            if (skeleton?.shown) test.skeletonFrames++
        }
    }

    Component.onCompleted: {
        Theme.motionScale = 1
        show(10)
    }
    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "thread 10 shows its page", until: () => test.body()?.ready, then: () => {
                check(stack.pageWidth > 0, "the stack knows its page width")
                stack.prepareThread(20)
            }},
            { what: "thread 20's page is prepared on the shelf", until: () => test.shelved(2)?.measured, then: () => {
                test.prepared = test.shelved(2)
                stack.pin(20)
                // Its new neighbors (30, 40) are prepared as it opens: the pinned page stays.
                stack.prepareThread(30)
                stack.prepareThread(40)
            }},
            { what: "the new neighbors are prepared", until: () => test.shelved(3)?.measured && test.shelved(4)?.measured, then: () => {
                check(test.shelved(2) === test.prepared, "the pinned page stays while new neighbors are prepared")
                test.watching = true
                test.show(20)
            }},
            { what: "thread 20 shows the prepared page", until: () => test.body()?.ready, then: () => {
                check(test.body().page === test.prepared, "the card took the prepared page, it made no new view")
                check(test.skeletonFrames === 0, "a prepared page shows no skeleton, got " + test.skeletonFrames + " frames")
                check(test.shelved(1) !== null, "the page of the thread left waits on the shelf")
                check(test.shelved(2) === null, "the taken page left the shelf")
                test.show(10)
            }},
            { what: "going back takes the kept page", until: () => test.body()?.ready, then: () => {
                check(test.shelved(1) === null, "thread 10 took its kept page back")
                check(stack.shelfPages.filter(e => e.prepared).length <= 2, "at most 2 prepared pages stay, got "
                      + stack.shelfPages.filter(e => e.prepared).length)
                check(stack.shelfPages.length > 0, "pages wait on the shelf")
                test.prepared = test.body().page
                // The app gives memory back (every window hidden for a while): the shelf empties.
                test.prepared.releaseMemory()
            }},
            { what: "the shelf lets its pages go, the page on show stays", until: () => stack.shelfPages.length === 0, then: () => {
                check(test.body().page === test.prepared && test.body().ready, "the card keeps its page")
                check(test.prepared.hasDocument(), "the page on show keeps its document")
                stack.prepareThread(30)
            }},
            { what: "a later read ahead prepares a page again", until: () => test.shelved(3)?.measured },
        ]
    }
}
