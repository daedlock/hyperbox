import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Follow a single message through a reversal, sampling the actual height between its endpoints.
// With keepBody, the body is made on the first open and kept when the card closes.
Item {
    id: test
    readonly property bool busy: driver.busy
    property int bodiesCreated: 0
    property int bodiesDestroyed: 0
    property real compactHeight: 0
    property real openHeight: 0
    property real turningHeight: 0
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
                Theme.motionScale = 2
                test.toggle()
            }},
            // Samples the height while it animates: the animation polishes the layout on each frame.
            { what: "opening between endpoints", layout: false, until: () => card.height > test.compactHeight + 45 && card.height < test.openHeight - 5, then: () => {
                test.checkHeader()
                test.turningHeight = card.height
                test.toggle()
                test.check(Math.abs(card.height - test.turningHeight) < 2, "reversing direction preserves the visible height")
            }},
            // Samples the height while it animates: the animation polishes the layout on each frame.
            { what: "closing between endpoints", layout: false, until: () => card.collapsed && card.height < test.turningHeight - 5 && card.height > test.compactHeight + 2, then: () => {
                test.checkHeader()
                test.check(test.bodiesCreated === test.bodiesDestroyed + 1, "the closing body is still mounted")
                test.toggle()
            }},
            { what: "reopening completes", until: () => !card.collapsed && card.height === test.openHeight, then: () => {
                test.checkHeader()
                test.check(test.bodiesCreated === 1 && test.bodiesDestroyed === 0, "opening again reuses the same body")
                test.toggle()
            }},
            // Acts while the close animates: the animation polishes the layout on each frame.
            { what: "switch to reduced motion during the close", layout: false, until: () => card.height < test.openHeight - 10 && card.height > test.compactHeight + 10, then: () => {
                Theme.motionScale = 0
            }},
            { what: "active animation settles by the next frame", until: () => true, then: () => {
                test.check(card.height === test.compactHeight, "a new reduced-motion preference settles the in-flight close")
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
