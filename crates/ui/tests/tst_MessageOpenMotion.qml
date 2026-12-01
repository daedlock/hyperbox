import QtQuick
import Hyperbox.Ui
import "support"

// Opening a card with an async body (such as HtmlBody) waits for the measured height before the
// open motion starts, so the card animates once to the final height with no mid-flight or late
// jump, and the disclosure and height animations finish together. A body that never finishes
// measuring still opens after the safety timeout.
Item {
    id: test
    width: 600
    height: 900
    readonly property bool busy: driver.busy

    property bool asyncReady: false
    property real compactHeight: 0
    property int naturalChangesDuringOpen: 0
    property int lateHeightChanges: 0
    property bool reachedOpen: false
    property bool tracking: false

    MessageCard {
        id: card
        width: 560
        height: implicitHeight
        from: "Ari Dale"
        time: "09:41"
        email: "to you"
        snippet: "Weekly summary attached."
        collapsed: true
        bodyComponent: Component {
            Item {
                readonly property bool ready: test.asyncReady
                implicitHeight: ready ? 520 : 44
            }
        }
        onNaturalSpaceChanged: {
            if (test.tracking && openness > 0 && openness < 1)
                test.naturalChangesDuringOpen++
        }
        onOpennessChanged: {
            if (test.tracking && openness === 1)
                test.reachedOpen = true
        }
        onHeightChanged: {
            if (test.tracking && test.reachedOpen)
                test.lateHeightChanges++
        }
    }

    MessageCard {
        id: stuckCard
        y: 700
        width: 560
        height: implicitHeight
        from: "Sam Lin"
        time: "09:45"
        email: "to you"
        snippet: "Slow page fallback check."
        collapsed: true
        bodyComponent: Component {
            Item {
                readonly property bool ready: false
                implicitHeight: 44
            }
        }
    }

    function check(ok, message) {
        if (!ok) console.error("FAIL: " + message)
    }
    function resetCounters() {
        naturalChangesDuringOpen = 0
        lateHeightChanges = 0
        reachedOpen = false
    }

    StepDriver {
        id: driver
        interval: 20
        timeout: 4000
        steps: [
            { what: "initial compact height", until: () => card.height > 0 && stuckCard.height > 0, then: () => {
                Theme.motionScale = 1
                test.compactHeight = card.height
                test.resetCounters()
                test.tracking = true
                card.collapsed = false
            }},
            // Wait two ticks while the async body is still unmeasured: the card must hold closed.
            { what: "holds while unmeasured (1)", layout: false, then: () => {
                test.check(card.openness === 0, "card started opening before body measured: openness=" + card.openness)
                test.check(card.height === test.compactHeight, "card height changed before body measured: " + card.height)
            }},
            { what: "holds while unmeasured (2)", layout: false, then: () => {
                test.check(card.openness === 0, "card still waits while body is unmeasured: openness=" + card.openness)
                test.asyncReady = true
            }},
            { what: "cold open completes", until: () => card.openness === 1, then: () => {
                test.check(card.height >= test.compactHeight + 520, "cold open reached measured height, got " + card.height)
            }},
            // Wait long enough to catch a mismatched heightMotion duration after openness === 1.
            { what: "cold open stays still after animation", interval: 160, then: () => {
                test.check(test.naturalChangesDuringOpen === 0,
                    "naturalSpace changed during cold open: " + test.naturalChangesDuringOpen)
                test.check(test.lateHeightChanges === 0,
                    "height changed after openness reached 1 on cold open: " + test.lateHeightChanges)
                test.tracking = false
                card.keepBody = true
                card.collapsed = true
            }},
            { what: "warm close completes", until: () => card.openness === 0 && card.height === test.compactHeight, then: () => {
                test.resetCounters()
                test.tracking = true
                card.collapsed = false
            }},
            { what: "warm open completes", until: () => card.openness === 1, then: () => {
                test.check(card.height >= test.compactHeight + 520, "warm open reached measured height, got " + card.height)
            }},
            { what: "warm open stays still after animation", interval: 160, then: () => {
                test.check(test.lateHeightChanges === 0,
                    "height changed after openness reached 1 on warm open: " + test.lateHeightChanges)
                test.tracking = false
                stuckCard.collapsed = false
            }},
            { what: "unmeasured body still opens after fallback timeout", until: () => stuckCard.openness === 1, then: () => {
                test.check(stuckCard.height > test.compactHeight, "fallback timeout opened stuck card, got " + stuckCard.height)
            }}
        ]
    }
}
