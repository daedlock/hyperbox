// motion: the glide after a fast lift and the overscroll stretch are input, not decoration
import QtQuick
import QtQuick.Templates as T
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. Native scrolling (WheelScroller, docs/adr/0008): a real wheel
// notch moves one step (Qt's own Flickable moved 72 px with a long kinetic tail); notches add
// up; a touchpad moves 1 px per input pixel on macOS, 2.5 elsewhere (GTK 4). On macOS the system
// supplies momentum. Elsewhere the view glides on after a fast lift, not after
// fingers that stopped; a new swipe during a glide adds to its speed; a
// press stops a glide; the scroll bar shows while the view scrolls; past an end, a view with
// overscroll stretches only on an elastic platform (macOS), by AppKit's numbers, never for a mouse,
// springs back after the lift and bounces where a glide runs into it; back to the start eases in
// from at most one view height away.
Item {
    id: root
    width: 600
    height: 600

    readonly property bool busy: driver.busy
    readonly property bool mac: Qt.platform.os === "osx"

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }

    TestCase { id: input; when: false }

    Flickable {
        id: view
        anchors.fill: parent
        contentHeight: 20000
        WheelScroller { id: scroller; flickable: view }
        T.ScrollBar.vertical: ScrollBar { id: bar; scrolling: scroller.scrolling }
    }

    // The same list with overscroll, as ListPane and ReaderPane set it, as on macOS. Not visible:
    // it takes no real wheel event; the steps hand it fingers.
    Flickable {
        id: elastic
        anchors.fill: parent
        visible: false
        contentHeight: 20000
        WheelScroller { id: elasticScroller; flickable: elastic; overscroll: true; elastic: true }
    }
    // With overscroll on a firm platform, as on Linux.
    Flickable {
        id: firm
        anchors.fill: parent
        visible: false
        contentHeight: 20000
        WheelScroller { id: firmScroller; flickable: firm; overscroll: true; elastic: false }
    }
    // The stretch on screen, and the largest since `peak` was reset.
    function stretched() { return elastic.contentItem.transform[0].y }
    property real peak: 0
    Connections {
        id: peakWatch
        target: null // the stretch's transform, set in a step: a binding cannot track `transform`
        function onYChanged() { root.peak = Math.max(root.peak, root.stretched()) }
    }

    // A touchpad event with a pixel delta.
    function finger(dy, phase, to = scroller) {
        to.handle({ angleDelta: Qt.point(0, dy), pixelDelta: Qt.point(0, dy), phase: phase,
                          modifiers: Qt.NoModifier, accepted: true }, true)
    }

    // The capture window sizes the test: the view is as tall as the window, not 600 px.
    property real notch: Math.pow(view.height, 2 / 3) * Qt.styleHints.wheelScrollLines / 3
    property real mark: 0

    StepDriver {
        id: driver
        interval: 250
        steps: [
            { what: "a wheel notch", then: () => {
                Theme.motionScale = 1
                check(!bar.shown, "the scroll bar is hidden at rest")
                input.mouseWheel(root, 300, 300, 0, -120)
            } },
            { what: "two more notches", then: () => {
                check(Math.abs(view.contentY - root.notch) < 0.5, `one notch moves ${root.notch.toFixed(1)} px, got ${view.contentY}`)
                check(bar.shown, "the scroll bar shows while the view scrolls")
                input.mouseWheel(root, 300, 300, 0, -120)
                input.mouseWheel(root, 300, 300, 0, -120)
            } },
            { what: "a fast touchpad swipe", then: () => {
                check(Math.abs(view.contentY - 3 * root.notch) < 0.5, `notches add up, got ${view.contentY}`)
                view.contentY = 0
                finger(0, Qt.ScrollBegin)
                finger(-20, Qt.ScrollUpdate)
                const expected = Qt.platform.os === "osx" ? 20 : 50
                check(view.contentY === expected, `20 px of input move the view ${expected} px at once, got ${view.contentY}`)
                for (let i = 0; i < 4; i++) finger(-40, Qt.ScrollUpdate)
                root.mark = view.contentY
                finger(0, Qt.ScrollEnd)
            } },
            { what: "the end of a swipe", then: () => {
                if (mac) check(view.contentY === root.mark, `macOS stops at ScrollEnd, got ${view.contentY - root.mark} extra px`)
                else check(view.contentY > root.mark + 50, `a fast lift glides on, from ${root.mark} to ${view.contentY}`)
                root.mark = view.contentY
                input.mousePress(root, 300, 300)
                input.mouseRelease(root, 300, 300)
            } },
            { what: "fingers that stop", then: () => {
                check(Math.abs(view.contentY - root.mark) < 1, `a press stops the glide, ${root.mark} then ${view.contentY}`)
                finger(0, Qt.ScrollBegin)
                finger(-40, Qt.ScrollUpdate)
                root.mark = view.contentY
            } },
            // The fingers rest for 200 ms, then lift.
            { what: "the fingers lift", then: () => finger(0, Qt.ScrollEnd) },
            { what: "a swipe past the top", then: () => {
                check(view.contentY === root.mark, `fingers that stopped do not glide, ${root.mark} then ${view.contentY}`)
                view.contentY = 0
                finger(0, Qt.ScrollBegin)
                finger(60, Qt.ScrollUpdate)
                check(view.contentY === 0, `the view stops at its top, got ${view.contentY}`)
            } },
            { what: "a pull past the top of a firm view", then: () => {
                finger(0, Qt.ScrollEnd)
                check(scroller.elastic === mac, "only macOS stretches at the edge by default")
                for (let i = 0; i < 10; i++) finger(40, Qt.ScrollUpdate, firmScroller)
                check(firm.contentY === 0 && firmScroller.stretch === 0 && firm.contentItem.transform.length === 1
                      && firm.contentItem.transform[0].y === 0, "a view that is not elastic does not stretch")
                finger(0, Qt.ScrollEnd, firmScroller)
            } },
            { what: "a mouse past the top of an elastic view", then: () => {
                for (let i = 0; i < 3; i++)
                    elasticScroller.handle({ angleDelta: Qt.point(0, 120), pixelDelta: Qt.point(0, 40),
                                             phase: Qt.NoScrollPhase, modifiers: Qt.NoModifier, accepted: true }, false)
                check(root.stretched() === 0 && elastic.contentY === 0, `a mouse never stretches, got ${root.stretched()}`)
            } },
            { what: "a long pull past the top of an elastic view", then: () => {
                for (let i = 0; i < 10; i++) finger(40, Qt.ScrollUpdate, elasticScroller)
                const y = root.stretched()
                check(elastic.contentY === 0, `the elastic view stays at its top, got ${elastic.contentY}`)
                check(Math.abs(y - 20) < 0.01, `400 px of fingers stretch it 20 px, as AppKit, got ${y}`)
                finger(0, Qt.ScrollEnd, elasticScroller)
            } },
            { what: "the rebound", then: () => {
                check(root.stretched() < 20, `it springs back after the lift, got ${root.stretched()}`)
            } },
            { what: "a fast swipe up that glides into the top", until: () => root.stretched() === 0, then: () => {
                if (mac) return
                elastic.contentY = 100
                peakWatch.target = elastic.contentItem.transform[0]
                root.peak = 0
                finger(0, Qt.ScrollBegin, elasticScroller)
                for (let i = 0; i < 3; i++) finger(40, Qt.ScrollUpdate, elasticScroller)
                finger(0, Qt.ScrollEnd, elasticScroller)
            } },
            { what: "the bounce at the top", until: () => mac || (root.peak > 0 && root.stretched() === 0), then: () => {
                if (mac) return
                check(elastic.contentY === 0, `the glide ends at the top, got ${elastic.contentY}`)
                check(root.peak > 1, `the content bounces past the top, peak ${root.peak}`)
            } },
            { what: "back to the start from far down", then: () => {
                view.contentY = 15000
                scroller.scrollToStart()
                check(view.contentY === view.height, `it starts one view height away, got ${view.contentY}`)
                check(scroller.scrolling, "the view scrolls back")
            } },
            { what: "back at the start", then: () => {
                check(view.contentY === 0, `it ends at the top, got ${view.contentY}`)
                Theme.motionScale = 0
                view.contentY = 300
                scroller.scrollToStart()
                check(view.contentY === 0, `reduced motion jumps to the top, got ${view.contentY}`)
            } },
            { what: "a notch with smooth scrolling off", then: () => {
                Theme.motionScale = 1
                Theme.smoothScrolling = false
                view.contentY = 0
                input.mouseWheel(root, 300, 300, 0, -120)
                check(Math.abs(view.contentY - root.notch) < 0.5, `the notch moves at once, got ${view.contentY}`)
                view.contentY = 0
                finger(0, Qt.ScrollBegin)
                for (let i = 0; i < 5; i++) finger(-40, Qt.ScrollUpdate)
                root.mark = view.contentY
                finger(0, Qt.ScrollEnd)
            } },
            { what: "the touchpad with smooth scrolling off", then: () => {
                if (mac) check(view.contentY === root.mark, `macOS stops at ScrollEnd, got ${view.contentY - root.mark} extra px`)
                else check(view.contentY > root.mark + 50, `a fast lift glides on, from ${root.mark} to ${view.contentY}`)
                input.mousePress(root, 300, 300)
                input.mouseRelease(root, 300, 300)
                Theme.smoothScrolling = true
            } },
            { what: "motion back to off", then: () => Theme.motionScale = 0 },
        ]
    }
}
