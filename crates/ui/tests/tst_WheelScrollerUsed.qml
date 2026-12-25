import QtQuick
import Hyperbox.Ui

// Run by crates/app/tests/qml.rs. A WheelScroller says when the person uses its view: a swipe and a
// wheel notch, also at an end of the view; not a touchpad's momentum, which goes on after the
// fingers lift and can reach content that opened since, nor a sideways swipe.
Item {
    id: test
    width: 400
    height: 400
    property int uses: 0

    Flickable {
        id: view
        anchors.fill: parent
        contentHeight: 2000
        WheelScroller {
            id: scroller
            flickable: view
            onUsed: test.uses++
        }
    }

    function scroll(x, y, phase, fingers) {
        uses = 0
        scroller.handle({ angleDelta: Qt.point(x * 8, y * 8), pixelDelta: fingers ? Qt.point(x, y) : Qt.point(0, 0),
                          phase, modifiers: Qt.NoModifier, accepted: true, x: 10, y: 10 }, fingers)
        return uses
    }
    function check(got, want, what) { if (got !== want) console.error("FAIL: " + what + ", got " + got + " uses") }
    Component.onCompleted: {
        check(scroll(0, -15, Qt.ScrollUpdate, true), 1, "a swipe is a use")
        check(view.contentY > 0, true, "the swipe moves the view")
        const before = view.contentY
        check(scroll(0, -15, Qt.ScrollMomentum, true), 0, "momentum is no use")
        const distance = Qt.platform.os === "osx" ? 15 : 37.5
        if (view.contentY - before !== distance)
            console.error(`FAIL: momentum should move the view ${distance} px, got ${view.contentY - before}`)
        check(scroll(-15, 0, Qt.ScrollUpdate, true), 0, "a sideways swipe is no use")
        check(scroll(0, -15, Qt.NoScrollPhase, false), 1, "a wheel notch is a use")
        scroller.halt()
        view.contentY = 0
        check(scroll(0, 15, Qt.NoScrollPhase, false), 1, "a notch at the end of the view is a use")
    }
}
