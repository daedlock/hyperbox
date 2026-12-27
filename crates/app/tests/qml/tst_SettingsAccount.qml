import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Run by crates/app/tests/qml.rs. The real window in the demo, with real clicks
// and keys: Density and Motion apply at once; a click on an account opens its page; an empty name
// is refused and Esc puts the name back; a new name and a color in use (a swap) are saved by the
// engine; "Show in Unified Inbox" is saved and turns New mail off; the sync window is saved for
// every account, and a note says when it applies; "Load remote images" reaches the reader.
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    // The first visible control under `item` for which `match` is true.
    function findBy(item, match) {
        for (const c of item.children) {
            if (c.visible && match(c)) return c
            const found = findBy(c, match)
            if (found) return found
        }
        return null
    }
    // The first visible control under `item` whose text (or accessible name) is `text`.
    function find(item, text) {
        return findBy(item, c => c.clicked !== undefined && (c.text === text || c.Accessible.name === text))
    }
    function click(item) {
        check(item !== null, "a control to click")
        if (item) Scroll.reveal(item)
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function key(k, modifiers) {
        events.keyClick(k, modifiers ?? Qt.NoModifier, -1)
    }
    function type(text) {
        for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1)
    }
    function accounts() {
        return JSON.parse(MailService.accountsJson)
    }
    function account(id) {
        return accounts().find(a => a.id === id)
    }
    TestEvent { id: events }

    Main { id: main }

    readonly property var shell: main.contentItem.children[0].children.find(c => c.item && c.item.compose)?.item ?? null
    readonly property var settings: main.contentItem.children[0].children.find(c => c.item && c.item.removeDialog)?.item ?? null
    readonly property var pages: settings ? settings.pages : null
    readonly property var page: pages ? pages.accountPage : null
    property var first: null
    property var second: null

    StepDriver {
        id: driver
        windows: [main]
        timeout: 3000
        steps: [
            { what: "the inbox loads", until: () => test.shell !== null && main.visible && test.accounts().length > 1,
              then: () => {
                  test.first = test.accounts()[0]
                  test.second = test.accounts()[1]
                  test.click(test.find(main.contentItem, "Settings"))
              } },
            { what: "Settings opens", until: () => test.settings !== null && test.settings.visible,
              then: () => test.click(test.find(test.settings.nav, "Appearance")) },
            { what: "Appearance shows", until: () => test.pages.densityControl.visible && !test.pages.stack.busy,
              then: () => {
                  check(test.pages.densityControl.value === "compact", "Compact is the default density")
                  check(test.pages.motionControl.value === "system", "System is the default motion")
                  test.click(test.find(test.pages.densityControl, "Comfortable"))
                  test.click(test.find(test.pages.motionControl, "Reduced"))
              } },
            { what: "Comfortable reaches the list", until: () => test.shell.listPane.density === "comfortable",
              then: () => {
                  check(Theme.motionScale === 0, "Reduced motion applies at once, got " + Theme.motionScale)
                  test.click(test.find(test.settings.nav, "Accounts"))
              } },
            { what: "Accounts lists the accounts", until: () => test.pages.accountList.visible,
              then: () => {
                  const row = test.findBy(test.pages.accountList, c => c.objectName === "accountRow" && c.title === test.first.name)
                  // The row's name, away from its controls.
                  check(row !== null, "a row for " + test.first.name)
                  events.mouseClick(row, 120, row.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "a click on the card opens its page", until: () => test.page?.visible && !test.pages.stack.busy,
              then: () => {
                  check(test.page.nameField.text === test.first.name, "the page shows " + test.first.name)
                  check(!test.pages.accountList.visible, "the list is hidden")
                  test.click(test.page.nameField.input)
                  test.key(Qt.Key_A, Qt.ControlModifier)
                  test.key(Qt.Key_Backspace)
                  test.key(Qt.Key_Return)
              } },
            { what: "Enter on an empty name says so", until: () => test.page.nameField.error === "Enter a name.",
              then: () => {
                  check(test.page.nameField.input.activeFocus, "the focus stays in the field")
                  test.key(Qt.Key_Escape)
              } },
            { what: "Esc puts the saved name back", until: () => test.page.nameField.text === test.first.name,
              then: () => {
                  check(test.page.nameField.error === "", "no error after Esc")
                  check(test.settings.visible, "Esc in the field does not close Settings")
                  test.key(Qt.Key_A, Qt.ControlModifier)
                  test.type("Work")
                  test.key(Qt.Key_Return)
              } },
            { what: "Enter saves the new name", until: () => test.account(test.first.id).name === "Work",
              then: () => {
                  check(test.page.nameField.input.activeFocus, "the focus stays after a save")
                  const swatch = test.findBy(test.page.swatches, c => c.tone === test.second.tone && c.clicked !== undefined)
                  check(swatch && swatch.Accessible.name.indexOf(test.second.name) > 0,
                        "the mark in use names its account, got " + (swatch && swatch.Accessible.name))
                  test.click(swatch)
              } },
            { what: "a color in use swaps", until: () => test.account(test.first.id).tone === test.second.tone,
              then: () => {
                  check(test.account(test.second.id).tone === test.first.tone, "the other account takes the old color")
                  check(test.page.swatches.value === test.second.tone, "the page shows the new color")
                  const unified = test.findBy(test.page, c => c.objectName === "accountUnifiedSwitch")
                  check(unified && unified.checked, "the account is in Unified Inbox by default")
                  test.click(unified)
              } },
            { what: "the switch takes the account out of Unified Inbox", until: () => test.account(test.first.id).unified === false,
              then: () => {
                  const notify = test.findBy(test.page, c => c.objectName === "accountNotifications")
                  check(notify && notify.description === "Off · the account is not in Unified Inbox",
                        "New mail says it is off, got " + (notify && notify.description))
                  test.click(test.findBy(test.page, c => c.objectName === "accountUnifiedSwitch"))
              } },
            { what: "a second click puts it back", until: () => test.account(test.first.id).unified === true,
              then: () => test.click(test.findBy(test.page, c => c.clicked !== undefined && c.title === undefined && c.text === "Accounts")) },
            { what: "Back returns to the list", until: () => test.pages.accountList.visible && !test.page.visible,
              then: () => {
                  check(test.pages.windowControl.value === "14", "14 days is the default window")
                  test.click(test.pages.windowControl.trigger)
              } },
            { what: "the sync window list opens", until: () => test.pages.windowControl.list.opened,
              then: () => test.click(test.find(test.pages.windowControl.list.contentItem, "90 days")) },
            { what: "the window is saved for every account", until: () => test.accounts().every(a => a.syncWindow === "90") && !test.pages.windowControl.list.visible,
              then: () => {
                  check(test.pages.windowControl.value === "90", "the Select shows 90 days")
                  const note = test.findBy(test.pages.accountList.parent.parent.parent, c => c.note !== undefined && c.note !== "")
                  check(note && note.note === "Hyperbox uses 90 days from its next start. You do not need to do anything.", "a note says when it applies: " + (note && note.note))
                  check(test.shell.blockRemoteImages, "remote images are blocked by default")
                  test.pages.openSection("Privacy")
              } },
            { what: "Privacy shows", until: () => test.pages.remoteImages.visible && !test.pages.stack.busy,
              then: () => test.click(test.pages.remoteImages) },
            { what: "Load remote images on reaches the reader", until: () => !test.shell.blockRemoteImages,
              then: () => {
                  check(test.pages.remoteImages.checked, "the switch is on")
                  // Back to the defaults, for the next test in the same settings folder.
                  test.click(test.pages.remoteImages)
                  test.settings.appearance.density = "compact"
                  test.settings.appearance.motion = "system"
              } },
            { what: "the defaults are back", until: () => test.shell.blockRemoteImages && test.shell.listPane.density === "compact",
              then: () => {} },
        ]
    }
}
