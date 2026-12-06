import QtQuick
import QtQuick.Templates as T
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. Native scrolling (WheelScroller, docs/adr/0008): a real wheel
// notch moves one step (Qt's own Flickable moved 72 px with a long kinetic tail); notches add
// up; a touchpad moves 2.5 px per finger pixel (GTK 4) and glides on after a fast lift, not after
// fingers that stopped; a new swipe during a glide adds to its speed; a
// press stops a glide; the scroll bar shows while the view scrolls; back to the start eases in
// from at most one view height away.
Item {
    id: root
    width: 600
    height: 600

    readonly property bool busy: driver.busy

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

    // A touchpad event as Wayland sends it.
    function finger(dy, phase) {
        scroller.handle({ angleDelta: Qt.point(0, dy), pixelDelta: Qt.point(0, dy), phase: phase,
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
                check(view.contentY === 50, `a touchpad moves 2.5 px per finger pixel at once, got ${view.contentY}`)
                for (let i = 0; i < 4; i++) finger(-40, Qt.ScrollUpdate)
                root.mark = view.contentY
                finger(0, Qt.ScrollEnd)
            } },
            { what: "a press during the glide", then: () => {
                check(view.contentY > root.mark + 50, `a fast lift glides on, from ${root.mark} to ${view.contentY}`)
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
            { what: "motion back to off", then: () => Theme.motionScale = 0 },
        ]
    }
}
