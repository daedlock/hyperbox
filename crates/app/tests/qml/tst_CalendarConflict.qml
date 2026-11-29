// env: HYPERBOX_DEMO_CONFLICT=edit
import QtQuick
import QtTest
import Hyperbox
import "../../../ui/tests/support"

// Calendar conflicts through the real controls: a conflict that the store keeps (both copies, made by the
// queue's conflict end) shows its mark and its card; "Use Google's" shows the server's copy
// with an Undo toast, and Undo puts the person's copy back and queues it ("Keep mine").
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
    function need(match, what) {
        const hit = find(scene, match)
        if (!hit) throw new Error("missing " + what)
        return hit
    }
    function named(n) { return need(i => i.objectName === n, n) }
    function click(item) { input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }
    function check(ok, message) { if (!ok) throw new Error(message) }
    function card() { return page.eventCard }
    function toastButton(text) { return find(scene, i => i.text === text && i.clicked !== undefined && i.variant === "ghost") }
    StepDriver {
        id: driver
        interval: 25
        steps: [
            { what: "the conflict shows with its mark", until: () => !page.weekModel.loading && sync()?.conflict && page.blockFor(sync().key),
              then: () => {
                  const block = page.blockFor(sync().key)
                  check(block.conflicted && block.Accessible.name.endsWith("changed in two places"), "the block's mark: " + block.Accessible.name)
                  check(!sync().pending, "a conflict has no sync mark")
                  click(block)
              } },
            { what: "the card lists what differs", until: () => card()?.conflict && named("conflictInset").visible,
              then: () => {
                  const c = card().conflict
                  check(c.kind === "edit" && c.provider === "Google", "case " + c.kind + " " + c.provider)
                  check(c.rows.map(r => r.label).join() === "Time,Place,Guests", "rows " + c.rows.map(r => r.label))
                  check(c.rows[1].mine === "Garden room" && c.rows[1].theirs === "Room 4", "place row")
                  check(named("conflictTheirs").text === "Use Google’s", "button " + named("conflictTheirs").text)
                  click(named("conflictTheirs"))
              } },
            { what: "the server's copy shows, with Undo", until: () => !page.weekModel.loading && sync() && !sync().conflict && sync().location === "Room 4" && toastButton("Undo"),
              then: () => {
                  check(!sync().pending, "the server's copy is synced")
                  click(toastButton("Undo"))
              } },
            { what: "undo puts mine back and keeps it", until: () => !page.weekModel.loading && sync()?.location === "Garden room" && sync().pending,
              then: () => check(!sync().conflict, "the kept copy waits to be sent, not as a conflict") },
            { what: "the toast says it is kept", until: () => find(scene, i => i.text === "Kept your version of “Product sync”."),
              then: () => { if (card()) card().close() } },
            { what: "the toast and the card close", timeout: 9000, until: () => !card() && !find(scene, i => i.text === "Kept your version of “Product sync”.") },
        ]
    }
}
