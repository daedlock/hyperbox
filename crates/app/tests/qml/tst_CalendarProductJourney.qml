import QtQuick
import QtTest
import Hyperbox
import "../../../ui/tests/support"

// The native demo bridge uses an in-memory SQLite store. All changes in this journey are local.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var mark
    property point pointerPoint
    property var eventAnchor
    property string createdKey
    readonly property string editedTitle: "updated journey event"
    readonly property string retainedGuest: "colleague@example.com"
    property string contact: "reviewer@example.com"
    TestEvent { id: input }
    CalendarWeekPage { id: calendar; anchors.fill: parent; gravatar: false }

    Item { id: zoomAnchor; x: 340; y: 210; width: 120; height: 48 }
    EventDetailsCard {
        id: zoomCard
        property string openedUrl
        openMeeting: url => { openedUrl = url; return false }
    }
    function find(item, predicate) {
        if (!item) return null
        if (predicate(item)) return item
        for (const child of item.children) {
            const match = find(child, predicate)
            if (match) return match
        }
        return null
    }
    function popup(name) { return find(calendar, i => i.item?.objectName === name)?.item }
    function button(parent, label) { return find(parent, i => i.visible && i.clicked !== undefined && i.text === label) }
    function named(parent, name) { return find(parent, i => i.objectName === name) }
    function block(title) { return find(calendar, i => i.visible && i.occurrence?.title === title && i.clicked !== undefined) }
    function click(item) {
        if (!item?.visible || !item.enabled || item.width <= 0 || item.height <= 0) return false
        input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        return true
    }
    function clickAt(item, x, y) {
        if (!item?.visible) return false
        x = Math.round(x)
        y = Math.round(y)
        pointerPoint = item.mapToItem(test, x, y)
        input.mouseClick(item, x, y, Qt.LeftButton, Qt.NoModifier, -1)
        return true
    }
    function besidePointer(card, description, mustFlip = false) {
        const right = pointerPoint.x + 12
        const flip = right + card.width > test.width - 8
        const x = Math.max(8, Math.min(test.width - card.width - 8, flip ? pointerPoint.x - card.width - 12 : right))
        const y = Math.max(8, Math.min(test.height - card.height - 8, pointerPoint.y))
        return check((!mustFlip || flip) && Math.abs(card.x - x) <= 2 && Math.abs(card.y - y) <= 2,
                     description + ": got " + card.x + "," + card.y + " expected " + x + "," + y)
    }
    function enterText(text) { for (const c of text) input.keyClickChar(c, Qt.NoModifier, -1) }
    function check(condition, reason) {
        if (!condition) driver.fail("calendar product journey: " + reason)
        return condition
    }
    function popups() {
        return {
            details: popup("eventDetailsCard"),
            quick: popup("calendarQuickCreate"),
            editor: popup("calendarEventEditor"),
            modes: named(calendar, "calendarViewMode"),
        }
    }

    // A step whose click can miss (the item is not on screen yet) tries again on the next tick,
    // so the click is part of its `until`.
    StepDriver {
        id: driver
        interval: 70
        // 35 tries of 70 ms.
        timeout: 2450
        steps: [
            { what: "a click on Product sync", until: () => test.click(test.block("Product sync")) },
            { what: "the details show the organizer and the guests", until: () => test.popups().details?.opened,
              then: () => {
                  const details = test.popups().details
                  const avatar = test.find(details.contentItem, i => i.visible && i.name === "Lina Haddad" && i.initials !== undefined)
                  test.mark = test.find(details.contentItem, i => i.visible && i.person === "Lina Haddad" && i.info !== undefined)
                  if (!test.check(avatar && test.find(avatar, i => i.visible && i.text === "L") && test.mark?.info[0] === "star",
                                  "missing organizer portrait fallback or status icon")) return
                  if (!test.check(test.find(details.contentItem, i => i.info?.[0] === "check") &&
                                  test.find(details.contentItem, i => i.info?.[1] === "Tentative"), "missing guest responses")) return
                  if (!test.check(!test.button(details.contentItem, "Edit event"), "guest can edit organizer event")) return
                  test.mark.forceActiveFocus(Qt.TabFocusReason)
              } },
            { what: "the organizer mark has the focus and its tooltip", until: () => test.mark.activeFocus && test.mark.data.some(o => o.text === "Organizer" && o.visible),
              then: () => input.keyClick(Qt.Key_Escape, Qt.NoModifier, -1) },
            { what: "a click on Day", until: () => {
                  const { details, modes } = test.popups()
                  return !details?.visible && test.click(test.button(modes, "Day"))
              } },
            { what: "an off-center click on the Day event", until: () => {
                  const dayEvent = test.block("Product sync")
                  if (calendar.viewMode !== "day" || calendar.dayCount !== 1 || !dayEvent || dayEvent.width < 150) return false
                  return test.clickAt(dayEvent, dayEvent.width * 0.17, dayEvent.height * 0.25)
              } },
            { what: "the details open beside the pointer", until: () => {
                  const details = test.popups().details
                  return details?.opened && test.besidePointer(details, "off-center Day event click")
              },
              then: () => input.keyClick(Qt.Key_Escape, Qt.NoModifier, -1) },
            { what: "Return on the focused event", until: () => !test.popups().details.visible,
              then: () => {
                  const dayEvent = test.block("Product sync")
                  dayEvent.forceActiveFocus(Qt.TabFocusReason)
                  input.keyClick(Qt.Key_Return, Qt.NoModifier, -1)
              } },
            { what: "the keyboard details open at the event", until: () => test.popups().details.opened,
              then: () => {
                  const details = test.popups().details
                  const anchor = test.block("Product sync")
                  if (!test.check(details.anchorItem === anchor, "keyboard lost the selected event")) return
                  const at = anchor.mapToItem(test, 0, 0)
                  const anchorY = Math.max(8, Math.min(test.height - details.height - 8, at.y + (anchor.height - details.height) / 2))
                  if (!test.check(Math.abs(details.y - anchorY) <= 2, "keyboard details used stale click point")) return
                  input.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
              } },
            { what: "a click on Month", until: () => {
                  const { details, modes } = test.popups()
                  return !details.visible && test.click(test.button(modes, "Month"))
              } },
            { what: "a click on the month cell's more link", until: () => {
                  if (calendar.viewMode !== "month" || calendar.rangeStart.getMonth() !== 9 || calendar.rangeStart.getDate() !== 26 || calendar.weekModel.loading) return false
                  const mini = test.find(calendar, i => i.visible && i.monthShown !== undefined)
                  if (!test.check(mini?.monthShown.getMonth() === calendar.viewDate.getMonth(), "mini calendar shows another month")) return false
                  const nov12 = test.find(calendar, i => i.visible && i.entries?.some(e => e.title === "Product sync"))
                  if (!nov12 || !nov12.entries.some(e => e.allDay)) return false
                  const more = test.named(nov12, "monthMore_" + nov12.dayNumber)
                  return test.click(more)
              } },
            { what: "a click on the event in the day list", until: () => {
                  const dayList = test.popup("calendarMonthOverflow")
                  if (!dayList?.opened) return false
                  const target = dayList.rows.find(e => e.title === "Product sync")
                  const row = target && test.named(dayList.contentItem, "monthOverflowEvent_" + target.key)
                  return row && test.clickAt(row, row.width * 0.35, row.height * 0.4)
              } },
            { what: "the details open beside the pointer", until: () => {
                  const details = test.popups().details
                  return details?.opened && details.event?.title === "Product sync" && test.besidePointer(details, "month overflow event click")
              },
              then: () => input.keyClick(Qt.Key_Escape, Qt.NoModifier, -1) },
            { what: "a click on Week", until: () => {
                  const { details, modes } = test.popups()
                  return !details?.visible && test.click(test.button(modes, "Week"))
              } },
            { what: "the week shows", until: () => {
                  const plane = test.named(calendar,"calendarSlotInput")
                  return calendar.viewMode === "week" && plane?.enabled && calendar.rangeStart.getDate() === 9
              },
              then: () => {
                  const plane = test.named(calendar,"calendarSlotInput")
                  // Sunday afternoon is empty in the demo (the long run is at 10:00). Select exactly 13:00–14:00.
                  const x = plane.width * 6.5 / 7, y = calendar.hourHeight * 13
                  input.mousePress(plane, x, y, Qt.LeftButton, Qt.NoModifier, -1)
                  input.mouseMove(plane, x, y + calendar.hourHeight, -1, Qt.LeftButton, Qt.NoModifier)
                  test.pointerPoint = plane.mapToItem(test, x, y + calendar.hourHeight)
                  input.mouseRelease(plane, x, y + calendar.hourHeight, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "quick create opens at the drag release and saves", until: () => {
                  const quick = test.popups().quick
                  if (!quick?.opened || !test.besidePointer(quick, "quick create at drag release", true)) return false
                  if (!test.check(quick.durationMinutes === 60 && quick.day.getDate() === 15, "wrong selected slot")) return false
                  test.enterText("journey event")
                  return test.click(test.named(quick.contentItem,"calendarDraftSave"))
              } },
            { what: "a click near the new event's right edge", until: () => {
                  const block = test.block("journey event")
                  return !test.popups().quick?.visible && block && test.clickAt(block, block.width * 0.82, block.height * 0.35)
              } },
            { what: "the details flip left of the pointer; Edit event", until: () => {
                  const details = test.popups().details
                  if (!details?.opened || details.event?.title !== "journey event" || !test.besidePointer(details, "right-edge details", true)) return false
                  test.eventAnchor = details.anchorItem
                  test.createdKey = details.event.key
                  return test.click(test.button(details.contentItem,"Edit event"))
              } },
            { what: "the editor renames, adds guests and Meet, and saves", until: () => {
                  const editor = test.popups().editor
                  if (!editor?.opened) return false
                  const anchor = test.eventAnchor
                  if (!test.check(anchor && editor.anchorItem === anchor, "editor lost the grid event anchor")) return false
                  if (!test.besidePointer(editor, "editor inherits the original pointer", true)) return false
                  const title = test.named(editor.contentItem, "editEventTitle")
                  if (!test.check(title.activeFocus, "event title does not receive initial focus")) return false
                  input.keyClick(Qt.Key_A, Qt.ControlModifier, -1)
                  test.enterText(test.editedTitle)
                  if (!test.click(test.named(editor.contentItem, "addGuest"))) return false
                  for (const email of [test.contact, test.retainedGuest]) {
                      test.enterText(email)
                      input.keyClick(Qt.Key_Return, Qt.NoModifier, -1)
                  }
                  if (!test.click(test.button(editor.contentItem, "Add Google Meet"))) return false
                  const save = test.named(editor.contentItem, "saveEditedEvent")
                  if (!test.check(save.text === "Save & send updates", "edit does not disclose invitations")) return false
                  return test.click(save)
              } },
            { what: "the edit is saved; a click on the event", until: () => {
                  const editor = test.popups().editor
                  if (editor.visible || !calendar.events.some(e => e.key === test.createdKey && e.title === test.editedTitle &&
                      e.meetPending && [test.contact, test.retainedGuest].every(email => e.guests.some(g => g.email === email)))) return false
                  return test.click(test.block(test.editedTitle))
              } },
            { what: "Edit event again", until: () => {
                  const details = test.popups().details
                  return details.opened && test.click(test.button(details.contentItem,"Edit event"))
              } },
            { what: "the saved guests are chips; remove one", until: () => {
                  const editor = test.popups().editor
                  if (!editor.opened) return false
                  // Guests are chips with a remove button (EventCreate artboard), not a hidden list.
                  if (!test.check(!!test.button(editor.contentItem, "Remove " + test.contact), "saved guests show as chips")) return false
                  return test.click(test.button(editor.contentItem, "Remove " + test.contact))
              } },
            { what: "the chip is gone", until: () => !test.button(test.popups().editor.contentItem, "Remove " + test.contact) },
            { what: "a click on Save", until: () => {
                  const editor = test.popups().editor
                  return !test.button(editor.contentItem, "Remove " + test.contact) && test.click(test.named(editor.contentItem,"saveEditedEvent"))
              } },
            { what: "the guest is removed in the store; a click on the event", until: () => {
                  if (test.popups().editor.visible) return false
                  const saved = calendar.events.filter(e => e.key === test.createdKey || e.title === test.editedTitle || e.title === "journey event")
                  if (saved.length !== 1 || saved[0].key !== test.createdKey || saved[0].title !== test.editedTitle ||
                      saved[0].guests.some(g => g.email === test.contact) || !saved[0].guests.some(g => g.email === test.retainedGuest)) return false
                  return test.click(test.block(test.editedTitle))
              } },
            { what: "Edit event a last time", until: () => {
                  const details = test.popups().details
                  if (!details.opened) return false
                  test.eventAnchor = details.anchorItem
                  return test.click(test.button(details.contentItem, "Edit event"))
              } },
            { what: "a rename, then Escape", until: () => {
                  const editor = test.popups().editor
                  return editor.opened && test.named(editor.contentItem, "editEventTitle").activeFocus
              },
              then: () => {
                  input.keyClick(Qt.Key_A, Qt.ControlModifier, -1)
                  test.enterText("discard this rename")
                  input.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
              } },
            { what: "Escape discards the rename", until: () => !test.popups().editor.visible && test.eventAnchor.activeFocus,
              then: () => {
                  if (!test.check(test.eventAnchor.occurrence.title === test.editedTitle, "Escape saved a discarded rename")) return
                  // Provider extraction is checked against stored events in Rust. This UI fixture
                  // verifies the collapsed and expanded states without contacting a meeting service.
                  zoomCard.showFor(zoomAnchor, {
                      title: "Release review", calendar: "Work", account: "Team", tone: 2,
                      startMs: Date.UTC(2026,10,12,14), endMs: Date.UTC(2026,10,12,15),
                      joinUrl: "https://work.zoom.us/j/123?pwd=example", meetingProvider: "Zoom",
                      notes: "Release checklist.", invitationDetails: "Release checklist.\nJoin Zoom Meeting\nPasscode: 123",
                      role: "viewer", guests: []
                  })
              } },
            { what: "Zoom: Join, Copy link and the invitation", until: () => {
                  if (!zoomCard.opened) return false
                  if (!test.check(test.button(zoomCard.contentItem,"Join Zoom") && !zoomCard.invitationExpanded,
                                  "Zoom must offer a named Join action with invitation collapsed")) return false
                  if (!test.click(test.button(zoomCard.contentItem, "Join Zoom"))) return false
                  if (!test.check(zoomCard.openedUrl === "https://work.zoom.us/j/123?pwd=example" && zoomCard.joinFailed,
                                  "Join must use the exact URL and show launch failure")) return false
                  if (!test.click(test.button(zoomCard.contentItem, "Copy link")) || !test.check(zoomCard.linkCopied, "Copy link recovery")) return false
                  return test.click(test.named(zoomCard.contentItem,"calendarInvitationToggle"))
              } },
            { what: "the invitation shows the passcode", until: () => zoomCard.invitationExpanded && test.find(zoomCard.contentItem, i => i.visible && i.text?.includes("Passcode: 123")),
              then: () => console.info("PASS: calendar product journey (demo SQLite, navigation, guests, create, edit and Zoom details)") },
            { what: "the Zoom card closes", then: () => zoomCard.close() },
            { what: "the Zoom card is closed", until: () => !zoomCard.visible },
        ]
    }
}
