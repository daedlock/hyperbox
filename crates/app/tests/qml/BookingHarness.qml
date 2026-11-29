import QtCore
import QtQuick
import QtQuick.Templates as T
import QtTest
import Hyperbox
import Hyperbox.Ui

// The booking QML tests' window: the real app (Main.qml) in the demo, islands layout, reduced
// motion, with the demo booking service. Helpers find items in the window and its popups and
// click them as a person does (scrolled into view first).
//     BookingHarness { id: app }   app.click(app.named("bookingSetUp"))
Item {
    id: harness
    readonly property var main: loader.item
    // The booking state the test starts in: "on", "off", "fresh".
    property string demo: "on"

    // Main reads these at start. A Settings property is written later, on a timer (sync() does
    // not write it): setValue() writes at once.
    Settings { id: look; category: "appearance" }
    Component.onCompleted: {
        look.setValue("layout", "islands")
        look.setValue("motion", "reduced")
        look.sync()
        loader.active = true
    }
    Loader {
        id: loader
        active: false
        sourceComponent: Main { width: 1440; height: 900 }
    }
    Item { id: probe; parent: harness.main ? harness.main.contentItem : null; readonly property var overlay: T.Overlay.overlay }
    TestEvent { id: input }
    readonly property var kit: BookingKit

    function roots() { return main ? [main.contentItem, probe.overlay].filter(i => !!i) : [] }
    function findIn(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const child of item.children ?? []) {
            const hit = findIn(child, match)
            if (hit) return hit
        }
        return null
    }
    function find(match) {
        for (const r of roots()) {
            const hit = findIn(r, match)
            if (hit) return hit
        }
        return null
    }
    function all(match) {
        const out = []
        // The overlay can sit inside the content item: each item counts once.
        const walk = item => { if (!item || !item.visible) return; if (match(item) && !out.includes(item)) out.push(item); for (const c of item.children ?? []) walk(c) }
        roots().forEach(walk)
        return out
    }
    function named(name) { return find(i => i.objectName === name) }
    // No popup shows, also none in its exit fade: a click then reaches the window, not a closing
    // menu's overlay (which takes the click and closes it again).
    function menusClosed() { return !probe.overlay || probe.overlay.children.every(c => !c.visible) }
    // The item is all inside the window (a bar that rises has arrived).
    function inWindow(item) {
        if (!item || !main) return false
        const p = item.mapToItem(null, 0, 0)
        return p.x >= 0 && p.y >= 0 && p.x + item.width <= main.width && p.y + item.height <= main.height
    }
    // The item is in the window and did not move since the last look (a pane that slides in has
    // stopped).
    property string lastSpot: ""
    function settled(item) {
        if (!inWindow(item)) return false
        const p = item.mapToItem(null, 0, 0)
        const spot = p.x + "," + p.y + "," + item.width + "," + item.height
        const same = spot === lastSpot
        lastSpot = spot
        return same
    }
    function button(text) { return find(i => i.clicked !== undefined && i.text === text && i.enabled !== false) }
    function reveal(item) {
        for (let p = item.parent; p; p = p.parent) {
            if (p.flickableDirection === undefined || !p.contentItem) continue
            const y = item.mapToItem(p.contentItem, 0, 0).y
            if (y < p.contentY || y + item.height > p.contentY + p.height)
                p.contentY = Math.max(0, Math.min(p.contentHeight - p.height, y - p.height / 3))
        }
    }
    function click(item) {
        if (!item || !item.visible || !item.enabled) return false
        reveal(item)
        input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        return true
    }
    function hover(item) {
        if (!item) return false
        input.mouseMove(item, item.width / 2, item.height / 2, -1, Qt.NoButton, Qt.NoModifier)
        return true
    }
    function key(k, modifiers = Qt.NoModifier) { input.keyClick(k, modifiers, -1) }
    function shell() { return find(i => i.compose !== undefined && i.listPane !== undefined) }
    // The window closes with the test: the demo tray and Outbox must not hold the quit.
    function close() {
        const s = shell()
        if (s) s.compose.quitting = true
        if (main) main.close()
    }
    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
}
