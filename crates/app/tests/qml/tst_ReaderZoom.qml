// motion: the list stretches past its top under the fingers: input that moves
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Overscroll and reader zoom on the Inbox, input through Qt's
// platform path (WheelInput): on Linux a touchpad past the top of the list does nothing; on an
// elastic platform (macOS) it stretches the list (a transform, contentY stays) and it springs back; back past the end, the rest scrolls; a mouse wheel at the
// end does nothing. A stretch whose lift the window never got springs back on a mouse notch, a
// press, a pointer that moves, or (phaseless events) after a pause. Ctrl+wheel, Ctrl+= / Ctrl+0
// and a pinch over the reader change the text zoom of its pages (MailPage.fitScale), in steps.
Item {
    id: test
    readonly property bool busy: driver.busy
    TestEvent { id: input }

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function find(item, test) {
        for (const c of item.children) {
            if (test(c)) return c
            const found = find(c, test)
            if (found) return found
        }
        return null
    }
    function row(subject) {
        for (let i = 0; i < shell.threads.threadCount; i++)
            if (shell.threads.data(shell.threads.index(i, 0), 0x0100 + 2) === subject) return i
        return -1
    }
    function htmlBody() {
        return find(shell.readerPane, c => c.pageHeight !== undefined && c.ready !== undefined && c.page !== undefined)
    }

    property real clock: 1000
    property real startY: 0
    property real momentumStart: 0
    readonly property var list: shell.listPane.listView
    // The WheelScroller's step for one notch.
    function notch() { return Math.pow(Math.max(1, list.height), 2 / 3) * Qt.styleHints.wheelScrollLines / 3 }
    readonly property var reader: shell.readerPane.flickable
    // The list's overscroll transform (`transform` cannot be bound: read it each time).
    function stretch() { return list.contentItem.transform[0] ?? null }
    function center(item) { return item.mapToItem(null, item.width / 2, Math.min(item.height / 2, 200)) }
    function begin(p) { WheelInput.sendAt(p.x, p.y, 0, 0, 0, 0, Qt.ScrollBegin, true, 0, clock) }
    function update(p, dy) { clock += 10; WheelInput.sendAt(p.x, p.y, 0, dy, 0, 12 * dy, Qt.ScrollUpdate, true, 0, clock) }
    function momentum(p, dy) { clock += 10; WheelInput.sendAt(p.x, p.y, 0, dy, 0, 2 * dy, Qt.ScrollMomentum, true, 0, clock) }
    function end(p) { WheelInput.sendAt(p.x, p.y, 0, 0, 0, 0, Qt.ScrollEnd, true, 0, clock); clock += 1000 }

    Item {
        width: 1280
        height: 520
        AppShell { id: shell; anchors.fill: parent }
    }

    StepDriver {
        id: driver
        timeout: 8000
        steps: [
            { what: "the list is taller than its pane", until: () => test.list.count > 0 && test.list.contentHeight > test.list.height + 100,
              then: () => {
                  Theme.motionScale = 1
                  const p = test.center(test.list)
                  const top = test.list.contentY
                  const scroller = test.find(test.list, c => c.elastic !== undefined)
                  test.begin(p)
                  for (let i = 0; i < 4; i++) test.update(p, 4)
                  test.end(p)
                  check(Qt.platform.os === "osx" || (!scroller.elastic && test.stretch().y === 0 && test.list.contentY === top),
                        "on Linux the list stops at its top: " + test.stretch().y)
                  scroller.elastic = true // as on macOS
                  test.begin(p)
                  for (let i = 0; i < 4; i++) test.update(p, 4)
                  check(test.stretch() && test.stretch().y > 0 && test.stretch().y < 40,
                        "past the top, the list follows with resistance: " + (test.stretch() ? test.stretch().y : "no transform"))
                  check(test.list.contentY === top, "contentY stays at the top: " + test.list.contentY)
                  test.end(p)
              } },
            { what: "the list springs back when the fingers lift", until: () => test.stretch().y === 0,
              then: () => {
                  const p = test.center(test.list)
                  test.begin(p)
                  for (let i = 0; i < 4; i++) test.update(p, 20)
                  const held = test.stretch().y
                  check(held > 0, "the fingers stretch the list")
                  test.momentum(p, 16)
                  check(test.stretch().y <= held, "momentum does not pull the list farther: " + test.stretch().y)
                  test.momentumStart = Clock.micros()
              } },
            { what: "the list returns during momentum, before ScrollEnd", until: () => Clock.micros() - test.momentumStart >= 400000,
              then: () => {
                  const p = test.center(test.list)
                  check(test.stretch().y === 0, "the list is back at its top during momentum: " + test.stretch().y)
                  test.momentum(p, 4)
                  check(test.stretch().y === 0, "late momentum cannot stretch the list again: " + test.stretch().y)
                  test.end(p)
              } },
            { what: "a swipe reaches the top in momentum", until: () => test.stretch().y === 0,
              then: () => {
                  const p = test.center(test.list)
                  const top = test.list.originY - test.list.topMargin
                  test.list.contentY = top + 10
                  test.begin(p)
                  test.momentum(p, 20)
                  test.momentum(p, 10)
                  check(test.list.contentY === top && test.stretch().y === 0, "momentum reaches the top and stops there")
                  test.end(p)
              } },
            { what: "the fingers reverse at the top", until: () => test.stretch().y === 0,
              then: () => {
                  const p = test.center(test.list)
                  const top = test.list.contentY
                  test.begin(p)
                  for (let i = 0; i < 2; i++) test.update(p, 4)
                  for (let i = 0; i < 5; i++) test.update(p, -4)
                  check(test.stretch().y === 0 && test.list.contentY > top, "back past the end, the rest scrolls the list: " + test.list.contentY)
                  test.end(p)
                  test.list.contentY = top
                  WheelInput.sendAt(p.x, p.y, 0, 0, 0, 120, Qt.NoScrollPhase, false, 0, test.clock)
                  check(test.stretch().y === 0 && test.list.contentY === top, "a mouse wheel at the top does nothing")
                  // macOS gives a mouse wheel a pixel delta too: still a wheel, by its source.
                  WheelInput.sendAt(p.x, p.y, 0, 60, 0, 120, Qt.NoScrollPhase, false, 0, test.clock)
                  check(test.stretch().y === 0 && test.list.contentY === top, "a mouse wheel with a pixel delta at the top does nothing")
                  // Fingers past the top whose lift the window never gets, then a mouse notch.
                  test.begin(p)
                  for (let i = 0; i < 4; i++) test.update(p, 4)
                  check(test.stretch().y > 0, "the fingers stretch the list again")
                  test.clock += 1000
                  WheelInput.sendAt(p.x, p.y, 0, 0, 0, 120, Qt.NoScrollPhase, false, 0, test.clock)
              } },
            { what: "a mouse notch ends a stretch whose lift never came", until: () => test.stretch().y === 0,
              then: () => {
                  const p = test.center(test.list)
                  check(test.list.contentY === test.list.originY - test.list.topMargin, "the list stays at its top: " + test.list.contentY)
                  test.begin(p)
                  for (let i = 0; i < 4; i++) test.update(p, 4)
                  check(test.stretch().y > 0, "the fingers stretch the list")
                  test.clock += 1000
                  WheelInput.click(p.x, p.y, Qt.LeftButton)
              } },
            { what: "a press ends it too", until: () => test.stretch().y === 0,
              then: () => {
                  const p = test.center(test.list)
                  test.begin(p)
                  for (let i = 0; i < 4; i++) test.update(p, 4)
                  check(test.stretch().y > 0, "the fingers stretch the list")
                  test.clock += 1000
                  WheelInput.movePointer(p.x + 40, p.y + 40)
              } },
            { what: "a pointer that moves ends it", until: () => test.stretch().y === 0,
              then: () => {
                  // A touchpad without scroll phases: pixel deltas, no phase, never an end.
                  const p = test.center(test.list)
                  WheelInput.movePointer(p.x, p.y)
                  for (let i = 0; i < 4; i++) {
                      test.clock += 10
                      WheelInput.sendAt(p.x, p.y, 0, 4, 0, 48, Qt.NoScrollPhase, true, 0, test.clock)
                  }
                  check(test.stretch().y > 0, "phaseless finger events stretch the list: " + test.stretch().y)
                  test.clock += 1000
              } },
            { what: "a pause ends a phaseless stretch", until: () => test.stretch().y === 0,
              then: () => {
                  const p = test.center(test.list)
                  test.startY = test.list.contentY
                  // A macOS mouse wheel: a pixel delta (the line width estimate) with the notch.
                  WheelInput.sendAt(p.x, p.y, 0, -40, 0, -120, Qt.NoScrollPhase, false, 0, test.clock)
                  check(test.stretch().y === 0, "a mouse wheel with a pixel delta never stretches")
              } },
            { what: "a mouse wheel with a pixel delta moves one notch, not its pixels", until: () => Math.abs(test.list.contentY - test.startY - test.notch()) < 0.5,
              then: () => {
                  const p = test.center(test.list)
                  const end = test.list.originY + test.list.contentHeight + test.list.bottomMargin - test.list.height
                  test.list.contentY = end
                  WheelInput.sendAt(p.x, p.y, 0, -40, 0, -120, Qt.NoScrollPhase, false, 0, test.clock)
                  check(test.stretch().y === 0 && test.list.contentY === end, "a mouse wheel at the end never scrolls past it: " + (test.list.contentY - end))
                  shell.listPane.currentIndex = test.row("Your weekly digest")
              } },
            { what: "the weekly digest shows in a web view", until: () => test.htmlBody() && test.htmlBody().ready && test.htmlBody().page,
              then: () => {
                  check(test.htmlBody().page.fitScale === 1, "the page starts at 100%: " + test.htmlBody().page.fitScale)
                  const p = test.center(test.reader)
                  WheelInput.sendAt(p.x, p.y, 0, 0, 0, 120, Qt.NoScrollPhase, false, 0x04000000, test.clock)
                  check(shell.messageStack.textZoom === 1.1, "Ctrl+wheel zooms one step: " + shell.messageStack.textZoom)
              } },
            { what: "the page takes the zoom", until: () => Math.abs(test.htmlBody().page.fitScale - 1.1) < 0.005,
              then: () => {
                  input.keyClick(Qt.Key_0, Qt.ControlModifier, -1)
                  check(shell.messageStack.textZoom === 1, "Ctrl+0 goes back to 100%")
                  input.keyClick(Qt.Key_Equal, Qt.ControlModifier, -1)
                  check(shell.messageStack.textZoom === 1.1, "Ctrl+= zooms in one step: " + shell.messageStack.textZoom)
                  input.keyClick(Qt.Key_Minus, Qt.ControlModifier, -1)
                  check(shell.messageStack.textZoom === 1, "Ctrl+- zooms out one step: " + shell.messageStack.textZoom)
                  const p = test.center(test.reader)
                  WheelInput.pinch(p.x, p.y, 1.6)
                  check(shell.messageStack.textZoom === 1.5, "a pinch to 160% takes the nearest step, 150%: " + shell.messageStack.textZoom)
                  check(shell.readerPane.flickable.contentItem.children[0].scale === 1, "the column scale goes back once the text zooms")
                  WheelInput.pinch(p.x, p.y, 1.02)
                  check(shell.messageStack.textZoom === 1.5, "a small pinch keeps the step")
              } },
            { what: "the page shows at 150%", until: () => Math.abs(test.htmlBody().page.fitScale - 1.5) < 0.005,
              then: () => {
                  input.keyClick(Qt.Key_0, Qt.ControlModifier, -1)
              } },
            { what: "the page is back at 100%", until: () => test.htmlBody().page.fitScale === 1,
              then: () => { } },
        ]
    }
}
