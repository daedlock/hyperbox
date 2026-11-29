import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Record the real stack's download requests while scrolling fake missing-body cards through it.
Item {
    id: test
    width: 640
    height: 180
    readonly property bool busy: driver.busy
    property var expanded: []
    property real warm: -1

    ThreadReader {
        id: fakeReader
        function requestBodies(thread, ids, preload) {
            test.expanded = JSON.parse(ids)
            test.warm = preload
        }
    }
    // A 180 px reader: hyperbox-capture sizes the test's root to its 1280 x 800 window, where all
    // the cards would show.
    Flickable {
        id: viewport
        anchors { left: parent.left; right: parent.right; top: parent.top }
        height: 180
        clip: true
        contentHeight: stack.implicitHeight
        MessageStack {
            id: stack
            reader: fakeReader
            width: viewport.width
            flickable: viewport
            messages: Array.from({length: 12}, (_, i) => ({
                id: i + 1, date: 0, size: 256, from: "Test", to_line: "test@example.com",
                images_from: "", snippet: "Test", loading: true, body: [], html: false,
                attachments: [], sender: { name: "Test", email: "test@example.com" }
            }))
        }
    }
    function check(ok, reason) {
        if (!ok) console.error("FAIL: " + reason)
    }
    // Each step waits a fixed time: the stack asks for bodies after a dwell, and some checks are
    // that no request comes.
    StepDriver {
        id: driver
        interval: 130
        steps: [
            { what: "no request before the dwell",
              then: () => test.check(test.warm === -1, "a collapsed card waits for a dwell") },
            { what: "the visible card warms", until: () => driver.waited >= 520,
              then: () => {
                  test.check(test.warm === 1 && !test.expanded.length, "one visible collapsed card warms")
                  fakeReader.preloadFinished(fakeReader.shown, test.warm)
              } },
            { what: "a finished preload rests", until: () => driver.waited >= 520,
              then: () => {
                  test.check(test.warm === 2, "a finished speculative request is not retried while resting")
                  stack.openMessages = ({1: true, 10: true})
              } },
            { what: "the expanded card downloads", until: () => driver.waited >= 260,
              then: () => {
                  test.check(test.expanded.join() === "1" && test.warm === -1, "only the visible expanded card downloads")
                  viewport.contentY = viewport.contentHeight - viewport.height
              } },
            { what: "the scroll replaces the request", until: () => driver.waited >= 260,
              then: () => {
                  test.check(test.expanded.join() === "10", "scrolling replaces the offscreen request")
                  stack.offline = true
              } },
            { what: "offline stops the requests", until: () => driver.waited >= 260,
              then: () => test.check(!test.expanded.length && test.warm === -1, "offline stops pending requests") },
        ]
    }
}
