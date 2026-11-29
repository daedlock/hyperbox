// env: QSG_RENDER_LOOP=basic
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Exercise the shipped popups and keyboard controls, including a second input during the fade.
// The event editor has no disclosure since HB-165 (96e63a5a): its guests are chips, as on the
// EventCreate artboard.
// The height is set once per change (docs/adr/0012): full at the start of an opening, given back
// at the end of a closing; the content fades, and a reversal starts from the opacity on screen.
Item {
    id: test
    readonly property bool busy: driver.busy
    property int section: 0
    property var popup
    property var header
    property var body
    property var retainedItem
    property real headerTop
    property real startedAt
    property real collapsedHeight
    // The motion phases run four times slower than full motion: the reversal checks must act while
    // a fade runs, and a slow software renderer (CI) can finish a 100 ms fade between two ticks.
    readonly property real slow: 4
    readonly property var event: ({
        key: "motion", title: "Weekly planning", calendar: "Team", account: "Example",
        startMs: new Date(2026, 10, 12, 12).getTime(), endMs: new Date(2026, 10, 12, 13).getTime(),
        notes: "Design review", invitationDetails: "Design review\nMeeting ID: 1234\nPasscode: 4567\nDial in from your phone.",
        guests: ["Mia", "Leo", "Sam", "Ana"].map(n => ({name: n, email: n + "@example.com", status: "accepted"}))
    })
    TestEvent { id: input }
    Item { id: anchor; x: 220; y: 46; width: 160; height: 40 }
    EventDetailsCard { id: details }
    function find(item, predicate) {
        if (!item) return null
        if (predicate(item)) return item
        for (const child of item.children) {
            const hit = find(child, predicate)
            if (hit) return hit
        }
        return null
    }
    function check(ok, message) {
        if (!ok) driver.fail("calendar disclosure section " + section + ": " + message)
        return ok
    }
    function toggle() { input.keyClick(Qt.Key_Space, Qt.NoModifier, -1) }
    function headerY() { return header.mapToItem(null, 0, 0).y }
    function fullHeight() { return body.topInset + body.item.implicitHeight }
    function checkFrame() {
        check(body.clip && Math.abs(headerY() - headerTop) <= 1, "clipped reveal, stationary toggle")
        check(header.activeFocus, "keyboard focus stays on the disclosure")
        const icon = find(header, i => i.name === "chevron-right")
        check(icon && Math.abs(icon.rotation - 90 * body.progress) < 1, "chevron follows the disclosure state")
        check(body.moving && Math.abs(body.implicitHeight - fullHeight()) < 1, "the full height is held while the content fades")
    }
    Component.onCompleted: {
        Theme.motionScale = 0
        details.showFor(anchor, event, Qt.point(0,0))
    }
    // The same steps run for the invitation (section 0), then for the guests (section 1).
    function sectionSteps() {
        return [
            { what: "the details card opens with the disclosure",
              until: () => {
                  popup = details
                  if (!popup.opened) return false
                  body = find(popup.contentItem, i => i.objectName === (section === 0 ? "calendarInvitationBody" : "calendarGuestsBody"))
                  header = find(popup.contentItem, i => i.objectName === (section === 0 ? "calendarInvitationToggle" : "calendarGuestsToggle"))
                  return body && header
              },
              then: () => {
                  header.forceActiveFocus(Qt.TabFocusReason)
                  if (body.expanded) toggle()
              } },
            // The card's layouts take a new height at the next polish: the driver waits for it.
            { what: "the disclosure is closed", until: () => body.progress === 0 && !body.item,
              then: () => {
                  headerTop = headerY()
                  collapsedHeight = popup.height
                  Theme.motionScale = slow
                  toggle()
                  check(body.progress === 1 && body.item, "an opening loads its content at once")
                  checkFrame()
                  startedAt = Date.now()
              } },
            // Halfway through the fade in, toggle again: the fade out starts from the opacity on screen.
            { what: "halfway through the fade in", until: () => Date.now() - startedAt >= Theme.duration.base * slow / 2,
              then: () => {
                  checkFrame()
                  retainedItem = body.item
                  toggle()
                  // The fade runs on the render thread: its value on screen is not readable here.
                  check(body.progress === 0 && body.item === retainedItem, "reversal keeps the content")
                  checkFrame()
                  startedAt = Date.now()
              } },
            { what: "a quarter through the fade out", until: () => Date.now() - startedAt >= Theme.duration.exit * slow / 4,
              then: () => {
                  checkFrame()
                  toggle()
                  check(body.item === retainedItem && body.progress === 1, "reversing a close reuses content")
              } },
            { what: "the opening ends", until: () => !body.moving,
              then: () => {
                  check(body.progress === 1 && body.item.parent.opacity === 1 && Math.abs(body.height - fullHeight()) < 1
                        && popup.height >= collapsedHeight + body.height - 1, "an opened disclosure rests at its full height")
                  toggle()
                  check(body.progress === 0 && Math.abs(body.implicitHeight - fullHeight()) < 1, "a closing keeps its height until the fade ends")
              } },
            { what: "the closing ends", until: () => !body.moving,
              then: () => {
                  check(body.implicitHeight === 0 && !body.item, "a closed disclosure gives its height back and unloads")
                  console.info("Calendar disclosure", section, "closed")
                  Theme.motionScale = 0
                  check(body.progress === 0 && !body.moving && !body.item, "a closed disclosure stays unloaded")
              } },
            { what: "reduced motion opens",
              then: () => {
                  check(Math.abs(popup.height - collapsedHeight) < 1, "popup returns to its resting height")
                  toggle()
                  check(body.progress === 1 && !body.moving && body.item, "reduced motion opens synchronously")
              } },
            { what: "reduced motion closes",
              then: () => {
                  toggle()
                  check(body.progress === 0 && !body.item && !body.moving, "reduced motion closes synchronously")
                  if (++section === 2 && driver.busy)
                      console.info("PASS: details invitation and details guests disclose with a reversible fade and one layout")
              } },
        ]
    }
    StepDriver {
        id: driver
        interval: 16
        // 120 ticks of 16 ms.
        timeout: 1920
        steps: [
            ...test.sectionSteps(),
            ...test.sectionSteps(),
            { what: "the details card closes", then: () => details.close() },
            { what: "the details card is closed", until: () => !details.visible },
        ]
    }
}
