import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Follow a single message through its opens and closes: the header stays in place, and the card
// lands at its open and compact heights. With keepBody, the body is made on the first open and kept when the card closes.
Item {
    id: test
    readonly property bool busy: driver.busy
    property int bodiesCreated: 0
    property int bodiesDestroyed: 0
    property real compactHeight: 0
    property real openHeight: 0
    property var anchorsAtRest: []
    property var disclosure: null

    TestEvent { id: events }
    MessageCard {
        id: card
        width: 470
        height: implicitHeight
        from: "Ari Dale"
        time: "09:41"
        email: "to you"
        snippet: "Lunch is at noon."
        collapsed: true
        onExpandClicked: collapsed = false
        onCollapseClicked: collapsed = true
        bodyComponent: Component {
            Item {
                implicitHeight: 160
                Label { text: "Lunch is at noon. See you there." }
                Component.onCompleted: ++test.bodiesCreated
                Component.onDestruction: ++test.bodiesDestroyed
            }
        }
    }

    function check(ok, message) {
        if (!ok) console.error("FAIL: " + message)
    }
    function find(item, predicate) {
        for (const child of item.children) {
            if (predicate(child)) return child
            const found = find(child, predicate)
            if (found) return found
        }
        return null
    }
    function headerPoints() {
        const items = [find(card, c => c instanceof Avatar),
                       find(card, c => c instanceof Label && c.text === card.from),
                       find(card, c => c instanceof Label && c.text === card.time),
                       disclosure]
        return items.map(item => item ? item.mapToItem(card, 0, 0) : null)
    }
    function checkHeader() {
        const points = headerPoints()
        check(points.every((p, i) => p && anchorsAtRest[i]
            && Math.abs(p.x - anchorsAtRest[i].x) <= 1 && Math.abs(p.y - anchorsAtRest[i].y) <= 1),
            "the avatar, sender, timestamp and disclosure keep their positions")
        check(disclosure.activeFocus, "keyboard focus stays on the disclosure")
    }
    function toggle() {
        events.keyClick(Qt.Key_Space, Qt.NoModifier, -1)
    }

    StepDriver {
        id: driver
        interval: 16
        timeout: 1920
        steps: [
            { what: "initial compact card", until: () => card.height > 0, then: () => {
                test.compactHeight = card.height
                test.check(test.bodiesCreated === 0, "a compact card starts without constructing a body")
                test.disclosure = test.find(card, c => c.clicked !== undefined && c.Accessible.name === "Expand message from Ari Dale")
                if (!test.disclosure) { test.check(false, "the compact card has a named disclosure"); return }
                test.anchorsAtRest = test.headerPoints()
                test.disclosure.forceActiveFocus(Qt.TabFocusReason)
                test.toggle()
            }},
            { what: "initial open size with reduced motion", until: () => !card.collapsed && card.height >= test.compactHeight + 160, then: () => {
                test.openHeight = card.height
                test.checkHeader()
                card.keepBody = true // as MessageStack does for a card that closes after an open
                test.toggle()
            }},
            // A closed card keeps its body, so its page, selection and images stay for the next open.
            { what: "body kept after closing", until: () => card.collapsed && card.height === test.compactHeight, then: () => {
                test.check(test.bodiesCreated === 1 && test.bodiesDestroyed === 0, "the closed card keeps its body")
                test.toggle()
            }},
            { what: "reopening completes", until: () => !card.collapsed && card.height === test.openHeight, then: () => {
                test.checkHeader()
                test.check(test.bodiesCreated === 1 && test.bodiesDestroyed === 0, "opening again reuses the same body")
                test.toggle()
            }},
            { what: "the card closes again", until: () => card.collapsed, then: () => {
                test.check(card.height === test.compactHeight, "the card closes at its compact height")
                test.checkHeader()
                test.toggle()
            }},
            { what: "reduced motion endpoints", until: () => !card.collapsed, then: () => {
                test.check(card.height === test.openHeight, "reduced motion opens at the final height by the next frame")
                test.toggle()
            }},
            { what: "reduced motion closes", until: () => card.collapsed, then: () => {
                test.check(card.height === test.compactHeight, "reduced motion closes at the final height by the next frame")
                test.checkHeader()
            }}
        ]
    }
}
