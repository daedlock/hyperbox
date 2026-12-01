import QtQuick
import Hyperbox.Ui
import "support"

// A card opens on the click, also when its async body (such as HtmlBody) is not ready: it unfolds
// to the body's placeholder height at once, takes the body's height when it is ready, and then
// stays (capped to the viewport on tall cards until the bottom edge clears the viewport).
// Hydrating an already-open downloading card into an unmeasured HTML body holds the skeleton
// height instead of shrinking to the 44 px stub. A body that never gets ready still opens.
Item {
    id: test
    width: 600
    height: 900
    readonly property bool busy: driver.busy

    property bool asyncReady: false
    property bool tallReady: true
    property bool hydratingReady: false
    property real compactHeight: 0
    property real downloadingHeight: 0
    property real minHydrationHeight: 99999
    property real maxMidTallHeight: 0
    property int naturalChangesDuringOpen: 0
    property int lateHeightChanges: 0
    property int tallLateHeightChanges: 0
    property bool reachedOpen: false
    property bool tallReachedOpen: false
    property bool tracking: false
    property bool trackingTall: false
    property bool trackingHydration: false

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

    Flickable {
        id: tallViewport
        y: 60
        width: 560
        height: 360
        contentWidth: width
        contentHeight: tallCard.height
        clip: true
        MessageCard {
            id: tallCard
            width: 560
            height: implicitHeight
            viewport: tallViewport
            from: "Nadia Karim"
            time: "10:12"
            email: "to you"
            snippet: "Tall quarterly newsletter."
            collapsed: true
            bodyComponent: Component {
                Item {
                    readonly property bool ready: test.tallReady
                    implicitHeight: 2000
                }
            }
            onOpennessChanged: {
                if (test.trackingTall && openness > 0 && openness < 0.85)
                    test.maxMidTallHeight = Math.max(test.maxMidTallHeight, height)
                if (test.trackingTall && openness === 1)
                    test.tallReachedOpen = true
            }
            onHeightChanged: {
                if (test.trackingTall && test.tallReachedOpen)
                    test.tallLateHeightChanges++
            }
        }
    }

    MessageCard {
        id: hydratingCard
        y: 440
        width: 560
        height: implicitHeight
        from: "Omar Haddad"
        time: "10:30"
        email: "to you"
        snippet: "Downloading body before HTML render."
        collapsed: false
        bodyState: "downloading"
        bodyComponent: bodyState === "" ? hydratingBody : null
        onHeightChanged: {
            if (test.trackingHydration)
                test.minHydrationHeight = Math.min(test.minHydrationHeight, height)
        }
    }
    Component {
        id: hydratingBody
        Item {
            readonly property bool ready: test.hydratingReady
            implicitHeight: ready ? 420 : 44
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
        timeout: 6000
        steps: [
            { what: "initial compact height", until: () => card.height > 0 && stuckCard.height > 0 && hydratingCard.height > 80, then: () => {
                Theme.motionScale = 1
                test.compactHeight = card.height
                test.downloadingHeight = hydratingCard.height
                test.resetCounters()
                test.tracking = true
                card.collapsed = false
            }},
            // The body is not ready: the card opens anyway, on the next frame.
            { what: "opens at once while unmeasured", layout: false, then: () => {
                test.check(card.openness > 0 && card.headerOpenness > 0,
                    "the card waited for its body: openness=" + card.openness + ", header=" + card.headerOpenness)
            }},
            { what: "unfolds to the placeholder", until: () => card.openness === 1, then: () => {
                test.check(card.height === test.compactHeight + 44 - card.headerInset + card.bodyGap + card.bodyBottom,
                    "the card opened to its body's placeholder height, got " + card.height)
                test.asyncReady = true
            }},
            { what: "takes the body's height when ready", until: () => card.height >= test.compactHeight + 520
                  && Math.abs(card.spaceBelowHeader - card.naturalSpace) < 0.5, then: () => {
                test.check(card.bodySlideOffset === 0, "body slide offset settled at 0, got " + card.bodySlideOffset)
                test.check(card.bodyRevealOpacity === 1, "body reveal opacity settled at 1, got " + card.bodyRevealOpacity)
                test.resetCounters()
                test.reachedOpen = true
            }},
            // Long enough to catch a height motion that ran on after the body's height came.
            { what: "cold open stays still after it settled", interval: 160, then: () => {
                test.check(test.lateHeightChanges === 0,
                    "height changed after the cold open settled: " + test.lateHeightChanges)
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
                // Tall card in a 360 px viewport caps animated travel to the visible span, then
                // attaches the off-screen remainder before openness reaches 1.
                test.trackingTall = true
                tallCard.collapsed = false
            }},
            { what: "tall card opens via viewport cap", until: () => tallCard.openness === 1, then: () => {
                test.check(test.maxMidTallHeight > test.compactHeight && test.maxMidTallHeight < 700,
                    "tall card animated through capped visible span, got max mid height " + test.maxMidTallHeight)
                test.check(tallCard.height >= test.compactHeight + 2000,
                    "tall card attached full off-screen height on completion, got " + tallCard.height)
            }},
            { what: "tall card stays still after completion", interval: 160, then: () => {
                test.check(test.tallLateHeightChanges === 0,
                    "tall card height changed after openness reached 1: " + test.tallLateHeightChanges)
                test.trackingTall = false
                // Hydrating an already-open downloading card holds its skeleton height while HTML measures.
                test.minHydrationHeight = hydratingCard.height
                test.trackingHydration = true
                hydratingCard.bodyState = ""
            }},
            { what: "hydrating card holds skeleton height while unmeasured", interval: 60, then: () => {
                test.check(test.minHydrationHeight >= test.downloadingHeight - 1,
                    "hydrating card shrank while waiting for HTML: min=" + test.minHydrationHeight + " vs downloading=" + test.downloadingHeight)
                test.hydratingReady = true
            }},
            { what: "hydrating card expands to measured HTML height", until: () => hydratingCard.height >= test.compactHeight + 420 && hydratingCard.bodyRevealOpacity === 1, then: () => {
                test.trackingHydration = false
                stuckCard.collapsed = false
            }},
            { what: "a body that is never ready still opens", until: () => stuckCard.openness === 1, then: () => {
                test.check(stuckCard.height > test.compactHeight, "the stuck card opened, got " + stuckCard.height)
            }}
        ]
    }
}
