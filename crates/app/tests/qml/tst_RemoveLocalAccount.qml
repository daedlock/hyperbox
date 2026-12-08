import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The remove dialog of the mail on this computer says that the
// mail goes for good, with the number of messages: no server has a copy. An account with a
// server keeps its words: the mail on the server stays.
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
    function click(item) {
        check(item !== null, "a control to click")
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    TestEvent { id: events }

    Main { id: main }

    readonly property var shell: main.contentItem.children[0].children.find(c => c.item && c.item.compose)?.item ?? null
    readonly property var settings: main.contentItem.children[0].children.find(c => c.item && c.item.removeDialog)?.item ?? null
    readonly property var pages: settings ? settings.pages : null
    readonly property var dialog: pages ? pages.removeDialog : null
    readonly property var server: JSON.parse(MailService.accountsJson)[0] ?? null
    readonly property var local: ({ id: 9999, name: "On this computer", provider: "local", signIn: "none", address: "" })

    StepDriver {
        id: driver
        windows: [main]
        timeout: 3000
        steps: [
            { what: "the inbox loads", until: () => test.shell !== null && main.visible && test.server !== null,
              then: () => test.click(test.findBy(main.contentItem, c => c.clicked !== undefined && (c.text === "Settings" || c.Accessible.name === "Settings"))) },
            { what: "Settings opens", until: () => test.settings !== null && test.settings.visible,
              then: () => test.pages.askRemove(test.local) },
            { what: "the dialog of the mail on this computer asks", until: () => test.dialog.opened,
              then: () => {
                  test.check(test.dialog.body.indexOf("No server has a copy") >= 0, "the loss is named: " + test.dialog.body)
                  test.check(test.dialog.body.indexOf("Mail on the server stays") < 0, "no word of a server copy")
                  test.check(test.dialog.details.length === 0, "no count before there is one")
                  test.dialog.kept = 1
                  test.check(test.dialog.details[0] === "1 message will be deleted.", "one message: " + test.dialog.details)
                  test.dialog.kept = 2140
                  test.check(test.dialog.details[0] === "2140 messages will be deleted.", "the count: " + test.dialog.details)
                  test.dialog.close()
                  test.pages.removing = null
              } },
            { what: "the dialog closes", until: () => !test.dialog.visible,
              then: () => test.pages.askRemove(test.server) },
            { what: "the dialog of an account with a server asks", until: () => test.dialog.opened,
              then: () => {
                  test.check(test.dialog.body.indexOf("Mail on the server stays") >= 0, "the server copy is named: " + test.dialog.body)
                  test.check(test.dialog.kept === 0, "no messages are counted for an account with a server")
                  test.check(!test.dialog.details.some(d => d.indexOf("message will") >= 0 && d.indexOf("Outbox") < 0), "no local count")
                  test.dialog.close()
                  test.pages.removing = null
              } },
            { what: "the dialog closes again", until: () => !test.dialog.visible },
        ]
    }
}
