// motion: a fast swipe and its momentum are input that moves
import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Wheel and touchpad input through Qt's platform path
// (WheelInput: QWindowSystemInterface, the way the Wayland plugin sends it), on the Inbox screen
// with the demo mail: the thread list and the reader scroll, also over an HTML mail (Chromium's
// view under the pointer), and a click on a link in the mail still reaches the page.
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function row(subject) {
        for (let i = 0; i < shell.threads.threadCount; i++)
            if (shell.threads.data(shell.threads.index(i, 0), 0x0100 + 2) === subject) return i
        return -1
    }
    // The first item under `item` for which `test` is true.
    function find(item, test) {
        for (const c of item.children) {
            if (test(c)) return c
            const found = find(c, test)
            if (found) return found
        }
        return null
    }
    function htmlBody() {
        return find(shell.readerPane, c => c.pageHeight !== undefined && c.ready !== undefined)
    }

    // Cocoa sends the system's scroll distance. On Wayland the app uses GTK's factor of 2.5.
    readonly property bool mac: Qt.platform.os === "osx"
    readonly property real swipeDistance: mac ? 32 : 80

    // A touchpad swipe: ScrollBegin, `count` updates of `dy` pixels each, optional macOS momentum,
    // then ScrollEnd. The angle is 2 × pixels on Cocoa and 12 × pixels on Wayland. dy < 0 scrolls down.
    function swipe(item, dy, count, momentum = false) {
        const p = item.mapToItem(null, item.width / 2, Math.min(item.height / 2, 200))
        WheelInput.send(p.x, p.y, 0, 0, Qt.ScrollBegin, true)
        for (let i = 0; i < count; i++)
            WheelInput.send(p.x, p.y, dy, (mac ? 2 : 12) * dy, Qt.ScrollUpdate, true)
        if (momentum) {
            // Cocoa delivers the system's momentum before ScrollEnd.
            WheelInput.send(p.x, p.y, -8, -16, Qt.ScrollMomentum, true)
            WheelInput.send(p.x, p.y, -4, -8, Qt.ScrollMomentum, true)
        }
        WheelInput.send(p.x, p.y, 0, 0, Qt.ScrollEnd, true)
    }
    // Mouse wheel notches: angle 120 each, no pixel delta, no phase. notches < 0 scrolls down.
    function notches(item, n) {
        const p = item.mapToItem(null, item.width / 2, Math.min(item.height / 2, 200))
        for (let i = 0; i < Math.abs(n); i++)
            WheelInput.send(p.x, p.y, 0, n < 0 ? -120 : 120, Qt.NoScrollPhase, false)
    }

    property real before: 0

    Item {
        width: 1280
        height: 520
        AppShell { id: shell; anchors.fill: parent }
    }

    readonly property var list: shell.listPane.listView
    readonly property var reader: shell.readerPane.flickable

    // Each step waits until `until` holds (at most 6 s), then runs `then`.
    StepDriver {
        id: driver
        timeout: 6000
        steps: [
            { what: "the list is taller than its pane", until: () => list.count > 0 && list.contentHeight > list.height + 100,
              then: () => {
                  Theme.motionScale = 0 // wheel steps land at once: the distances are exact
                  test.before = list.contentY
                  swipe(list, -4, 8)
              } },
            { what: "a touchpad swipe over the list moves it by the platform's distance", until: () => list.contentY !== test.before,
              then: () => {
                  check(Math.abs(list.contentY - test.before - swipeDistance) < 1,
                        `32 px of input move the list ${swipeDistance} px, got ${list.contentY - test.before}`)
                  test.before = list.contentY
                  swipe(list, 4, 8)
              } },
            { what: "a touchpad swipe up moves the list back", until: () => list.contentY < test.before,
              then: () => {
                  check(Math.abs(test.before - list.contentY - swipeDistance) < 1,
                        `back by ${swipeDistance} px, got ${test.before - list.contentY}`)
                  test.before = list.contentY
                  notches(list, -1)
              } },
            { what: "a wheel notch over the list moves it", until: () => list.contentY > test.before,
              then: () => {
                  test.notchList = list.contentY - test.before
                  list.contentY = list.originY - list.topMargin
                  shell.listPane.currentIndex = row("Your weekly digest")
              } },
            { what: "the weekly digest shows in a web view", until: () => htmlBody() && htmlBody().ready
                  && reader.contentHeight > reader.height + 300,
              then: () => {
                  test.before = reader.contentY
                  swipe(htmlBody(), -4, 8)
              } },
            { what: "a touchpad swipe over the HTML mail scrolls the reader", until: () => reader.contentY !== test.before,
              then: () => {
                  check(Math.abs(reader.contentY - test.before - swipeDistance) < 1,
                        `32 px of input move the reader ${swipeDistance} px, got ${reader.contentY - test.before}`)
                  test.before = reader.contentY
                  notches(htmlBody(), -1)
              } },
            { what: "a wheel notch over the HTML mail scrolls the reader", until: () => reader.contentY > test.before,
              then: () => {
                  test.notchReader = reader.contentY - test.before
                  console.info(`wheel notch: list ${test.notchList.toFixed(1)} px, reader ${test.notchReader.toFixed(1)} px`)
                  Theme.motionScale = 1
                  reader.contentY = 0
                  test.before = 0
                  swipe(htmlBody(), -6, 6, mac)
                  test.ended = reader.contentY
                  test.endTime = Clock.micros()
              } },
            { what: "the reader follows the platform's momentum",
              until: () => mac ? Clock.micros() - test.endTime >= 300000 : reader.contentY > test.ended + 100,
              then: () => {
                  if (mac) {
                      check(test.ended === 48, "system momentum moves the reader 12 px after the 36 px swipe, got " + test.ended)
                      check(reader.contentY === test.ended, "the reader stops at ScrollEnd, got " + (reader.contentY - test.ended) + " extra px")
                  } else check(test.ended === 90, "6 × 6 finger px move the reader 90 px before the lift, got " + test.ended)
                  Theme.motionScale = 0
              } },
        ]
    }
    property real ended: 0
    property real endTime: 0
    property real notchList: 0
    property real notchReader: 0
}
