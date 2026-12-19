import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The account's icon picker (AccountIconPicker README): the
// trigger names the choice (letter, icon, or photo); the popover opens with the focus in the
// search field and the first letter, photo actions, then the suggestions; a query filters; Down
// makes a cell active and Enter picks it; Esc clears the query first, then closes; a click picks;
// with no match, one sentence says so; the popover keeps one height in every state.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 700
    height: 500

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function key(k) {
        events.keyClick(k, Qt.NoModifier, -1)
    }
    TestEvent { id: events }

    readonly property var library: [
        { name: "house", label: "House", path: "M3 10l9-7 9 7v11H3z" },
        { name: "briefcase", label: "Briefcase", path: "M3 7h18v13H3z" },
        { name: "book", label: "Book", path: "M4 4h16v16H4z" },
        { name: "book-open", label: "Book open", path: "M2 4h20v16H2z" }
    ]
    property var picked: []
    property int photoPicks: 0
    property int photoFetches: 0
    property int photoRemovals: 0

    AccountIconPicker {
        id: picker
        x: 400
        y: 40
        tone: 2
        icon: "house"
        iconPath: test.library[0].path
        iconLabel: "House"
        letter: "W"
        accountName: "Work"
        search: query => query.trim() === "" ? test.library.slice(0, 2) : test.library.filter(e => e.name.includes(query.trim()))
        onChosen: name => {
            test.picked.push(name)
            picker.avatar = ""
            picker.icon = name
            const found = test.library.find(e => e.name === name)
            picker.iconPath = found ? found.path : ""
            picker.iconLabel = found ? found.label : ""
        }
        onPhotoChosen: {
            test.photoPicks += 1
            picker.avatar = picker.savedAvatar
        }
        onPhotoFetchRequested: test.photoFetches += 1
        onPhotoRemoved: {
            test.photoRemovals += 1
            picker.avatar = ""
            picker.savedAvatar = ""
        }
    }

    property real openHeight: 0

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "the trigger names the choice", until: () => true,
              then: () => {
                  check(picker.trigger.Accessible.name === "Icon: House", "got " + picker.trigger.Accessible.name)
                  events.mouseClick(picker.trigger, 20, 10, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "it opens with the focus in the field", until: () => picker.popover.opened && picker.field.input.activeFocus,
              then: () => {
                  test.openHeight = picker.popover.height
                  // First letter, Choose image, Fetch photo, then 2 suggested icons = 5 entries.
                  check(picker.entries.length === 5 && picker.entries[0].name === "", "letter, photo actions, then suggestions; got " + picker.entries.length)
                  check(picker.active === -1, "no cell is active before a key")
                  picker.field.text = "book"
              } },
            { what: "a query filters", until: () => picker.entries.length === 2,
              then: () => {
                  check(picker.entries[0].name === "book", "the results, best first, no letter cell")
                  check(picker.active === 0, "the first result is active")
                  check(picker.popover.height === test.openHeight, "one height: " + picker.popover.height + " vs " + test.openHeight)
                  test.key(Qt.Key_Right)
                  check(picker.active === 1 && picker.field.input.activeFocus, "Right moves the active cell; the field keeps the focus")
                  test.key(Qt.Key_Escape)
              } },
            { what: "Esc clears the query first", until: () => picker.field.text === "",
              then: () => {
                  check(picker.popover.opened, "the popover stays open")
                  picker.field.text = "zzz"
              } },
            { what: "no match", until: () => picker.entries.length === 0,
              then: () => {
                  check(picker.popover.height === test.openHeight, "one height with no match")
                  test.key(Qt.Key_Escape)
                  test.key(Qt.Key_Down)
              } },
            { what: "Down makes the chosen cell active", until: () => picker.active === 3,
              then: () => {
                  test.key(Qt.Key_Right)
                  test.key(Qt.Key_Return)
              } },
            { what: "Enter picks and closes", until: () => !picker.popover.visible,
              then: () => {
                  check(test.picked.length === 1 && test.picked[0] === "briefcase", "picked " + test.picked)
                  check(picker.trigger.activeFocus, "the focus is back on the trigger")
                  // Simulate a saved photo so the Photo and Remove cells appear.
                  picker.savedAvatar = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
                  events.mouseClick(picker.trigger, 20, 10, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "it opens again with saved photo", until: () => picker.popover.opened,
              then: () => {
                  check(picker.entries[1].name === ":photo", "saved photo cell sits beside First letter")
                  const photoCell = picker.cells.itemAt(1)
                  events.mouseClick(photoCell, 16, 16, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "clicking the photo cell activates Photo", until: () => !picker.popover.visible,
              then: () => {
                  check(test.photoPicks === 1, "photoChosen fired")
                  check(picker.trigger.Accessible.name === "Icon: Photo", "trigger says Photo, got " + picker.trigger.Accessible.name)
                  events.mouseClick(picker.trigger, 20, 10, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "reopen and click First letter", until: () => picker.popover.opened,
              then: () => {
                  const first = picker.cells.itemAt(0)
                  events.mouseClick(first, 16, 16, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "a click on the letter picks none and keeps saved photo", until: () => !picker.popover.visible,
              then: () => {
                  check(test.picked.length === 2 && test.picked[1] === "", "the first letter is an empty name")
                  check(picker.trigger.Accessible.name === "Icon: First letter", "trigger says First letter")
                  check(picker.hasSavedPhoto, "saved photo is kept for switching back")
              } },
        ]
    }
}
