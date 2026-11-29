import QtQuick
import QtQuick.Layouts
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. EnterRise: a laid-out item rises 6 px and fades in, ends where
// its layout put it, fully opaque; with reduced motion it only fades.
Item {
    id: test
    width: 400
    height: 300
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }

    ColumnLayout {
        anchors.fill: parent
        Rectangle { Layout.preferredHeight: 40; Layout.fillWidth: true; color: "gray" }
        Rectangle {
            id: page
            Layout.preferredHeight: 100
            Layout.fillWidth: true
            color: "white"
            transform: rise.shift
            EnterRise { id: rise; target: page }
        }
    }
    property real layoutY: 0

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the layout placed the page", then: () => {
                test.layoutY = page.y
                Theme.motionScale = 1
                rise.restart()
              } },
            { what: "the motion starts low and clear", layout: false, then: () => {
                check(rise.shift.y > 0 && rise.shift.y <= 6, "it starts up to 6 px lower: " + rise.shift.y)
                check(page.y === test.layoutY, "the layout keeps its place")
              } },
            { what: "it ends in place", until: () => !rise.running, then: () => {
                check(rise.shift.y === 0, "it ends at its place")
                check(page.opacity === 1, "it ends opaque")
                Theme.motionScale = 0
                rise.restart()
              } },
            { what: "reduced motion only fades", layout: false, then: () => {
                check(rise.shift.y === 0, "no movement with reduced motion")
                check(rise.time === Theme.duration.exit, "the fade takes duration-exit")
              } },
            { what: "the fade ends", until: () => !rise.running, then: () => check(page.opacity === 1, "opaque at the end") }
        ]
    }
}
