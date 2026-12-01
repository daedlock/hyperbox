import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Every click on a folder opens it: the second, the third and a
// return to an earlier one, each with the store's rows at once and the server's page after them.
Item {
    id: test
    width: 1280
    height: 800
    readonly property bool busy: driver.busy
    readonly property var shell: workspace.shell
    readonly property var work: shell.nav.accounts.find(a => a.name === "Work")
    readonly property var gmail: shell.nav.accounts.find(a => a.name === "Gmail")

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function control(item, text) {
        for (const c of item.children) {
            if (!c.visible || c.opacity === 0) continue
            if (c.text === text && c.clicked !== undefined) return c
            const found = control(c, text)
            if (found) return found
        }
        return null
    }
    function click(text) {
        const c = control(workspace, text)
        check(c !== null, "a control " + text)
        if (c) events.mouseClick(c, c.width / 2, c.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function mark(name) {
        const find = item => {
            for (const c of item.children) {
                if (!c.visible) continue
                if (c.clicked !== undefined && c.tone !== undefined && (c.text === name || c.text.startsWith(name + " · "))) return c
                const found = find(c)
                if (found) return found
            }
            return null
        }
        return find(workspace.rail)
    }
    function settled(folder) {
        return shell.folder === folder && !shell.threads.folderLoading && shell.localRead
    }
    TestEvent { id: events }

    RailedShell {
        id: workspace
        anchors.fill: parent
        Component.onCompleted: { shell.sidebarExpanded = true; shell.openAccounts = {} }
    }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "the Unified Inbox with three accounts",
              until: () => shell.nav.accounts.length === 3 && shell.threads.threadCount === 16 && test.mark("Gmail") !== null,
              then: () => events.mouseClick(test.mark("Gmail"), 10, 10, Qt.LeftButton, Qt.NoModifier, -1) },
            { what: "Gmail's Inbox", until: () => shell.scope === test.gmail.id && test.control(shell, "Travel") !== null,
              then: () => test.click("Travel") },
            { what: "the first folder opens", until: () => test.settled("Travel") && shell.threads.threadCount > 0,
              then: () => test.click("Receipts") },
            { what: "the second folder opens", until: () => test.settled("Receipts"),
              then: () => {
                  check(test.control(shell, "Receipts").current, "Receipts is the current row")
                  test.click("Travel")
              } },
            { what: "back to the first folder", until: () => test.settled("Travel") && shell.threads.threadCount > 0,
              then: () => test.click("Legal") },
            { what: "a third folder opens", until: () => test.settled("Legal"),
              then: () => test.click("Inbox") },
            { what: "the Inbox again", until: () => shell.mailbox === "inbox" && shell.folder === "" && shell.threads.threadCount > 0,
              then: () => test.click("Receipts") },
            { what: "a folder after the Inbox", until: () => test.settled("Receipts"),
              then: () => check(shell.windowTitle === "Receipts · Gmail · Hyperbox", "the window title, got " + shell.windowTitle) },
        ]
    }
}
