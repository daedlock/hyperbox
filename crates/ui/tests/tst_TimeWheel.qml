import QtQuick
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. TimeButton and its TimeWheel with real keys, wheel notches and
// clicks: the wheel opens with the band on the button's line and its text over the button's
// text, on 4:10 (a row of its own between the quarter hours); a notch turns one row and the time
// follows (`turned`); a click on another row turns to it; a click on the band keeps the time and
// gives the focus back; Esc turns the time back to 4:10; an end wheel starts after its start and
// shows each row's length.
Item {
    id: test
    width: 400
    height: 400
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function key(k) { events.keyClick(k, Qt.NoModifier, -1) }
    TestEvent { id: events }
    TestCase { id: wheelInput; when: false }

    property var log: []
    readonly property var wheel: start.wheelItem

    TimeButton {
        id: start
        x: 60; y: 160
        minute: 16 * 60 + 10
        label: "Start time"
        clock: m => Math.floor(m / 60) + ":" + String(m % 60).padStart(2, "0")
        onTurned: m => { test.log.push(m); minute = m }
    }
    TimeButton {
        id: end
        x: 200; y: 160
        minute: 17 * 60
        first: start.minute + 15; last: 1440; lengthFrom: start.minute
        label: "End time"
        clock: start.clock
    }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "a click opens the wheel", until: () => start.width > 0,
              then: () => events.mouseClick(start, start.width / 2, start.height / 2, Qt.LeftButton, Qt.NoModifier, -1) },
            { what: "the wheel opens", until: () => test.wheel?.opened,
              then: () => {
                  const w = test.wheel
                  check(start.open && w.minutes[w.current] === 970 && w.minutes[w.current - 1] === 960 && w.minutes[w.current + 1] === 975,
                      "it opens on 4:10, between 4:00 and 4:15")
                  const band = start.mapToItem(null, 0, start.height / 2).y
                  check(Math.abs(w.y + w.height / 2 - band) < 1, "the band is on the button's line")
                  check(Math.abs(w.x + w.textInset - start.mapToItem(null, 0, 0).x) < 1, "the text is over the button's text")
                  wheelInput.mouseWheel(w.contentItem, w.width / 2, w.height / 2, 0, -120)
              } },
            { what: "a notch turns one row", until: () => test.wheel.position === test.wheel.target && test.log.length > 0,
              then: () => {
                  check(test.log.join() === "975", "turned once, to 4:15; got " + test.log)
                  // Two rows below the band, as the drum draws them.
                  const w = test.wheel, a = 2 * w.step
                  const y = w.height / 2 + w.drumRadius * Math.sin(a) / (1 - w.drumRadius * (Math.cos(a) - 1) / w.perspective)
                  events.mouseClick(w.contentItem, w.width / 2, y, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "a click on a row turns to it", until: () => test.wheel.position === test.wheel.target && start.minute === 1005,
              then: () => {
                  check(test.wheel.visible, "a click on a row does not close the wheel")
                  const w = test.wheel
                  events.mouseClick(w.contentItem, w.width / 2, w.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "a click on the band keeps the time", until: () => !test.wheel.visible,
              then: () => {
                  check(start.minute === 1005 && start.activeFocus, "4:45 is kept, and the focus is back")
                  test.log = []
                  start.minute = 970
                  key(Qt.Key_Space)
              } },
            { what: "Space opens it again", until: () => test.wheel.opened,
              then: () => { key(Qt.Key_Up); key(Qt.Key_Up) } },
            { what: "Up turns back", until: () => start.minute === 945,
              then: () => key(Qt.Key_Escape) },
            { what: "Esc turns the time back", until: () => !test.wheel.visible,
              then: () => {
                  check(start.minute === 970 && test.log[test.log.length - 1] === 970, "back to 4:10; got " + test.log)
                  end.openWheel()
              } },
            { what: "the end wheel opens", until: () => end.wheelItem?.opened,
              then: () => {
                  const w = end.wheelItem
                  check(w.minutes[0] === 990 && w.lengthAt(0) === "20 min" && w.minutes[w.count - 1] === 1440,
                      "the end runs from the first quarter hour after the start to midnight, with lengths")
                  check(w.width >= 188, "the end wheel is wide enough for the lengths: " + w.width)
                  key(Qt.Key_Return)
              } },
            { what: "Enter closes it", until: () => !end.wheelItem.visible },
        ]
    }
}
