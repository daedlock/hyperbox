import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Run by crates/app/tests/qml.rs. Settings › Accounts › an IMAP account, "Archive folder":
// Automatic names the folder Hyperbox found ("Архив", or None with a warning); the list offers
// the account's folders and a click hands the chosen one's id on; Automatic hands on ""; a chosen
// folder that left the server shows as not on the server, with a warning that Archive is off;
// a Gmail account has no row.
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 760
    height: 900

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
        if (!item) return
        Scroll.reveal(item)
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function row() {
        return findBy(page, c => c.title === "Archive folder" && c.status !== undefined)
    }
    function option(label) {
        return findBy(select.list.contentItem, c => c.clicked !== undefined && c.text === label)
    }
    TestEvent { id: events }

    readonly property var imap: ({ id: 4, tone: 2, name: "Yandex", address: "someone@example.com",
        provider: "generic", signIn: "password", server: "imap.example.com · smtp.example.com",
        archivePicker: true, addresses: [] })
    readonly property var folders: [{ id: "INBOX/Projects", name: "Projects" }, { id: "&BBAEQARFBDgEMg-", name: "Архив" },
        { id: "Old/Projects", name: "Projects" }]
    property var chosen: []

    AccountPage {
        id: page
        anchors.fill: parent
        account: test.imap
        accounts: [test.imap]
        onArchiveFolderChosen: id => test.chosen.push(id)
    }
    readonly property var select: page.archiveSelect

    StepDriver {
        id: driver
        windows: [test.Window.window]
        steps: [
            { what: "the row waits for the folders", until: () => test.row() !== null,
              then: () => {
                  check(!test.select.enabled, "the choice is off while the folders are read")
                  page.archiveFacts = { automatic: "Архив", chosen: null, gone: false, folders: test.folders }
              } },
            { what: "Automatic names the folder found", until: () => test.select.current !== null,
              then: () => {
                  check(test.select.current.label === "Automatic · Архив", "got " + test.select.current.label)
                  check(test.row().status === "", "no warning while Archive works")
                  test.click(test.select.trigger)
              } },
            { what: "the list opens", until: () => test.select.list && test.select.list.opened,
              then: () => {
                  const labels = test.select.items.map(o => o.label)
                  check(JSON.stringify(labels) === JSON.stringify(["Automatic · Архив", "Projects", "Архив", "Projects"]),
                        "Automatic, then the folders: " + JSON.stringify(labels))
                  check(test.select.items[1].detail === "INBOX/Projects", "a shared name shows the path")
                  check(test.select.items[2].detail === "", "a name of one folder shows no path")
                  test.click(test.option("Архив"))
              } },
            { what: "a click hands the folder's id on", until: () => test.chosen.length === 1,
              then: () => {
                  check(test.chosen[0] === "&BBAEQARFBDgEMg-", "got " + test.chosen[0])
                  page.archiveFacts = { automatic: "Архив", chosen: { id: "&BBAEQARFBDgEMg-", name: "Архив" }, gone: false, folders: test.folders }
              } },
            { what: "the chosen folder shows", until: () => test.select.current?.label === "Архив" && !test.select.list.visible,
              then: () => test.click(test.select.trigger) },
            { what: "the list opens again", until: () => test.select.list.opened,
              then: () => test.click(test.option("Automatic · Архив")) },
            { what: "Automatic hands on no id", until: () => test.chosen.length === 2,
              then: () => {
                  check(test.chosen[1] === "", "got " + test.chosen[1])
                  page.archiveFacts = { automatic: "", chosen: null, gone: false, folders: test.folders }
              } },
            { what: "no folder found: None and a warning", until: () => test.select.current?.label === "Automatic · None" && !test.select.list.visible,
              then: () => {
                  check(test.row().status === "warning", "a warning when Archive is off")
                  check(test.row().description.indexOf("Archive is off") >= 0, "got " + test.row().description)
                  // The chosen folder was renamed on the server.
                  page.archiveFacts = { automatic: "Архив", chosen: { id: "Done", name: "Done" }, gone: true, folders: test.folders }
              } },
            { what: "a chosen folder that left the server turns Archive off", until: () => test.select.current?.label === "Done · Not on the server",
              then: () => {
                  check(test.row().status === "warning", "a warning")
                  check(test.row().description === "Done is not on the server, so Archive is off. Choose another folder.",
                        "got " + test.row().description)
                  check(test.select.current.disabled === true, "the gone folder cannot be chosen again")
                  page.account = Object.assign({}, test.imap, { provider: "google", signIn: "google", archivePicker: false })
              } },
            { what: "a Gmail account has no Archive folder row", until: () => test.row() === null,
              then: () => {} },
        ]
    }
}
