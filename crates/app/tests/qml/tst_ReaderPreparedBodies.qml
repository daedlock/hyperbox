import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// A collapsed card that may open next (the keyboard focus rests on it) loads its page hidden, so a
// click shows the page at once, at its final height. Each page is a Chromium renderer process: only
// `preparedPages` stay, the newest ones, and 0 prepares none.
Item {
    id: test
    width: 760
    height: 700
    readonly property bool busy: stepDriver.busy

    ThreadReader {
        id: driver
        function requestBodies(thread, ids, preload) {}
        function html(message, images, look, themed) {
            return "<!doctype html><body style='margin:0'><div style='font:14px sans-serif;height:300px'>Body " + message + "</div></body>"
        }
    }
    ReaderPane {
        id: pane
        anchors.fill: parent
        MessageStack {
            id: stack
            Layout.fillWidth: true
            reader: driver
            flickable: pane.flickable
            preparedPages: 2
        }
    }
    function message(i) {
        return { id: i, date: 0, size: 512, from: "Octocat", to_line: "test@example.com", images_from: "",
                 remote_content: false, snippet: "Comment " + i, loading: false, html: true, plain: false,
                 body: [], attachments: [], sender: { name: "Octocat", email: "octocat@example.com" } }
    }
    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function all(item, match, acc) {
        acc = acc || []
        if (!item) return acc
        if (match(item)) acc.push(item)
        for (const child of item.children) all(child, match, acc)
        return acc
    }
    function card(id) { return all(stack, i => i.messageStackCard === true && i.messageId === id)[0] }
    function body(id) { return all(card(id), i => i.objectName === "bodyLoadingStatus")[0]?.parent ?? null }
    // The ids of the collapsed cards that hold a body.
    function preparedIds() {
        return all(stack, i => i.messageStackCard === true && i.collapsed)
            .filter(c => all(c, i => i.objectName === "messageBodyLoader" && i.active).length > 0)
            .map(c => c.messageId).sort()
    }
    function same(a, b) { return JSON.stringify(a) === JSON.stringify(b) }
    property real focusedAt: 0

    Component.onCompleted: {
        Theme.motionScale = 1
        stack.messages = [1, 2, 3, 4].map(i => message(i))
    }
    StepDriver {
        id: stepDriver
        timeout: 8000
        steps: [
            { what: "four collapsed cards", until: () => test.all(stack, i => i.messageStackCard === true && i.collapsed).length === 4,
              then: () => {
                  test.check(test.same(test.preparedIds(), []), "no page before any intent, got " + JSON.stringify(test.preparedIds()))
                  test.card(1).focusHeader(Qt.TabFocusReason)
              } },
            { what: "the focused card is prepared", until: () => test.same(test.preparedIds(), [1]), then: () => test.card(2).focusHeader(Qt.TabFocusReason) },
            { what: "a second card is prepared", until: () => test.same(test.preparedIds(), [1, 2]), then: () => test.card(3).focusHeader(Qt.TabFocusReason) },
            { what: "the oldest goes at the limit", until: () => test.same(test.preparedIds(), [2, 3]) },
            { what: "the prepared page measures while hidden", until: () => test.body(3)?.ready === true, then: () => {
                  test.check(test.card(3).collapsed, "the card stays collapsed while its page prepares")
                  stack.openMessages = { 3: true }
              } },
            { what: "the prepared card opens", until: () => !test.card(3).collapsed, then: () => {
                  const opened = test.card(3)
                  const page = test.body(3)
                  test.check(page.ready, "a prepared page is ready when its card opens")
                  const skeleton = page.children.find(c => c.objectName === "bodyLoadingStatus")
                  test.check(!skeleton.shown && !skeleton.pending, "a prepared page opens with no skeleton")
                  test.check(opened.naturalSpace === opened.targetSpace(), "a prepared page opens to its final height")
                  test.check(test.same(test.preparedIds(), [2]), "an opened card leaves the prepared list, got " + JSON.stringify(test.preparedIds()))
                  stack.preparedPages = 0
              } },
            { what: "off drops the prepared pages", until: () => test.same(test.preparedIds(), []), then: () => {
                  test.card(4).focusHeader(Qt.TabFocusReason)
                  test.focusedAt = Date.now()
              } },
            { what: "off prepares nothing", until: () => Date.now() - test.focusedAt > 300, then: () => {
                  test.check(test.same(test.preparedIds(), []), "Off prepares no page, got " + JSON.stringify(test.preparedIds()))
              } },
        ]
    }
}
