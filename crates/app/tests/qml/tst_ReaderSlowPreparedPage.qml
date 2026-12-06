import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// A page prepared for the thread likely next can still be laying out when the thread opens (a long
// newsletter takes half a second on the one layout thread). The card takes that page and waits for
// its layout: it never lays the same document out a second time in a page of its own.
Item {
    id: test
    width: 900
    height: 900
    readonly property bool busy: driver.busy

    // A long document: its layout outlasts the frames between the read-ahead and the open.
    function page(id) {
        return "<!doctype html><body style='margin:0;padding:16px;font:14px/22px sans-serif'>"
            + Array(2500).fill("<p>Message " + id + " with a paragraph of text that wraps over the line, and more words after it.</p>").join("") + "</body>"
    }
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

    Component.onCompleted: {
        Theme.motionScale = 1
        show(10)
    }
    StepDriver {
        id: driver
        timeout: 20000
        steps: [
            { what: "thread 10 shows its page", until: () => test.body()?.ready, then: () => stack.prepareThread(20) },
            { what: "thread 20's page is on the shelf, still laying out", until: () => test.shelved(2) !== null, then: () => {
                test.prepared = test.shelved(2)
                check(!test.prepared.measured, "the prepared page is still laying out when the thread opens")
                stack.pin(20)
                test.show(20)
            }},
            { what: "thread 20 shows the prepared page", until: () => test.body()?.ready, then: () => {
                check(test.body().page === test.prepared, "the card took the page still laying out, it made no page of its own")
                check(test.prepared.layouts === 1, "the document laid out once, got " + test.prepared.layouts)
                check(test.shelved(2) === null, "the taken page left the shelf")
            }},
        ]
    }
}
