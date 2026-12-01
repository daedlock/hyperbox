import QtQuick
import QtQuick.Layouts
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The reading keys scroll the reader page (WheelScroller.key): Space and PageDown one view down,
// Shift+Space and PageUp up, Down and Up one wheel notch, End and Home to the end and the start;
// a key with nothing left to scroll is not used. A Tab onto a button in a card out of view
// scrolls it in. When the focused card goes (the thread changes), the page keeps the focus.
Item {
    id: test
    width: 760
    height: 700
    readonly property bool busy: stepDriver.busy
    readonly property string long: Array(30).fill("A long paragraph of plain text that fills the card, line after line.").join(" ")

    TestCase { id: input; when: false }
    ThreadReader {
        id: driver
        function requestBodies(thread, ids, preload) {}
        function html(message, images, look, themed) {
            return "<!doctype html><body style='margin:0'><div style='white-space:break-spaces;font:14px sans-serif'>" + test.long + "</div></body>"
        }
    }
    ReaderPane {
        id: pane
        anchors.fill: parent
        anchor: stack.newestCard
        MessageStack {
            id: stack
            Layout.fillWidth: true
            reader: driver
            flickable: pane.flickable
        }
    }
    readonly property Flickable f: pane.flickable
    readonly property real page: Math.max(notch, f.height - 64)
    readonly property real notch: Math.pow(f.height, 2 / 3) * Qt.styleHints.wheelScrollLines / 3
    readonly property real end: f.originY + f.contentHeight - f.height
    property real mark: 0
    function message(i) {
        return { id: i, date: 0, size: 4096, from: "Octocat", to_line: "test@example.com", images_from: "",
                 remote_content: false, snippet: "Comment " + i, loading: false, html: true, plain: true,
                 body: [{ kind: "text", level: 0, fold: 0, text: test.long }], attachments: [],
                 sender: { name: "Octocat", email: "octocat@example.com" } }
    }
    function check(ok, message) { if (!ok) console.error("FAIL: " + message) }
    function near(a, b) { return Math.abs(a - b) < 0.5 }
    function key(k, modifiers) { input.keyClick(k, modifiers ?? Qt.NoModifier) }

    Component.onCompleted: {
        Theme.motionScale = 0
        const messages = Array.from({ length: 12 }, (_, i) => message(i + 1))
        const open = {}
        for (const m of messages) open[m.id] = true
        stack.openMessages = open
        stack.messages = messages
    }
    StepDriver {
        id: stepDriver
        timeout: 10000
        steps: [
            // Every page near the screen has its height: a page that still grows after End moves
            // the end the key went to.
            { what: "the thread is many views tall", until: () => stack.firstCard <= 0 && test.f.contentHeight > 4 * test.f.height
                  && test.all(stack, i => i instanceof HtmlBody).every(b => !b.near || b.ready),
              then: () => {
                  test.f.contentY = test.f.originY
                  test.f.forceActiveFocus(Qt.TabFocusReason)
                  test.key(Qt.Key_PageUp)
                  test.check(test.near(test.f.contentY, test.f.originY), "PageUp at the start does nothing, " + test.f.contentY)
                  test.key(Qt.Key_Space)
                  test.check(test.near(test.f.contentY, test.page), `Space goes one view down: ${test.f.contentY} against ${test.page}`)
                  test.key(Qt.Key_PageDown)
                  test.check(test.near(test.f.contentY, 2 * test.page), "PageDown goes one view down, " + test.f.contentY)
                  test.key(Qt.Key_Space, Qt.ShiftModifier)
                  test.check(test.near(test.f.contentY, test.page), "Shift+Space goes one view up, " + test.f.contentY)
                  test.key(Qt.Key_PageUp)
                  test.check(test.near(test.f.contentY, 0), "PageUp goes one view up, " + test.f.contentY)
                  test.key(Qt.Key_Down)
                  test.check(test.near(test.f.contentY, test.notch), "Down goes one notch, " + test.f.contentY)
                  test.key(Qt.Key_Up)
                  test.check(test.near(test.f.contentY, 0), "Up goes one notch back, " + test.f.contentY)
                  test.key(Qt.Key_End)
                  test.check(test.near(test.f.contentY, test.end), `End goes to the end: ${test.f.contentY} against ${test.end}`)
                  test.key(Qt.Key_Home)
                  test.check(test.near(test.f.contentY, test.f.originY), "Home goes to the start, " + test.f.contentY)
                  test.key(Qt.Key_PageDown, Qt.ControlModifier)
                  test.check(test.near(test.f.contentY, test.f.originY), "Ctrl+PageDown is not a reading key, " + test.f.contentY)
              } },
            { what: "a Tab onto a button out of view", then: () => {
                  const button = test.find(stack.newestCard, i => i.focusReason !== undefined && i.visible && i.activeFocusOnTab)
                  test.check(!!button, "the newest card has a button")
                  const top = button.mapToItem(test.f.contentItem, 0, 0).y
                  test.check(top > test.f.contentY + test.f.height, "the button starts out of view")
                  button.forceActiveFocus(Qt.TabFocusReason)
                  const now = button.mapToItem(test.f.contentItem, 0, 0).y
                  test.check(now >= test.f.contentY && now + button.height <= test.f.contentY + test.f.height,
                             `the Tab scrolls the button into view: ${now} in ${test.f.contentY}..${test.f.contentY + test.f.height}`)
                  test.mark = test.f.contentY
                  button.forceActiveFocus(Qt.MouseFocusReason)
                  test.check(test.f.contentY === test.mark, "a click does not move the page")
              } },
            { what: "the focus goes into a mail page (as a click gives it)", then: () => {
                  test.web = test.find(stack.newestCard, i => i.contentsSize !== undefined && i.visible)
                  test.check(!!test.web, "the newest card shows its page")
                  test.f.forceActiveFocus()
                  test.f.contentY = Math.min(test.end, test.web.mapToItem(test.f.contentItem, 0, 0).y)
                  test.mark = test.f.contentY
                  test.web.forceActiveFocus(Qt.MouseFocusReason)
              } },
            { what: "the mail page has the focus", until: () => test.inside(test.Window.activeFocusItem, test.web),
              then: () => test.key(Qt.Key_PageUp) },
            // Chromium gives the key back from its own process, a moment later.
            { what: "a key the mail page does not use scrolls the reader", until: () => test.f.contentY !== test.mark,
              then: () => test.check(test.near(test.f.contentY, Math.max(test.f.originY, test.mark - test.page)),
                                     `PageUp goes one view up: ${test.f.contentY} from ${test.mark}`) },
            { what: "the thread changes", then: () => {
                  stack.openMessages = { 99: true }
                  stack.messages = [test.message(99)]
              } },
            { what: "the page keeps the focus", until: () => !!test.Window.activeFocusItem && test.Window.activeFocusItem !== test.Window.contentItem,
              then: () => test.check(test.Window.activeFocusItem === test.f, "the page has the focus, not " + test.Window.activeFocusItem) },
        ]
    }
    property Item web
    function inside(item, ancestor) {
        for (let p = item; p; p = p.parent)
            if (p === ancestor) return true
        return false
    }
    function all(item, match, acc) {
        acc = acc || []
        if (!item) return acc
        if (match(item)) acc.push(item)
        for (const child of item.children) all(child, match, acc)
        return acc
    }
    function find(item, match) {
        if (!item) return null
        if (match(item)) return item
        for (const child of item.children) {
            const found = find(child, match)
            if (found) return found
        }
        if (item.contentItem && item.contentItem !== item) return find(item.contentItem, match)
        return null
    }
}
