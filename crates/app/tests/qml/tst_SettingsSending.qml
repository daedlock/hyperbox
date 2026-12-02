import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Run by crates/app/tests/qml.rs. The account page's sending groups in the real window, with
// real clicks and keys: "Your name" saves on Enter and Esc puts it back; "Add an address" adds
// an alias with its name, the pencil renames it and the trash removes it; the signature editor
// saves what is typed, and each switch saves at once. The engine keeps each change.
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function findBy(item, match) {
        for (const c of item.children) {
            if (c.visible && match(c)) return c
            const found = findBy(c, match)
            if (found) return found
        }
        return null
    }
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
    function accounts() { return JSON.parse(MailService.accountsJson) }
    function addresses() { return accounts().find(a => a.id === test.first.id).addresses }
    TestEvent { id: events }

    Main { id: main }

    readonly property var shell: main.contentItem.children[0].children.find(c => c.item && c.item.compose)?.item ?? null
    readonly property var settings: main.contentItem.children[0].children.find(c => c.item && c.item.removeDialog)?.item ?? null
    readonly property var pages: settings ? settings.pages : null
    readonly property var page: pages ? pages.accountPage : null
    readonly property var sending: page ? page.sending : null
    property var first: null

    StepDriver {
        id: driver
        windows: [main]
        timeout: 3000
        steps: [
            { what: "the inbox loads", until: () => test.shell !== null && main.visible && test.accounts().length > 0,
              then: () => {
                  test.first = test.accounts()[0]
                  test.click(test.find(main.contentItem, "Settings"))
              } },
            { what: "Settings opens", until: () => test.settings !== null && test.settings.visible,
              then: () => test.click(test.find(test.settings.nav, "Accounts")) },
            { what: "Accounts lists the accounts", until: () => test.pages.accountList.visible,
              then: () => {
                  const row = test.findBy(test.pages.accountList, c => c.objectName === "accountRow" && c.title === test.first.name)
                  events.mouseClick(row, 120, row.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "the account page shows the sending groups", until: () => test.page.visible && !test.pages.stack.busy && test.sending.visible,
              then: () => {
                  check(test.sending.nameField.text === "", "no name yet")
                  check(test.sending.signatureEditor.length === 0, "no signature yet")
                  check(!test.sending.addressSelect.visible, "one address: no address choice for the signature")
                  test.click(test.sending.nameField.input)
                  test.type("Hossam Ahmed")
                  test.key(Qt.Key_Return)
              } },
            { what: "Enter saves your name", until: () => test.addresses()[0].name === "Hossam Ahmed",
              then: () => {
                  test.key(Qt.Key_A, Qt.ControlModifier)
                  test.type("Somebody")
                  test.key(Qt.Key_Escape)
              } },
            { what: "Esc puts the saved name back", until: () => test.sending.nameField.text === "Hossam Ahmed",
              then: () => {
                  check(test.settings.visible, "Esc in the field does not close Settings")
                  test.click(test.sending.addRow)
              } },
            { what: "Add an address opens its dialog", until: () => test.sending.addressDialog.opened,
              then: () => {
                  check(test.sending.addressDialog.addressField.input.activeFocus, "the focus is in Address")
                  test.type("help@example.com")
                  test.click(test.sending.addressDialog.aliasNameField.input)
                  test.type("Support")
                  test.key(Qt.Key_Return)
              } },
            { what: "the alias is saved with its name", until: () => test.addresses().length === 2 && !test.sending.addressDialog.visible,
              then: () => {
                  check(test.addresses()[1].address === "help@example.com" && test.addresses()[1].name === "Support", "the alias: " + JSON.stringify(test.addresses()))
                  const row = test.findBy(test.sending, c => c.title === "help@example.com")
                  check(row && row.description === "Support", "a row shows the alias and its name")
                  test.click(test.findBy(row, c => c.objectName === "editAlias"))
              } },
            { what: "the pencil opens the name", until: () => test.sending.addressDialog.opened,
              then: () => {
                  check(!test.sending.addressDialog.addressField.visible, "the address does not change")
                  check(test.sending.addressDialog.aliasNameField.input.activeFocus, "the focus is in Name")
                  test.key(Qt.Key_A, Qt.ControlModifier)
                  test.type("Help desk")
                  test.key(Qt.Key_Return)
              } },
            { what: "the new name is saved", until: () => test.addresses()[1]?.name === "Help desk" && !test.sending.addressDialog.visible,
              then: () => {
                  check(test.sending.addressSelect.visible, "two addresses: the signature has an address choice")
                  test.click(test.sending.signatureEditor)
                  test.type("Hossam")
                  test.key(Qt.Key_B, Qt.ControlModifier)
                  test.type(" at Hyperbox")
              } },
            { what: "the signature saves after a pause", until: () => test.addresses()[0].signature?.text === "Hossam at Hyperbox",
              then: () => {
                  const sig = test.addresses()[0].signature
                  check(/<b>\s*at Hyperbox<\/b>/.test(sig.html.replace(/&nbsp;/g, " ")), "the formats are kept: " + sig.html)
                  check(sig.forNew && sig.forReplies && sig.aboveQuote, "on for new mail and replies, above the quote")
                  test.click(test.sending.aboveSwitch)
              } },
            { what: "a switch saves at once", until: () => test.addresses()[0].signature?.aboveQuote === false,
              then: () => test.click(test.sending.repliesSwitch) },
            { what: "Use for replies off", until: () => test.addresses()[0].signature?.forReplies === false,
              then: () => {
                  check(!test.sending.aboveSwitch.enabled, "the place does not apply without replies")
                  test.click(test.sending.addressSelect.trigger)
              } },
            { what: "the address list opens", until: () => test.sending.addressSelect.list && test.sending.addressSelect.list.opened,
              then: () => { test.key(Qt.Key_End); test.key(Qt.Key_Return) } },
            { what: "the alias's signature shows, empty", until: () => test.sending.current.address === "help@example.com" && !test.sending.addressSelect.list.visible,
              then: () => {
                  check(test.sending.signatureEditor.length === 0, "the alias has no signature")
                  check(test.sending.repliesSwitch.checked && test.sending.aboveSwitch.checked, "its switches are the defaults")
                  const row = test.findBy(test.sending, c => c.title === "help@example.com")
                  test.click(test.findBy(row, c => c.objectName === "removeAlias"))
              } },
            { what: "the trash removes the alias", until: () => test.addresses().length === 1,
              then: () => {
                  check(test.sending.current.address === test.first.address, "the account's signature shows again")
                  check(test.sending.signatureEditor.getText(0, test.sending.signatureEditor.length) === "Hossam at Hyperbox", "its text")
                  check(!test.findBy(test.sending, c => c.title === "help@example.com"), "no row for the alias")
              } },
        ]
    }
}
