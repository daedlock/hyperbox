import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The page of the thread you leave keeps its document on the shelf. As the thread changes, the
// card's message goes before the card does, and the body's request with it; the page must not lose
// its document then (it laid out nothing more, and the read-ahead of the thread you left, a
// neighbor of the new one, laid the same document out again in a page of its own).
Item {
    id: test
    width: 900
    height: 900
    readonly property bool busy: driver.busy

    function page(id) {
        return "<!doctype html><body style='margin:0;padding:16px;font:14px/22px sans-serif'>"
            + Array(10).fill("<p>Message " + id + " with a paragraph of text.</p>").join("") + "</body>"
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
    property var leftPage: null

    Component.onCompleted: {
        Theme.motionScale = 1
        show(10)
    }
    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "thread 10 shows its page", until: () => test.body()?.ready, then: () => {
                test.leftPage = test.body().page
                test.show(20)
            }},
            { what: "thread 20 shows, and the page left waits on the shelf", until: () => test.body()?.ready && test.shelved(1) !== null, then: () => {
                check(test.shelved(1) === test.leftPage, "the page that showed thread 10 is on the shelf")
                check(test.leftPage.html === test.page(1), "the page kept its document, has " + test.leftPage.html.length + " chars")
                check(test.leftPage.layouts === 1, "the page laid out once, got " + test.leftPage.layouts)
                // Thread 10 is a neighbor of 20: its read-ahead wants the page it already has.
                stack.prepareThread(10)
            }},
            { what: "the read-ahead takes the kept page as it is", until: () => test.shelved(1) !== null, then: () => {
                check(test.shelved(1) === test.leftPage, "no new page was made for the document on the shelf")
                check(stack.shelfPages.filter(e => e.message === 1).length === 1, "one page for message 1 on the shelf")
                stack.pin(10)
                test.show(10)
            }},
            { what: "going back shows the kept page with no new layout", until: () => test.body()?.ready, then: () => {
                check(test.body().page === test.leftPage, "thread 10 took its kept page back")
                check(test.leftPage.layouts === 1, "the kept page needed no layout, got " + test.leftPage.layouts)
            }},
        ]
    }
}
