import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The account's icon picker (AccountIconPicker README): the
// trigger names the choice (letter, icon, or photo); the popover opens with the focus in the
// search field and the first letter, photo actions, then the suggestions; a query filters; Down
// makes a cell active and Enter picks it; Esc clears the query first, then closes; a click picks;
// with no match, one sentence says so; the popover keeps one height in every state. Each kind
// (letter, icon, photo) shows in the rail; a fetch shows its spinner and does not send twice;
// Remove takes the Photo and Remove cells away; Choose image hands the file on; with Gravatar
// off there is no Fetch cell.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 760
    height: 500

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function key(k) {
        events.keyClick(k, Qt.NoModifier, -1)
    }
    function find(item, match) {
        if (!item) return null
        if (match(item)) return item
        for (const child of item.children ?? []) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }
    function named(item, name) {
        return find(item, i => i.objectName === name)
    }
    function entry(name) {
        return picker.entries.findIndex(e => e.name === name)
    }
    function clickEntry(name) {
        events.mouseClick(picker.cells.itemAt(entry(name)), 16, 16, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function openPicker() {
        events.mouseClick(picker.trigger, 20, 10, Qt.LeftButton, Qt.NoModifier, -1)
    }
    // The mark the rail shows for the Work account: "photo", "icon" or "letter".
    function railMark() {
        const work = find(rail, i => i.text === "Work" && i.tone !== undefined)
        if (named(work, "accountAvatar")?.visible) return "photo"
        if (named(work, "accountIcon")?.visible) return "icon"
        if (named(work, "accountLetter")?.visible) return "letter"
        return "none"
    }
    TestEvent { id: events }

    readonly property string photo: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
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
    property var files: []
    readonly property url image: Qt.resolvedUrl("../../../ui/tests/fixtures/wide-image.png")

    // The rail gets the fields the account JSON sends (`avatar` only while the photo is chosen).
    AppRail {
        id: rail
        anchors { left: parent.left; top: parent.top; bottom: parent.bottom }
        accounts: [
            { name: "Work", tone: 2, iconPath: picker.iconPath, letter: "W", avatar: picker.avatar.toString() },
            { name: "Home", tone: 3, iconPath: "", letter: "H", avatar: "" }
        ]
        scopeIndex: 0
    }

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
        // As AccountPage does: the fetch runs until MailService answers.
        onPhotoFetchRequested: {
            test.photoFetches += 1
            picker.avatarFetching = true
        }
        onPhotoRemoved: {
            test.photoRemovals += 1
            picker.avatar = ""
            picker.savedAvatar = ""
        }
        onPhotoFileChosen: file => test.files.push(file)
    }

    property real openHeight: 0

    StepDriver {
        id: driver
        timeout: 6000
        steps: [
            { what: "the trigger names the choice", until: () => true,
              then: () => {
                  check(picker.trigger.Accessible.name === "Icon: House", "got " + picker.trigger.Accessible.name)
                  check(test.railMark() === "icon", "the rail shows the icon, got " + test.railMark())
                  test.openPicker()
              } },
            { what: "it opens with the focus in the field", until: () => picker.popover.opened && picker.field.input.activeFocus,
              then: () => {
                  test.openHeight = picker.popover.height
                  // First letter, Choose image, Fetch photo, then 2 suggested icons = 5 entries.
                  check(picker.entries.length === 5 && picker.entries[0].name === "", "letter, photo actions, then suggestions; got " + picker.entries.length)
                  check(test.entry(":photo") === -1 && test.entry(":remove") === -1, "no Photo or Remove cell without a saved photo")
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
            { what: "Enter picks an icon and closes", until: () => !picker.popover.visible,
              then: () => {
                  check(test.picked.length === 1 && test.picked[0] === "briefcase", "picked " + test.picked)
                  check(picker.trigger.activeFocus, "the focus is back on the trigger")
                  check(test.railMark() === "icon", "the rail shows the icon")
                  test.openPicker()
              } },
            { what: "a click on Fetch starts one fetch", until: () => picker.popover.opened,
              then: () => test.clickEntry(":fetch") },
            { what: "the Fetch cell shows a spinner", until: () => picker.avatarFetching,
              then: () => {
                  check(test.photoFetches === 1, "one fetch, got " + test.photoFetches)
                  check(picker.popover.opened, "the popover stays open while it fetches")
                  const cell = picker.cells.itemAt(test.entry(":fetch"))
                  check(test.named(cell, "fetchSpinner")?.visible === true, "the spinner shows in the Fetch cell")
                  check(cell.modelData.label === "Fetching photo…", "the cell says it fetches, got " + cell.modelData.label)
                  picker.active = test.entry(":fetch")
                  test.key(Qt.Key_Return)
              } },
            { what: "a second Enter does not send twice", until: () => true,
              then: () => {
                  check(test.photoFetches === 1, "still one fetch, got " + test.photoFetches)
                  // MailService answers with a photo.
                  picker.avatarFetching = false
                  picker.savedAvatar = test.photo
                  picker.avatar = test.photo
              } },
            { what: "the fetched photo is the mark", until: () => test.entry(":photo") === 1,
              then: () => {
                  check(test.named(picker.cells.itemAt(test.entry(":fetch")), "fetchSpinner")?.visible === false, "the spinner is gone")
                  check(picker.trigger.Accessible.name === "Icon: Photo", "the trigger says Photo, got " + picker.trigger.Accessible.name)
                  check(test.railMark() === "photo", "the rail shows the photo, got " + test.railMark())
                  test.key(Qt.Key_Escape)
              } },
            { what: "Esc closes", until: () => !picker.popover.visible,
              then: () => test.openPicker() },
            { what: "it opens with the saved photo", until: () => picker.popover.opened,
              then: () => test.clickEntry("") },
            { what: "a click on the letter keeps the saved photo", until: () => !picker.popover.visible,
              then: () => {
                  check(test.picked.length === 2 && test.picked[1] === "", "the first letter is an empty name")
                  check(picker.trigger.Accessible.name === "Icon: First letter", "the trigger says First letter")
                  check(picker.hasSavedPhoto, "the saved photo is kept for switching back")
                  check(test.railMark() === "letter", "the rail shows the letter, got " + test.railMark())
                  test.openPicker()
              } },
            { what: "it opens with Photo beside the letter", until: () => picker.popover.opened,
              then: () => {
                  check(test.entry(":photo") === 1, "the Photo cell sits beside First letter")
                  test.clickEntry(":photo")
              } },
            { what: "a click on Photo makes it the mark", until: () => !picker.popover.visible,
              then: () => {
                  check(test.photoPicks === 1, "photoChosen fired")
                  check(picker.trigger.Accessible.name === "Icon: Photo", "the trigger says Photo")
                  check(test.railMark() === "photo", "the rail shows the photo")
                  test.openPicker()
              } },
            { what: "Remove photo", until: () => picker.popover.opened,
              then: () => test.clickEntry(":remove") },
            { what: "Remove closes and the letter shows", until: () => !picker.popover.visible,
              then: () => {
                  check(test.photoRemovals === 1, "photoRemoved fired")
                  check(test.railMark() === "letter", "the rail shows the letter, got " + test.railMark())
                  test.openPicker()
              } },
            { what: "the Photo and Remove cells are gone", until: () => picker.popover.opened,
              then: () => {
                  check(test.entry(":photo") === -1 && test.entry(":remove") === -1, "no Photo or Remove cell")
                  test.clickEntry(":choose")
              } },
            { what: "Choose image opens the file dialog", until: () => !picker.popover.visible && picker.fileDialog.visible,
              then: () => {
                  // Qt's own dialog takes its selection from its file view: the test sends the
                  // answer the picker handles.
                  picker.fileDialog.selectedFile = test.image
                  picker.fileDialog.accepted()
                  picker.fileDialog.close()
              } },
            { what: "the chosen file is handed on", until: () => test.files.length === 1,
              then: () => {
                  check(test.files[0] === test.image.toString(), "got " + test.files[0])
                  picker.gravatar = false
              } },
            { what: "the dialog is gone", until: () => !picker.fileDialog.visible,
              then: () => test.openPicker() },
            { what: "with Gravatar off there is no Fetch cell", until: () => picker.popover.opened,
              then: () => {
                  check(test.entry(":fetch") === -1, "no Fetch cell")
                  check(test.entry(":choose") === 1, "Choose image stays")
                  picker.popover.close()
              } },
        ]
    }
}
