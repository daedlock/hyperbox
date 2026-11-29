import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// HB-165: guest entry in quick create and the editor, through real keys and clicks on the
// shared CalendarGuestInput.
Item {
    id: test
    readonly property bool busy: driver.busy
    property var created: []
    readonly property date day: new Date(2026, 10, 17, 12)
    TestEvent { id: input }
    QtObject {
        id: fakeModel
        property var updates: []
        function newEventId() { return "22222222222222222222222222222222" }
        function updateEvent(json, id) { updates = updates.concat([JSON.parse(json)]) }
        signal eventCreated(string id, string error, bool uncertain)
        signal writeConsentChanged(string id, bool waiting)
    }
    // A pasted list comes from the real clipboard.
    TextEdit { id: source; visible: false }
    Item { id: eventAnchor; x: 10; y: 10; width: 2; height: 2 }
    CalendarQuickCreate {
        id: create
        anchorItem: eventAnchor
        day: test.day; firstMinute: 600; lastMinute: 660; calendarKey: ""
        choices: [{value: "c:1", label: "Work", hint: "", account: 1, address: "me@example.com"}]
        formatClock: minute => Qt.formatTime(new Date(2026, 10, 17, 0, minute), "h:mm AP")
        onSaveRequested: (cal, title, start, end, id, guests) => test.created = test.created.concat([JSON.parse(guests)])
    }
    CalendarEventEditor { id: edit; model: fakeModel; ownAddress: "me@example.com" }
    readonly property var q: create
    readonly property var e: edit
    // Another window takes the focus, as Alt+Tab does.
    Window { id: other; width: 100; height: 100 }

    function find(item, match) {
        if (!item) return null
        if (match(item)) return item
        for (const child of item.children) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }
    function named(card, name) { return find(card.contentItem, i => i.objectName === name) }
    function guests(card) { return named(card, card === create ? "calendarDraftGuests" : "editGuestAddress") }
    function field(card) { return named(card, "guestInput") }
    function names(card) { return guests(card).guests.map(g => g.name).join("|") }
    function emails(card) { return guests(card).emails.join("|") }
    function chip(card, name) { return find(card.contentItem, i => i.removeAlwaysVisible !== undefined && i.name === name) }
    // Types one key at a time and checks that no key makes a chip or shows an error.
    function typeQuietly(card, text) {
        const count = guests(card).guests.length
        for (const c of text) {
            input.keyClickChar(c, Qt.NoModifier, -1)
            if (guests(card).guests.length !== count || guests(card).error !== "")
                return check(false, "typing " + JSON.stringify(text) + ", the key " + c + " committed: " + field(card).text + " / " + guests(card).error)
        }
        return true
    }
    function clearField(card) { field(card).selectAll(); key(Qt.Key_Delete) }
    function removeButton(card, name) {
        return find(card.contentItem, i => i.visible && i.clicked !== undefined && i.text === "Remove " + name)
    }
    function type(text) { for (const c of text) input.keyClickChar(c, Qt.NoModifier, -1) }
    function key(code, modifiers = Qt.NoModifier) { input.keyClick(code, modifiers, -1) }
    // A step runs once: a control that is not on screen fails the test.
    function click(item) {
        if (!item?.visible) return check(false, "the control to click is on screen")
        input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        return true
    }
    function check(ok, text) {
        if (!ok) driver.fail(text)
        return ok
    }
    function paste(text) {
        source.text = text
        source.selectAll()
        source.copy()
        key(Qt.Key_V, Qt.ControlModifier)
    }

    Component.onCompleted: create.begin("c:1", "11111111111111111111111111111111")
    StepDriver {
        id: driver
        interval: 60
        timeout: 3600
        windows: [other]
        steps: [
            { what: "keyboard only: the add button, then Enter, Tab, comma and semicolon", until: () => q.opened,
              then: () => {
                  type("Sync")
                  const save = named(q, "calendarDraftSave")
                  if (!check(save.text === "Save", "no guests: Save")) return false
                  const add = named(q, "addGuest")
                  if (!check(add.visible && add.text === "Add guests", "empty row shows Add guests")) return false
                  add.forceActiveFocus(Qt.TabFocusReason)
                  key(Qt.Key_Space)
                  const f = field(q)
                  if (!check(f.visible && f.activeFocus, "Space on Add guests opens a focused input")) return false
                  type("a@example.com"); key(Qt.Key_Return)
                  type("b@example.com"); key(Qt.Key_Tab)
                  type("c@example.com,")
                  type("d@example.com;")
                  if (!check(emails(q) === "a@example.com|b@example.com|c@example.com|d@example.com",
                             "Enter, Tab, comma and semicolon each make a chip: " + emails(q))) return false
                  if (!check(f.activeFocus && f.text === "", "focus stays in the empty input")) return false
                  key(Qt.Key_Return)
                  if (!check(f.activeFocus && !q.saving && q.title === "Sync", "Enter on an empty input neither saves nor moves")) return false
                  return check(save.text === "Save & invite", "guests: Save & invite")
              } },
            { what: "a pasted list, with names and one address per line",
              then: () => {
                  paste("x@example.com, B <b2@example.com>; y@example.com\nz@example.com\n\"Haddad, Lina\" <lina@example.com>")
                  if (!check(emails(q) === "a@example.com|b@example.com|c@example.com|d@example.com|x@example.com|b2@example.com|y@example.com|z@example.com|lina@example.com",
                             "a paste makes one chip each: " + emails(q))) return false
                  if (!check(names(q).split("|")[5] === "B" && names(q).split("|")[8] === "Haddad, Lina", "Name <address> shows the name: " + names(q))) return false
                  return check(field(q).text === "" && field(q).activeFocus, "the input is empty after a paste")
              } },
            { what: "duplicates and your own address are not added twice, with a note",
              then: () => {
                  const row = guests(q)
                  type("A@EXAMPLE.COM"); key(Qt.Key_Return)
                  if (!check(row.guests.length === 9 && row.note === "a@example.com is already a guest.", "duplicate note: " + row.note)) return false
                  if (!check(!!find(q.contentItem, i => i.visible && i.text === row.note && i.wrapMode !== undefined), "the note is on screen")) return false
                  type("Me@Example.com"); key(Qt.Key_Return)
                  return check(row.guests.length === 9 && row.note === "Me@Example.com is the organizer of this event.", "own address note: " + row.note)
              } },
            { what: "an invalid address stays in the input; the chips stay",
              then: () => {
                  const row = guests(q)
                  type("e@example.com, bad@"); key(Qt.Key_Return)
                  if (!check(row.guests.length === 10 && field(q).text === "bad@" && row.error === "“bad@” isn’t a valid email address.",
                             "invalid stays: " + field(q).text + " / " + row.error)) return false
                  if (!check(!!find(q.contentItem, i => i.visible && i.text === row.error), "the error is on screen")) return false
                  type("example.com"); key(Qt.Key_Return)
                  return check(row.guests.length === 11 && row.error === "" && field(q).text === "", "a corrected address becomes a chip")
              } },
            { what: "remove with x (focus stays) and with Backspace (select, then remove)",
              then: () => {
                  const f = field(q)
                  if (!click(removeButton(q, "b@example.com"))) return check(false, "chip has a remove button")
                  if (!check(!emails(q).includes("|b@example.com|") && f.activeFocus, "x removes the chip and focus stays")) return false
                  key(Qt.Key_Backspace)
                  if (!check(guests(q).guests.length === 10 && guests(q).selected === 9, "first Backspace selects the last chip")) return false
                  key(Qt.Key_Backspace)
                  return check(guests(q).guests.length === 9 && !emails(q).includes("bad@example.com") && f.activeFocus,
                               "second Backspace removes it: " + emails(q))
              } },
            { what: "typed text on Save: an invalid one blocks Save, a valid one is sent",
              then: () => {
                  type("nope")
                  if (!click(named(q, "calendarDraftSave"))) return false
                  if (!check(!q.saving && test.created.length === 0 && field(q).text === "nope" && guests(q).error !== "", "an invalid typed address blocks Save")) return false
                  field(q).selectAll(); type("late@example.com")
                  if (!check(named(q, "calendarDraftSave").text === "Save & invite", "typed text counts as a guest")) return false
                  if (!click(named(q, "calendarDraftSave"))) return false
                  const sent = test.created[0] || []
                  return check(sent.length === 10 && sent[9] === "late@example.com" && sent.includes("lina@example.com"), "Save sends every guest: " + sent)
              } },
            // Mouse only: Add guests, type, click away; then "+" for the next one.
            { what: "close the quick create", then: () => q.close() },
            { what: "a new quick create", until: () => !q.visible,
              then: () => q.begin("c:1", "33333333333333333333333333333333") },
            { what: "mouse only", until: () => q.opened,
              then: () => {
                  type("Lunch")
                  if (!click(named(q, "addGuest"))) return false
                  type("one@example.com")
                  if (!click(named(q, "calendarDraftTitle"))) return false
                  if (!check(emails(q) === "one@example.com" && named(q, "addGuest").visible, "a blur makes the chip and shows +")) return false
                  if (!click(named(q, "addGuest"))) return false
                  type("two@example.com")
                  if (!click(named(q, "calendarDraftSave"))) return false
                  const sent = test.created[1] || []
                  return check(sent.join("|") === "one@example.com|two@example.com", "mouse-only guests: " + sent)
              } },
            // The editor: existing guests are chips.
            { what: "close the quick create", then: () => q.close() },
            { what: "the editor opens", until: () => !q.visible,
              then: () => {
                  e.begin({key: "e:1", title: "Review", etag: "\"v1\"", calendar: "Work", account: "Work", tone: 1, recurringInstance: false,
                      allDay: false, startMs: test.day.getTime(), endMs: test.day.getTime() + 3600000,
                      guests: [{email: "host@example.com", name: "Host", status: "organizer"}, {email: "", name: "Room 4", status: "unanswered"},
                               {email: "kept@example.com", name: "Kept", status: "accepted"}]}, eventAnchor)
              } },
            { what: "existing guests are chips", until: () => e.opened,
              then: () => {
                  if (!check(names(e) === "Host|Room 4|Kept", "existing guests are chips: " + names(e))) return false
                  if (!check(!removeButton(e, "Host") && !removeButton(e, "Room 4") && !!removeButton(e, "Kept"),
                             "the organizer and a name-only guest cannot be removed")) return false
                  if (!check(named(e, "saveEditedEvent").text === "Save & send updates", "guests: Save & send updates")) return false
                  // Remove a guest, add it again, add three more.
                  if (!click(removeButton(e, "Kept"))) return false
                  if (!click(named(e, "addGuest"))) return false
                  type("KEPT@example.com, n1@example.com"); key(Qt.Key_Return)
                  type("n2@example.com"); key(Qt.Key_Tab)
                  type("n3@example.com")
                  type("host@example.com");
                  return true
              } },
            { what: "edit sends the whole list",
              then: () => {
                  const row = guests(e)
                  key(Qt.Key_Return)
                  if (!check(row.error !== "" && field(e).text === "n3@example.comhost@example.com", "two addresses typed together are invalid")) return false
                  field(e).selectAll(); type("n3@example.com"); key(Qt.Key_Return)
                  type("host@example.com"); key(Qt.Key_Return)
                  if (!check(row.note === "host@example.com is the organizer of this event.", "the organizer is not added: " + row.note)) return false
                  if (!click(named(e, "saveEditedEvent"))) return false
                  const sent = fakeModel.updates[0]
                  return check(sent && sent.guests.join("|") === "host@example.com|KEPT@example.com|n1@example.com|n2@example.com|n3@example.com"
                               && sent.removedGuests.length === 0, "edit sends the whole list: " + JSON.stringify(sent))
              } },
            { what: "remove a guest and save: the server is told",
              then: () => {
                  e.saving = false
                  if (!click(removeButton(e, "n1@example.com"))) return false
                  if (!click(named(e, "saveEditedEvent"))) return false
                  return check(fakeModel.updates[1]?.guests.indexOf("n1@example.com") === -1, "removed guest is not sent")
              } },
            // HB-165 review: typing near separators, leftovers and focus.
            { what: "close the editor", then: () => e.close() },
            { what: "a new quick create", until: () => !e.visible,
              then: () => q.begin("c:1", "44444444444444444444444444444444") },
            { what: "typing near separators", until: () => q.opened,
              then: () => {
                  type("Plan")
                  if (!click(named(q, "addGuest"))) return false
                  const row = guests(q), f = field(q)
                  if (!check(f.background.children[0].visible, "the focused input shows its focus ring")) return false
                  // A comma typed inside quotes is part of the name.
                  if (!typeQuietly(q, "\"Haddad, Lina\" <lina@example.com>")) return false
                  key(Qt.Key_Return)
                  if (!check(JSON.stringify(row.guests) === JSON.stringify([{email: "lina@example.com", name: "Haddad, Lina", organizer: false}]),
                             "a typed quoted name: " + JSON.stringify(row.guests))) return false
                  // Typing into leftover text that holds ", " makes no chip before Enter.
                  paste("lina2@, sam@")
                  if (!check(f.text === "lina2@, sam@" && row.error.startsWith("Some addresses"), "invalid paste stays: " + f.text)) return false
                  f.cursorPosition = 6
                  if (!typeQuietly(q, "example.com")) return false
                  key(Qt.Key_Return)
                  if (!check(row.emails.join("|") === "lina@example.com|lina2@example.com" && f.text === "sam@",
                             "a corrected leftover: " + row.emails + " / " + f.text)) return false
                  clearField(q)
                  // A separator after an invalid address keeps the next one apart.
                  type("x@, y@example.com"); key(Qt.Key_Return)
                  if (!check(row.emails.join("|") === "lina@example.com|lina2@example.com|y@example.com" && f.text === "x@",
                             "x@, y@: " + row.emails + " / " + f.text)) return false
                  clearField(q)
                  // A comma typed in the middle splits two addresses.
                  type("a3@example.comb3@example.com")
                  f.cursorPosition = 14
                  type(","); key(Qt.Key_Return)
                  if (!check(row.emails.slice(3).join("|") === "a3@example.com|b3@example.com" && f.text === "",
                             "a comma in the middle: " + row.emails + " / " + f.text)) return false
                  // A comma before the end goes in at the cursor, even after a valid address.
                  type("x7@example.com")
                  f.cursorPosition = 0
                  if (!typeQuietly(q, ",")) return false
                  f.cursorPosition = 0
                  if (!typeQuietly(q, "y7@example.com")) return false
                  key(Qt.Key_Return)
                  if (!check(row.emails.slice(5).join("|") === "y7@example.com|x7@example.com" && f.text === "",
                             "a comma at the cursor: " + row.emails + " / " + f.text)) return false
                  // A quoted name with a typo keeps its comma when it is corrected.
                  paste("\"Doe, Jane\" <jane@example>, ok@example.com")
                  if (!check(f.text === "\"Doe, Jane\" <jane@example>", "the leftover keeps its quotes: " + f.text)) return false
                  f.cursorPosition = f.text.length - 1
                  if (!typeQuietly(q, ".com")) return false
                  key(Qt.Key_Return)
                  const jane = row.guests.find(g => g.email === "jane@example.com")
                  if (!check(jane?.name === "Doe, Jane" && f.text === "", "a corrected quoted name: " + JSON.stringify(row.guests) + " / " + f.text)) return false
                  // The same address twice gets one note.
                  paste("ME@example.com, me@example.com")
                  if (!check(row.note === "ME@example.com is the organizer of this event.", "one note per address: " + row.note)) return false
                  // A selected event chip keeps its width.
                  const last = chip(q, "Doe, Jane"), width = last.width
                  key(Qt.Key_Backspace)
                  if (!check(row.selected === row.guests.length - 1 && last.selected && last.width === width,
                             "a selected chip keeps its width: " + width + " -> " + last.width)) return false
                  // The + of a row with guests stays muted on hover.
                  key(Qt.Key_Escape)
                  const add = named(q, "addGuest")
                  if (!check(add.visible, "Escape shows +")) return false
                  input.mouseMove(add, add.width / 2, add.height / 2, -1, Qt.NoButton, Qt.NoModifier)
                  return true
              } },
            { what: "the + stays muted on hover",
              until: () => {
                  const add = named(q, "addGuest")
                  // Hover comes with a move inside the button.
                  input.mouseMove(add, add.width / 2, add.height / 2 + 1, -1, Qt.NoButton, Qt.NoModifier)
                  return add.hovered
              },
              then: () => {
                  const add = named(q, "addGuest"), plus = find(add, i => i.name === "plus")
                  if (!check(plus?.visible && Qt.colorEqual(plus.color, Theme.fgMuted), "the + icon stays muted on hover")) return false
                  // Half-typed text stays when the window loses the focus.
                  if (!click(add)) return false
                  type("lina@exam")
                  other.show()
                  other.requestActivate()
                  return true
              } },
            { what: "a window switch commits nothing", until: () => other.active,
              then: () => {
                  const row = guests(q), f = field(q)
                  if (!check(f.text === "lina@exam" && row.error === "" && row.guests.length === 9,
                             "a window switch commits nothing: " + f.text + " / " + row.error)) return false
                  other.hide()
                  f.Window.window.requestActivate()
                  return true
              } },
            { what: "Tab leaves an invalid address", until: () => field(q).Window.active,
              then: () => {
                  const f = field(q)
                  f.forceActiveFocus(Qt.OtherFocusReason)
                  clearField(q)
                  // Tab after an invalid address moves on; the address and the error stay.
                  type("bad@"); key(Qt.Key_Tab)
                  return check(!f.activeFocus && f.text === "bad@" && guests(q).error === "“bad@” isn’t a valid email address.",
                               "Tab leaves an invalid address: focus " + f.activeFocus + " / " + f.text + " / " + guests(q).error)
              } },
            { what: "close the quick create", then: () => q.close() },
            { what: "the quick create is closed", until: () => !q.visible },
        ]
    }
}
