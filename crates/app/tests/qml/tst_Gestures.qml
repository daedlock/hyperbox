import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The Gestures recognizer, through Qt's platform input path
// (WheelInput: QWindowSystemInterface, as the Wayland plugin sends it): a sideways touchpad swipe
// goes to the item with a horizontal swipe, a vertical one still scrolls the list from the first
// event, content that can scroll that way keeps the swipe, mouse tilt and Shift+wheel notches
// step, Ctrl+wheel and a pinch zoom; an input-only overlay hides nothing. A mouse notch is a
// mouse whatever phase the platform stamps on it, a scroll without a ScrollBegin still swipes,
// and Shift+wheel over a swipe target without a wheelStepped handler scrolls the list under it.
Item {
    id: test
    width: 800
    height: 400
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }

    readonly property int shift: 0x02000000
    readonly property int ctrl: 0x04000000
    property real clock: 1000
    property var log: []
    property bool allowSwipe: true
    function names() { return log.map(e => e[0]).join(" ") }

    // A touchpad swipe as Wayland sends it: ScrollBegin without a delta, `count` updates of
    // (dx, dy) finger pixels 10 ms apart, then ScrollEnd without a delta right after the last.
    function swipe(x, y, dx, dy, count) {
        log = []
        WheelInput.sendAt(x, y, 0, 0, 0, 0, Qt.ScrollBegin, true, 0, clock)
        for (let i = 0; i < count; i++) {
            clock += 10
            WheelInput.sendAt(x, y, dx, dy, 12 * dx, 12 * dy, Qt.ScrollUpdate, true, 0, clock)
        }
        WheelInput.sendAt(x, y, 0, 0, 0, 0, Qt.ScrollEnd, true, 0, clock)
        clock += 1000
    }
    // Mouse notches: angle deltas, no pixel delta, no phase.
    function notch(x, y, ax, ay, modifiers) {
        clock += 50
        WheelInput.sendAt(x, y, 0, 0, ax, ay, Qt.NoScrollPhase, false, modifiers, clock)
    }

    Item {
        id: area
        width: 600
        height: 400
        Gestures.swipe: Qt.Horizontal
        Gestures.zoom: true
        Gestures.canSwipe: (dx, dy) => test.allowSwipe
        Gestures.onSwipeBegan: (dx, dy) => test.log.push(["began", dx, dy])
        Gestures.onSwipeMoved: (dx, dy) => test.log.push(["moved", dx, dy])
        Gestures.onSwipeEnded: (vx, vy) => test.log.push(["ended", vx, vy])
        Gestures.onWheelStepped: steps => test.log.push(["step", steps])
        Gestures.onZoomBegan: center => test.log.push(["zoomBegan", center.x, center.y])
        Gestures.onZoomMoved: (scale, center) => test.log.push(["zoomMoved", scale])
        Gestures.onZoomEnded: velocity => test.log.push(["zoomEnded", velocity])
        Gestures.onZoomStepped: (steps, center) => test.log.push(["zoomStep", steps, center.x, center.y])

        ListView {
            id: list
            width: 300
            height: 400
            model: 100
            delegate: Rectangle { width: 300; height: 40; color: index % 2 ? "#333" : "#444" }
            WheelScroller { flickable: list }
        }
        // Wider content: it scrolls sideways itself (Qt's own Flickable wheel).
        Flickable {
            id: strip
            x: 300
            width: 300
            height: 400
            contentWidth: 900
            contentHeight: 400
            flickableDirection: Flickable.HorizontalFlick
            Rectangle { width: 900; height: 400; color: "#246" }
        }
    }
    // Beside the area: a swipe target that handles no wheel notches, over a list (the thread
    // list's row swipe), and below it nothing.
    Item {
        id: plain
        x: 600
        width: 200
        height: 150
        Gestures.swipe: Qt.Horizontal
        Gestures.onSwipeBegan: (dx, dy) => test.log.push(["plainBegan", dx, dy])
        ListView {
            id: plainList
            anchors.fill: parent
            model: 100
            delegate: Rectangle { width: 200; height: 40; color: index % 2 ? "#353" : "#464" }
            WheelScroller { flickable: plainList }
        }
    }
    Rectangle { x: 600; y: 150; width: 200; height: 250; color: "#222" }
    // An input-only overlay over everything (side buttons over the window, as NavRouter): the
    // gestures look past it to the list, the strip and the area.
    Item {
        id: overlay
        width: 800
        height: 400
        z: 10
        TapHandler { acceptedButtons: Qt.BackButton }
    }

    StepDriver {
        id: driver
        timeout: 6000
        steps: [
            { what: "the scene is on screen", until: () => list.count > 0 && test.Window.window && test.Window.window.visible,
              then: () => {
                  Theme.motionScale = 0
                  swipe(150, 200, 4, 0, 8)
                  const ev = test.log
                  check(names() === "began moved moved moved moved moved moved moved ended",
                        "a sideways swipe over the list goes to the area: " + names())
                  check(ev[0][1] === 10 && ev[0][2] === 0, "it begins with the travel so far (4 finger px × 2.5): " + ev[0])
                  check(ev[7][1] === 80, "it ends 80 px away (8 × 4 × 2.5): " + ev[7])
                  // 80 px over the 70 ms from the first update to the end.
                  check(Math.abs(ev[8][1] - 80 * 1000 / 70) < 1 && ev[8][2] === 0, "release speed in px/s: " + ev[8])
                  check(list.contentY === 0, "the list did not move")

                  swipe(150, 200, 1, 0, 6)
                  check(names() === "began moved moved ended" && test.log[0][1] === 10,
                        "the swipe starts only after Theme.gesture.axisLock (8 px): " + JSON.stringify(test.log))

                  test.log = []
                  WheelInput.sendAt(150, 200, 0, 0, 0, 0, Qt.ScrollBegin, true, 0, clock)
                  WheelInput.sendAt(150, 200, 0, -2, 0, -24, Qt.ScrollUpdate, true, 0, clock + 10)
                  const mac = Qt.platform.os === "osx"
                  check(list.contentY === (mac ? 2 : 5), "a vertical swipe scrolls the list from the first event, before the axis lock: " + list.contentY)
                  WheelInput.sendAt(150, 200, 0, -4, 0, -48, Qt.ScrollUpdate, true, 0, clock + 20)
                  WheelInput.sendAt(150, 200, 0, 0, 0, 0, Qt.ScrollEnd, true, 0, clock + 20)
                  clock += 1000
                  check(list.contentY === (mac ? 6 : 15) && test.log.length === 0, "and the area gets nothing: " + names())

                  swipe(150, 200, 2, -4, 6)
                  check(test.log.length === 0, "a mostly vertical swipe is not a sideways swipe: " + names())
                  list.contentY = 0

                  swipe(450, 200, -4, 0, 8)
                  check(test.log.length === 0 && strip.contentX > 0, "content that can scroll that way keeps the swipe: "
                        + names() + ", contentX " + strip.contentX)
                  strip.cancelFlick()
                  strip.contentX = 0
                  swipe(450, 200, 4, 0, 8)
                  check(names().startsWith("began"), "at its edge, the swipe goes to the area: " + names())

                  test.allowSwipe = false
                  swipe(150, 200, 4, 0, 8)
                  check(test.log.length === 0, "canSwipe false: no swipe: " + names())
                  test.allowSwipe = true

                  test.log = []
                  notch(150, 200, 120, 0, 0)
                  notch(150, 200, 60, 0, 0)
                  notch(150, 200, 60, 0, 0)
                  notch(150, 200, 0, -120, test.shift)
                  check(JSON.stringify(test.log) === '[["step",1],["step",1],["step",-1]]',
                        "tilt and Shift+wheel notches step, half notches add up: " + JSON.stringify(test.log))
                  test.log = []
                  notch(150, 200, 0, -120, 0)
                  check(test.log.length === 0 && list.contentY > 0, "a plain wheel notch still scrolls the list")
                  list.contentY = 0

                  // macOS gives a mouse wheel a pixel delta too (its line width estimate).
                  test.log = []
                  clock += 50
                  WheelInput.sendAt(150, 200, 20, 0, 120, 0, Qt.NoScrollPhase, false, 0, clock)
                  check(JSON.stringify(test.log) === '[["step",1]]', "a tilt notch with a pixel delta still steps: "
                        + JSON.stringify(test.log))

                  // The Wayland plugin stamps ScrollUpdate on a mouse notch after a touchpad
                  // scroll whose end the window never got.
                  test.log = []
                  clock += 50
                  WheelInput.sendAt(150, 200, 0, 0, 120, 0, Qt.ScrollUpdate, false, 0, clock)
                  check(JSON.stringify(test.log) === '[["step",1]]', "a tilt notch with a stale scroll phase still steps: "
                        + JSON.stringify(test.log))
                  test.log = []
                  clock += 50
                  WheelInput.sendAt(150, 200, 0, 0, 0, -120, Qt.ScrollUpdate, false, 0, clock)
                  check(test.log.length === 0 && list.contentY > 0, "a plain notch with a stale scroll phase scrolls the list: "
                        + list.contentY)
                  list.contentY = 0

                  // A touchpad scroll without its ScrollBegin (the same lost end) still swipes.
                  test.log = []
                  for (let i = 0; i < 6; i++) {
                      clock += 10
                      WheelInput.sendAt(150, 200, 4, 0, 48, 0, Qt.ScrollUpdate, true, 0, clock)
                  }
                  WheelInput.sendAt(150, 200, 0, 0, 0, 0, Qt.ScrollEnd, true, 0, clock)
                  clock += 1000
                  check(names() === "began moved moved moved moved moved ended" && list.contentY === 0,
                        "a swipe with no ScrollBegin begins at its first move: " + names())

                  // Shift+wheel over a swipe target that handles no notches: the list under the
                  // mouse scrolls, as before the gestures.
                  test.log = []
                  notch(700, 100, 0, -120, test.shift)
                  check(test.log.length === 0 && plainList.contentY > 0,
                        "Shift+wheel over a target without wheelStepped scrolls the list under it: "
                        + names() + ", contentY " + plainList.contentY)
                  plainList.contentY = 0

                  test.log = []
                  notch(150, 200, 0, 120, test.ctrl)
                  check(JSON.stringify(test.log) === '[["zoomStep",1,150,200]]', "Ctrl+wheel zooms one step at the pointer: "
                        + JSON.stringify(test.log))
                  test.log = []
                  WheelInput.pinch(150, 200, 1.6)
                  check(names() === "zoomBegan zoomMoved zoomEnded" && Math.abs(test.log[1][1] - 1.6) < 1e-6,
                        "a pinch zooms the area: " + JSON.stringify(test.log))
                  test.log = []
                  WheelInput.pinch(700, 200, 1.6)
                  notch(700, 200, 0, 120, test.ctrl)
                  check(test.log.length === 0, "no zoom outside the area: " + names())
              } },
        ]
    }
}
