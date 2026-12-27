// quarantine: on the CI runner's slower cores, Make a signature opens no window in 5 runs of 6, even in 10 s
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Run by crates/app/tests/qml.rs. The account page's sending groups in the real window, with
// real clicks and keys: "Your name" saves on Enter and Esc puts it back; "Add an address" adds
// an alias with its name, the pencil renames it and the trash removes it. The Signature group
// (artboard Signatures): "No signature yet" says what the sent mail gave and "Make a signature"
// opens the signature window for the chosen address; a signature shows as mail shows it (a first
// form one as it is), each switch saves at once, Edit opens the window, Remove asks first and
// Cancel keeps it. The engine keeps each change; the window's search reads a fixture.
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
    readonly property var win: main.signatureWindow
    property var first: null

    StepDriver {
        id: driver
        windows: [main]
        // A step may wait 10 s: a new window opens slowly on the CI runner's cores.
        timeout: 10000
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
            { what: "the account page shows the sending groups", until: () => test.page?.visible && !test.pages.stack.busy && test.sending?.visible,
              then: () => {
                  check(test.sending.account?.id === test.first.id, "the page shows the account: " + JSON.stringify(test.sending.account))
                  check(test.sending.nameField.text === "", "no name yet")
                  check(!test.sending.addressSelect.visible, "one address: no address choice for the signature")
                  test.click(test.sending.nameField.input)
                  test.type("Sam Rivera")
                  test.key(Qt.Key_Return)
              } },
            { what: "Enter saves your name", until: () => test.addresses()[0].name === "Sam Rivera",
              then: () => {
                  test.key(Qt.Key_A, Qt.ControlModifier)
                  test.type("Somebody")
                  test.key(Qt.Key_Escape)
              } },
            { what: "Esc puts the saved name back", until: () => test.sending.nameField.text === "Sam Rivera",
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
                  check(test.sending.noSignatureRow.visible && !test.sending.editButton.visible, "no signature yet")
                  check(!test.sending.repliesSwitch.visible, "no switches without a signature")
                  // The window is made once and kept: made here, it reads a fixture, never the store.
                  main.editSignature(test.first.id, test.first.tone, test.first.address, "")
                  test.win.leave()
                  main.requestActivate()
                  test.win.editor.sentFixture = "hold"
                  test.win.editor.uploadMode = "hold"
                  test.sending.sentFixture = JSON.stringify([0, 1, 2].map(i => "Hi,\n\nNote " + i + ".\n\n-- \nSam Rivera\nHyperbox\n+1 555 0100"))
                  test.click(test.sending.addressSelect.trigger)
              } },
            { what: "the address list opens", until: () => test.sending.addressSelect.list && test.sending.addressSelect.list.opened,
              then: () => { test.key(Qt.Key_End); test.key(Qt.Key_Return) } },
            { what: "the alias's sent mail has a signature", until: () => test.sending.current.address === "help@example.com"
                    && test.sending.noSignatureRow.description === "Hyperbox found one in your sent mail. It can start from that.",
              then: () => test.click(test.sending.makeButton) },
            { what: "Make a signature opens the window for the alias", until: () => test.win.visible,
              then: () => {
                  check(test.win.editor.address === "help@example.com", "the alias's window: " + test.win.editor.address)
                  test.win.leave()
                  test.sending.sentFixture = "[]"
              } },
            { what: "the sheet closes", until: () => !test.win.visible,
              then: () => test.click(test.sending.addressSelect.trigger) },
            { what: "the address list opens again", until: () => test.sending.addressSelect.list.opened,
              then: () => { test.key(Qt.Key_Home); test.key(Qt.Key_Return) } },
            { what: "the account's address has nothing in its sent mail", until: () => test.sending.current.address === test.first.address
                    && test.sending.noSignatureRow.description === "Hyperbox can start from your name and company.",
              then: () => {
                  // A signature of the first form, as the composer's editor kept it.
                  MailService.saveSignature(test.first.id, test.first.address, JSON.stringify({ html: "<p><b>Sam</b> at Hyperbox</p>", forNew: true, forReplies: true, aboveQuote: true }))
              } },
            { what: "the signature shows as mail shows it", until: () => test.sending.signaturePreview.visible && test.sending.signaturePreview.ready,
              then: () => {
                  check(test.addresses()[0].signature.design === "custom", "the first form reads as Custom")
                  check((test.sending.signaturePreview.document.probe("Hyperbox").width ?? 0) > 0, "its text is on the paper")
                  check(!test.sending.noSignatureRow.visible, "no empty row")
                  check(test.sending.repliesSwitch.checked && test.sending.aboveSwitch.checked, "on for replies, above the quote")
                  test.click(test.sending.aboveSwitch)
              } },
            { what: "a switch saves at once", until: () => test.addresses()[0].signature?.aboveQuote === false,
              then: () => test.click(test.sending.repliesSwitch) },
            { what: "Replies and forwards off", until: () => test.addresses()[0].signature?.forReplies === false,
              then: () => {
                  check(test.addresses()[0].signature.stored.html === "<p><b>Sam</b> at Hyperbox</p>", "the switches leave the first form as it was")
                  test.click(test.sending.editButton)
              } },
            { what: "Edit opens the window", until: () => test.win.visible,
              then: () => {
                  check(test.win.editor.address.toLowerCase() === test.first.address.toLowerCase(), "the account's window")
                  test.win.leave()
                  main.requestActivate()
              } },
            { what: "the window closes", until: () => !test.win.visible, then: () => test.click(test.sending.removeButton) },
            { what: "Remove asks first", until: () => test.sending.removeDialog.opened,
              then: () => test.click(test.find(test.sending.removeDialog.contentItem.parent, "Cancel")) },
            { what: "Cancel keeps it", until: () => !test.sending.removeDialog.visible,
              then: () => {
                  check(test.addresses()[0].signature !== null, "still there")
                  test.click(test.sending.removeButton)
              } },
            { what: "Remove asks again", until: () => test.sending.removeDialog.opened,
              then: () => test.click(test.find(test.sending.removeDialog.contentItem.parent, "Remove signature")) },
            { what: "the signature is removed", until: () => test.addresses()[0].signature === null && test.sending.noSignatureRow.visible && !test.sending.removeDialog.visible,
              then: () => {
                  const row = test.findBy(test.sending, c => c.title === "help@example.com")
                  test.click(test.findBy(row, c => c.objectName === "removeAlias"))
              } },
            { what: "the trash removes the alias", until: () => test.addresses().length === 1,
              then: () => {
                  check(test.sending.current.address === test.first.address, "the account's address shows")
                  check(!test.findBy(test.sending, c => c.title === "help@example.com"), "no row for the alias")
              } },
        ]
    }
}
