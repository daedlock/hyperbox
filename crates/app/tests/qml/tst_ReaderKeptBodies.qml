import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// A card that closes keeps its page for a reopen (its selection, its loaded images), but each page
// is a Chromium renderer process: only the three cards closed last keep theirs.
Item {
    id: test
    width: 760
    height: 700
    readonly property bool busy: stepDriver.busy

    ThreadReader {
        id: driver
        function requestBodies(thread, ids, preload) {}
        function html(message, images, look, themed) {
            return "<!doctype html><body style='margin:0'><div style='font:14px sans-serif'>Body " + message + "</div></body>"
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
        }
    }
    function message(i) {
        return { id: i, date: 0, size: 512, from: "Octocat", to_line: "test@example.com", images_from: "",
                 remote_content: false, snippet: "Comment " + i, loading: false, html: true, plain: true,
                 body: [{ kind: "text", level: 0, fold: 0, text: "Body " + i }], attachments: [],
                 sender: { name: "Octocat", email: "octocat@example.com" } }
    }
    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function all(item, match, acc) {
        acc = acc || []
        if (!item) return acc
        if (match(item)) acc.push(item)
        for (const child of item.children) all(child, match, acc)
        return acc
    }
    // The ids of the closed cards that still hold a body.
    function keptIds() {
        return all(stack, i => i.messageStackCard === true && i.collapsed)
            .filter(c => all(c, i => i.objectName === "messageBodyLoader" && i.active).length > 0)
            .map(c => c.messageId).sort()
    }
    function open(ids) {
        const o = {}
        for (const id of ids) o[id] = true
        stack.openMessages = o
    }

    Component.onCompleted: {
        Theme.motionScale = 0
        stack.messages = [1, 2, 3, 4, 5].map(i => message(i))
        open([1, 2, 3, 4, 5])
    }
    StepDriver {
        id: stepDriver
        timeout: 5000
        steps: [
            { what: "five open cards", until: () => test.all(stack, i => i.messageStackCard === true && !i.collapsed).length === 5,
              then: () => test.open([5]) },
            { what: "four closed", then: () => {
                  test.check(JSON.stringify(test.keptIds()) === JSON.stringify([2, 3, 4]), "the three closed last keep their bodies, got " + JSON.stringify(test.keptIds()))
                  test.open([3, 5])
              } },
            { what: "one opened again", then: () => {
                  test.check(JSON.stringify(test.keptIds()) === JSON.stringify([2, 4]), "an open card leaves the list, got " + JSON.stringify(test.keptIds()))
              } },
        ]
    }
}
