// env: HYPERBOX_DEMO_CONFLICT=deleted
import QtQuick
import QtTest
import Hyperbox
import "../../../ui/tests/support"

// HB-251: the server deleted an event that the person changed. "Keep mine" asks first, as an
// edit with guests does; "Send" queues the person's copy, and the event waits to be sent.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property Item scene: Window.window.contentItem
    CalendarWeekPage { id: page; anchors.fill: parent }
    TestEvent { id: input }
    function sync() { return page.events.find(e => e.title === "Product sync") }
    function find(item, match) {
        if (!item) return null
        if (item.visible !== false && match(item)) return item
        for (const child of item.children) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }
    function named(n) {
        const hit = find(scene, i => i.objectName === n)
        if (!hit) throw new Error("missing " + n)
        return hit
    }
    function click(item) { input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }
    function check(ok, message) { if (!ok) throw new Error(message) }
    function card() { return page.eventCard }
    StepDriver {
        id: driver
        interval: 25
        steps: [
            { what: "the conflict shows", until: () => !page.weekModel.loading && sync()?.conflict && page.blockFor(sync().key),
              then: () => click(page.blockFor(sync().key)) },
            { what: "the card says it was deleted there", until: () => card()?.conflict && named("conflictInset").visible,
              then: () => {
                  const c = card().conflict
                  check(c.kind === "deleted" && c.head === "Deleted in Google" && c.guests === 2, c.kind + " " + c.head + " " + c.guests)
                  click(named("conflictKeep"))
              } },
            { what: "Keep mine asks before it invites again", until: () => card()?.askGuests && named("conflictKeep").text === "Send",
              then: () => {
                  check(find(scene, i => i.text === "Send to 2 guests?"), "the question")
                  check(!sync().pending, "nothing is queued before the answer")
                  click(named("conflictKeep"))
              } },
            { what: "mine waits to be sent", until: () => !page.weekModel.loading && sync()?.pending && !sync().conflict },
            { what: "the toast says it comes back", until: () => find(scene, i => i.text === "Added “Product sync” to Google again."),
              then: () => { if (card()) card().close() } },
            { what: "the toast and the card close", timeout: 9000, until: () => !card() && !find(scene, i => i.text === "Added “Product sync” to Google again.") },
        ]
    }
}
