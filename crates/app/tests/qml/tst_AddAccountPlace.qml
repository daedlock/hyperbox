import QtQuick
import Hyperbox
import QtTest
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Where the setup card sits and how it moves (motion
// spec T0–T2, Hyperbox Screens), here for another account (first run shows its chooser on the
// full window, tst_MailOnboarding): centered across; its top set by the chooser
// (the chooser's center at 45% of the window height, never closer than 24 px to the top, and room
// below for the tallest usual step). The top stays for every step, so the lockup never moves, the
// app-password how-to included; a taller step moves the card up only as far as necessary; a window
// shorter than the card scrolls. A step change with motion on slides the old
// step left (Next) or right (Back) while the card's height passes through the heights between;
// the card holds still while the pointer is down on it, and changes on release.
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    // The drawn box of the card, in the flow's coordinates (the page may be scrolled).
    function box() {
        const p = flow.card.mapToItem(flow, 0, 0)
        return { x: p.x, y: p.y, width: flow.card.width, height: flow.card.height }
    }
    function chooserTop(h) {
        return Math.max(24, Math.min(Math.round(0.45 * h - flow.chooserHeight / 2), h - 24 - flow.tallestStep))
    }
    function checkCentered(what) {
        const b = box()
        check(Math.abs(b.x + b.width / 2 - flow.width / 2) <= 1, what + ": centered across, got x " + b.x)
    }
    function resize(w, h) {
        frame.width = w
        frame.height = h
    }

    Item {
        id: frame
        width: 1890
        height: 992
        AddAccount { id: flow; anchors.fill: parent; firstRun: false }
    }

    property real startHeight: 0
    property real endHeight: 0
    property real startTop: 0
    property bool watching: false
    property bool sawMove: false
    property bool topMoved: false
    property real leftmost: 0
    property real rightmost: 0
    property real heldHeight: 0
    TestEvent { id: events }
    // A point on the card, in its padding: not on a control.
    function pressCard() { events.mousePress(flow.card, 8, 8, Qt.LeftButton, Qt.NoModifier, -1) }
    function releaseCard() { events.mouseRelease(flow.card, 8, 8, Qt.LeftButton, Qt.NoModifier, -1) }
    // The motion of a change has ended (T1 is 240 ms).
    Timer { id: settled; interval: 400 }
    Connections {
        target: flow.card
        // A height between the old and the new one: the card moved over time.
        function onHeightChanged() {
            if (test.watching && flow.card.height !== test.startHeight && flow.card.height !== test.endHeight)
                test.sawMove = true
        }
        function onYChanged() { if (test.watching && flow.card.y !== test.startTop) test.topMoved = true }
        function onLeaveXChanged() {
            if (!test.watching) return
            test.leftmost = Math.min(test.leftmost, flow.card.leaveX)
            test.rightmost = Math.max(test.rightmost, flow.card.leaveX)
        }
    }
    function watch() {
        test.startHeight = flow.card.height
        test.endHeight = -1
        test.startTop = flow.card.y
        test.sawMove = false
        test.topMoved = false
        test.leftmost = 0
        test.rightmost = 0
        test.watching = true
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "Welcome in a large window", until: () => flow.card.height > 0 && flow.card.ready,
              then: () => {
                  checkCentered("1890 × 992, Welcome")
                  check(Math.abs(flow.chooserHeight - flow.card.chooser()) <= 1, "the chooser (without its Cancel row) sets the top")
                  check(Math.abs(box().y - chooserTop(992)) <= 1, "the chooser's center at 45%, got y " + box().y)
                  resize(1100, 700)
              } },
            { what: "a smaller window sets the top again", until: () => Math.abs(box().x + box().width / 2 - 550) <= 1,
              then: () => {
                  check(Math.abs(box().y - chooserTop(700)) <= 1, "1100 × 700: the chooser's center at 45%, got y " + box().y)
                  // Motion on: Next slides the old step left; the height moves over duration-push.
                  Theme.motionScale = 1
                  pressCard()
                  flow.step = "address"
                  test.heldHeight = flow.card.height
                  settled.restart()
              } },
            { what: "nothing moves while the pointer is down", until: () => !settled.running,
              then: () => {
                  check(flow.card.held, "the card knows the pointer is down")
                  check(flow.card.height === test.heldHeight && !flow.card.stepping, "the card keeps its step while held, got " + flow.card.height)
                  watch()
                  releaseCard()
              } },
            { what: "on release: the step change runs", until: () => flow.card.stepping, layout: false,
              then: () => settled.restart() },
            { what: "Next: the old step left, the lockup stays", until: () => !settled.running && !flow.card.stepping,
              then: () => {
                  test.watching = false
                  check(flow.card.height !== test.startHeight, "the height changed")
                  check(test.sawMove, "the card passed through heights between, not a jump")
                  check(!test.topMoved && box().y === test.startTop, "the top (and the lockup) never moved, got " + box().y)
                  check(test.leftmost <= -Theme.pushOffset + 1 && test.rightmost === 0, "the old step left by push-offset, got " + test.leftmost + " / " + test.rightmost)
                  check(flow.card.enterX === 0 && flow.card.enterOpacity === 1, "the new step at rest")
                  watch()
                  flow.back()
              } },
            { what: "Back runs", until: () => flow.card.stepping, layout: false,
              then: () => settled.restart() },
            { what: "Back: the old step right, the lockup stays", until: () => !settled.running && !flow.card.stepping,
              then: () => {
                  test.watching = false
                  check(flow.step === "welcome", "the chooser")
                  check(test.rightmost >= Theme.pushOffset - 1 && test.leftmost === 0, "the old step right by push-offset, got " + test.leftmost + " / " + test.rightmost)
                  check(!test.topMoved && box().y === test.startTop, "the top never moved, got " + box().y)
                  resize(1280, 800)
                  Theme.motionScale = 0
                  flow.step = "address"
                  flow.address = "lina@fastmail.com"
                  AccountSetup.found(JSON.stringify({ address: "lina@fastmail.com", duplicate: false, known: "fastmail", name: "Fastmail",
                      source: "preset", from: "profile", verified: true, profile: "fastmail", calendar: true, calendar_host: "caldav.fastmail.com",
                      fallback_user: null, help: { app_password: null, settings: null, plans: null },
                      settings: { imap: { host: "imap.fastmail.com", port: 993, security: "tls" }, smtp: { host: "smtp.fastmail.com", port: 465, security: "tls" },
                                  user: "lina@fastmail.com", sent_copy: true } }))
              } },
            { what: "the app-password how-to fits under the chooser's top", until: () => flow.result === "provider" && flow.card.height === flow.card.targetHeight,
              then: () => {
                  const b = box()
                  check(b.y === chooserTop(800) && chooserTop(800) > 24, "the lockup stays where the chooser put it, got y " + b.y)
                  check(b.y + b.height <= 800 - 24, "its bottom at least 24 px from the window bottom, got " + (b.y + b.height))
                  flow.problem = { kind: "password", side: "imap" }
              } },
            { what: "a taller step moves the card up only as far as necessary", until: () => flow.card.height === flow.card.targetHeight && flow.card.height > 700,
              then: () => {
                  const b = box()
                  check(b.y < chooserTop(800), "the card moved up, got y " + b.y)
                  check(Math.abs(b.y + b.height - (800 - 24)) <= 1, "its bottom 24 px from the window bottom, got " + (b.y + b.height))
                  check(flow.page.contentHeight === flow.page.height, "no page scroll")
                  resize(900, 420)
                  flow.found = { known: "", name: "north.example", source: "none", fallback_user: null }
                  flow.address = "lina@north.example"
                  flow.step = "manual"
              } },
            { what: "a short window with the tall form", until: () => flow.step === "manual" && flow.card.width === 560,
              then: () => {
                  checkCentered("900 × 420, manual")
                  check(flow.card.y === 24, "24 px from the top, got " + flow.card.y)
                  check(flow.page.contentHeight >= flow.card.y + flow.card.height + 24, "the page reaches 24 px past the card")
                  check(flow.page.contentHeight > flow.page.height, "the page scrolls")
                  const y = flow.imapHostField.mapToItem(flow, 0, 0).y
                  check(flow.imapHostField.input.activeFocus && y >= 0 && y + flow.imapHostField.height <= flow.height,
                        "the first field has focus and is in view, got y " + y)
                  flow.page.contentY = 0
                  flow.passwordField.input.forceActiveFocus()
              } },
            { what: "focus below the fold scrolls the field into view", until: () => flow.page.contentY > 0,
              then: () => {
                  const y = flow.passwordField.mapToItem(flow, 0, 0).y
                  check(y >= 0 && y + flow.passwordField.height <= flow.height, "the password field is in view, got y " + y)
              } },
        ]
    }
}
