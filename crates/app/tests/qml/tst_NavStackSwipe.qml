// motion: the page follows the fingers and settles: input that moves
import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Swipe back in a NavStack, through Qt's platform input path
// (WheelInput): the top page follows two fingers, the page under it comes from push-offset with a
// fading scrim; a slow release past gesture-commit or a flick pops, a short slow one springs back;
// with one page the page only stretches; a new swipe catches a settle where it is; reduced motion
// pops with back()'s cross-fade.
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }

    property real clock: 1000
    property int swiped: 0
    // ScrollBegin, `count` updates of `dx` finger px 10 ms apart; the end comes `pause` ms after the
    // last update (fingers that stop before they lift give no speed).
    function begin() {
        WheelInput.sendAt(300, 200, 0, 0, 0, 0, Qt.ScrollBegin, true, 0, clock)
    }
    function moves(dx, count) {
        for (let i = 0; i < count; i++) {
            clock += 10
            WheelInput.sendAt(300, 200, dx, 0, 12 * dx, 0, Qt.ScrollUpdate, true, 0, clock)
        }
    }
    function end(pause) {
        clock += pause
        WheelInput.sendAt(300, 200, 0, 0, 0, 0, Qt.ScrollEnd, true, 0, clock)
        clock += 1000
    }
    function near(a, b) { return Math.abs(a - b) < 0.5 }

    NavStack {
        id: stack
        anchors.fill: parent
        onSwipedBack: test.swiped++
    }
    Rectangle { id: first; visible: false; color: "#246" }
    Rectangle { id: second; visible: false; color: "#642" }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "the stack is on screen", until: () => test.Window.window && test.Window.window.visible,
              then: () => {
                  Theme.motionScale = 1
                  stack.set([first])
                  stack.open(second)
              } },
            { what: "the second page is open", until: () => !stack.busy && stack.depth === 2,
              then: () => {
                  // Half the width: 10 px per update (4 finger px × 2.5).
                  const count = Math.round(stack.width / 20)
                  begin()
                  moves(4, count)
                  const p = count * 10 / stack.width
                  check(near(second.x, count * 10), "the top page follows the fingers: " + second.x)
                  check(first.visible && near(first.x, -Theme.pushOffset * (1 - p)), "the page under it comes from push-offset: " + first.x)
                  check(near(stack.children.find(c => c.color !== undefined && Qt.colorEqual(c.color, Theme.scrim) && c.visible)?.opacity ?? -1, GestureMotion.dim(p)),
                        "the scrim is at GestureMotion.dim(progress)")
                  end(200)
              } },
            { what: "a slow release past gesture-commit pops", until: () => !stack.busy && stack.depth === 1,
              then: () => {
                  check(test.swiped === 1 && first.x === 0 && !second.visible && second.x === 0,
                        "the page under is in place, the top page hidden and reset")
                  stack.open(second)
              } },
            { what: "the second page is open again", until: () => !stack.busy && stack.depth === 2,
              then: () => {
                  begin()
                  moves(4, 10)
                  end(200)
              } },
            { what: "a short slow release springs back", until: () => !stack.busy,
              then: () => {
                  check(stack.depth === 2 && second.x === 0 && !first.visible && test.swiped === 1, "nothing popped: " + stack.depth)
                  begin()
                  moves(4, 10)
                  end(200)
                  // The settle runs: a new swipe starts from where the page is on the screen.
                  begin()
                  moves(4, 1)
                  check(second.x > 50, "a new swipe catches the settle where it is: " + second.x)
                  end(200)
              } },
            { what: "the caught swipe settles", until: () => !stack.busy,
              then: () => {
                  begin()
                  moves(4, 4)
                  end(0)
              } },
            { what: "a flick pops", until: () => !stack.busy && stack.depth === 1,
              then: () => {
                  check(test.swiped === 2, "the flick popped")
                  begin()
                  moves(4, 30)
                  check(first.x > 0 && first.x < 300, "with one page the page stretches less than the fingers: " + first.x)
                  end(200)
              } },
            { what: "the stretched page comes back", until: () => !stack.busy,
              then: () => {
                  check(first.x === 0 && stack.depth === 1 && test.swiped === 2, "one page: nothing pops")
                  Theme.motionScale = 0
                  stack.open(second)
                  begin()
                  moves(4, Math.round(stack.width / 20))
                  check(second.x === 0, "reduced motion: the page does not move")
                  end(200)
              } },
            { what: "reduced motion: a committed swipe pops", until: () => !stack.busy && stack.depth === 1,
              then: () => {
                  check(test.swiped === 3, "popped with reduced motion")
                  Theme.motionScale = 1
              } },
        ]
    }
}
