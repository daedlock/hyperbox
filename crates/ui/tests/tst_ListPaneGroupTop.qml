import QtQuick
import Hyperbox.Ui
import "support"

// A grouped list in its top margin (a wheel notch up from the first row at the view's top): the
// view's copy of the current group header sits above the first header, and nothing of it shows
// (its descender and stuck line were a white streak over the list's top). Scrolled down, the
// copy is the stuck header and shows.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 360
    height: 400

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }

    ListModel { id: threads }
    ListPane {
        id: pane
        anchors.fill: parent
        model: threads
        grouped: true
        groups: [{ key: "today", name: "Today", count: 10 }, { key: "yesterday", name: "Yesterday", count: 20 }]
    }
    Component.onCompleted: {
        for (let id = 30; id > 0; --id)
            threads.append({ threadId: id, from: "Sender " + id, subject: "Subject " + id, snippet: "Snippet",
                             time: "4 hr. ago", group: id > 20 ? "today" : "yesterday", unread: false })
    }

    // The group headers the view holds (the delegates with `stuck`), painted or not.
    function headers() {
        return pane.listView.contentItem.children.filter(c => c.stuck !== undefined && c.visible)
    }
    // A header painted above the first one: in the view's top margin, nothing is above it.
    function strayHeaders() {
        const v = pane.listView
        return headers().filter(h => h.y < v.originY - 0.5 && h.y + h.height > v.contentY && h.opacity > 0)
    }

    StepDriver {
        id: driver
        steps: [
            { what: "the first row at the view's top", then: () => { pane.listView.contentY = pane.listView.originY } },
            { what: "a notch up, into the top margin", then: () => {
                pane.listView.contentY = pane.listView.originY - 3
            } },
            { what: "scrolled down", then: () => {
                check(strayHeaders().length === 0, `no header shows above the first one, got ${strayHeaders().map(h => h.y)}`)
                pane.listView.contentY = pane.listView.originY + 120
            } },
            { what: "the end", then: () => {
                const v = pane.listView
                const stuck = headers().filter(h => h.stuck && h.opacity > 0)
                check(stuck.length === 1, `one stuck header shows at the top, got ${stuck.length}`)
            } },
        ]
    }
}
