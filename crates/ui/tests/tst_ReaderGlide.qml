// env: QSG_USE_SIMPLE_ANIMATION_DRIVER=1
import QtQuick
import QtQuick.Layouts
import QtTest
import Hyperbox.Ui
import "support"

// A send step makes the reader's page shorter at its end (the answered card folds): the scroll
// position clamps, and the page glides from where it was on the step's curve, on the render
// thread, so nothing jumps. A page that did not clamp does not move, the arm lasts one layout,
// a glide takes over from a running one, and a pinch or a window that hides stops it.
Item {
    id: test
    readonly property bool busy: driver.busy
    property real markAt: 0
    property real clampedBy: 0

    ReaderPane {
        id: pane
        anchors.fill: parent
        Rectangle { Layout.fillWidth: true; implicitHeight: 400; color: "#202040" }
        Rectangle { Layout.fillWidth: true; implicitHeight: 600; color: "#204020" }
        Rectangle {
            id: last
            Layout.fillWidth: true
            implicitHeight: 500
            color: "#402020"
            Rectangle { y: 20; width: parent.width; height: 4; color: "#ff0000" }
        }
    }
    Rectangle { id: early; width: 1; height: 1 }
    Rectangle { id: late; width: 1; height: 1 }
    OpacityAnimator { id: earlyEnd; target: early; from: 1; to: 0.5 }
    OpacityAnimator { id: lateEnd; target: late; from: 1; to: 0.5 }
    TestResult { id: result }

    readonly property Flickable scroll: pane.flickable
    readonly property Item frame: scroll.contentItem.children[0]
    property var glideMotion: null
    Component.onCompleted: {
        for (let i = 0; i < pane.data.length; i++)
            if (pane.data[i] instanceof YAnimator) glideMotion = pane.data[i]
    }
    // The references start in the GUI step that starts the glide (the page's layout pass).
    property bool timing: false
    Connections {
        target: test.glideMotion
        enabled: test.timing
        function onRunningChanged() {
            if (!test.glideMotion.running) return
            test.timing = false
            earlyEnd.duration = 0.9 * test.glideMotion.duration
            lateEnd.duration = 1.1 * test.glideMotion.duration
            earlyEnd.start()
            lateEnd.start()
        }
    }
    function check(ok, what) {
        if (!ok) driver.fail(what)
    }
    function toEnd() { scroll.contentY = scroll.contentHeight - scroll.height }
    // Where the red mark is on screen, from a grab (the render thread's place, not the GUI's).
    function markOnScreen() {
        const img = result.grabImage(test)
        const x = Math.round(test.width / 2)
        for (let y = 0; y < img.height; y++)
            if (img.red(x, y) === 255 && img.green(x, y) === 0) return y
        return -1
    }

    StepDriver {
        id: driver
        steps: [
            { what: "at the page's end", then: () => { test.toEnd() } },
            { what: "the page gets shorter at its end", then: () => {
                  test.markAt = test.markOnScreen()
                  test.check(test.markAt > 0, "the mark shows")
                  const y = test.scroll.contentY
                  pane.glideNextClamp(Theme.spring.smooth.curve, Theme.spring.smooth.duration)
                  test.timing = true
                  last.implicitHeight = 300
                  test.clampedBy = y
              } },
            { what: "it clamps and glides from where it was", layout: false, until: () => test.glideMotion.running,
              then: () => {
                  test.clampedBy -= test.scroll.contentY
                  test.check(test.clampedBy === 200, "the scroll position clamps by 200, got " + test.clampedBy)
                  test.check(test.glideMotion.from === -200 && test.glideMotion.to === 0, "the glide runs from -200 to 0, got " + test.glideMotion.from)
                  test.check(test.glideMotion.duration === Theme.spring.smooth.duration
                             && test.glideMotion.easing.bezierCurve.join() === Theme.spring.smooth.curve.join(), "the glide runs on the step's curve and duration")
                  const now = test.markOnScreen()
                  test.check(Math.abs(now - test.markAt) < 30, "the content stays where it was (the clamp would move it 200 px): " + test.markAt + " then " + now)
              } },
            { what: "the glide ends on time", layout: false, until: () => !test.glideMotion.running,
              then: () => {
                  test.check(!earlyEnd.running && lateEnd.running, "the glide lasts the step's duration")
                  test.check(test.frame.y === 0, "the page is at its place at the end")
              } },
            { what: "the page at rest", until: () => !lateEnd.running,
              then: () => {
                  const now = test.markOnScreen()
                  test.check(Math.abs(now - (test.markAt + 200)) <= 1, "the content ends where the clamp put it: " + (test.markAt + 200) + ", got " + now)
                  // At the top, a shorter page does not move the scroll position: no glide.
                  test.scroll.contentY = 0
                  pane.glideNextClamp(Theme.spring.smooth.curve, Theme.spring.smooth.duration)
                  last.implicitHeight = 200
              } },
            { what: "no clamp, no glide", then: () => {
                  test.check(!test.glideMotion.running && pane.clampGlide === null, "a page that does not clamp does not glide")
                  // The arm lasts one frame: a later change of the page is not the step's.
                  last.implicitHeight = 600
                  test.toEnd()
              } },
            { what: "armed with no change", then: () => {
                  pane.glideNextClamp(Theme.spring.smooth.curve, Theme.spring.smooth.duration)
                  early.color = "#010101"
              } },
            { what: "the arm lapses with the next frame", until: () => pane.clampGlide === null,
              then: () => last.implicitHeight = 400 },
            { what: "jumps as it always did", then: () => {
                  test.check(!test.glideMotion.running, "no glide outside a step")
                  test.toEnd()
                  pane.glide(-100, Theme.spring.smooth.curve, 2000)
              } },
            { what: "a glide takes over from a running one", layout: false,
              then: () => {
                  pane.glide(-50, Theme.spring.smooth.curve, 2000)
                  test.check(test.glideMotion.running && test.glideMotion.from <= -100 && test.glideMotion.from >= -150,
                             "the new glide starts where the page is plus its own move, got " + test.glideMotion.from)
                  pane.beginPinch(Qt.point(200, 200))
                  test.check(!test.glideMotion.running && test.frame.y === 0, "a pinch stops the glide")
                  pane.endPinch(true)
                  pane.glide(-100, Theme.spring.smooth.curve, 2000)
              } },
            { what: "a window that hides stops the glide", layout: false,
              then: () => {
                  test.check(test.glideMotion.running, "the glide runs")
                  test.Window.window.hide()
                  test.check(!test.glideMotion.running && test.frame.y === 0, "a hidden window ends the glide at its place")
                  test.Window.window.show()
              } },
        ]
    }
}
