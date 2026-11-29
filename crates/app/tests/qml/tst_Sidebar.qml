import QtQuick
import QtTest
import QtQuick.Templates as T
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs (HB-059). The rail and the mail panel with real clicks and keys
// (product/journeys/sidebar.md, direction B): an account's mark in the rail opens its Inbox and the
// panel shows its mailboxes and folders, a folder opens, G S stays in the account, G I goes back to
// the Unified Inbox, the rail's sidebar button and L show and hide the panel, and a group's chevron
// hides an account's folders. The title, the window title and the footer follow.
Item {
    id: test
    readonly property bool busy: driver.busy

    readonly property var overlay: T.Overlay.overlay
    readonly property var list: shell.listPane
    readonly property var work: shell.nav.accounts.find(a => a.name === "Work")
    readonly property var window: Window.window
    // Work's folder group while it closes: the shell builds the panel's accounts again on each
    // toggle, and the group must stay the same object, or it shows its end state with no motion.
    property var workGroup: null

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    // The first visible control under `item` with this text that can be clicked.
    function control(item, text) {
        for (const c of item.children) {
            if (!c.visible || c.opacity === 0) continue
            if (c.text === text && c.clicked !== undefined) return c
            const found = control(c, text)
            if (found) return found
        }
        return null
    }
    function findBy(item, match) {
        for (const c of item.children) {
            if (!c.visible || c.opacity === 0) continue
            if (match(c)) return c
            const found = findBy(c, match)
            if (found) return found
        }
        return null
    }
    function openMenuItem(text) {
        const item = control(overlay, text)
        return item?.menu?.opened ? item : null
    }
    function click(text) {
        const c = control(workspace, text)
        check(c !== null, "a control " + text)
        if (c) events.mouseClick(c, c.width / 2, c.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function keys(...list) {
        for (const k of list) events.keyClick(k, Qt.NoModifier, -1)
    }
    function emptyState() {
        const loader = list.listView.children.find(c => c.item && c.item.title !== undefined)
        return loader && loader.item.visible ? loader.item : null
    }
    TestEvent { id: events }

    Item {
        id: viewport
        width: 1280
        height: 800
        RailedShell {
            id: workspace
            anchors.fill: parent
            // Settings from an earlier run (the capture config) may hold other values.
            Component.onCompleted: { shell.sidebarExpanded = true; shell.openAccounts = {} }
        }
    }
    readonly property var shell: workspace.shell
    readonly property var panel: control(shell, "Compose")?.parent?.parent ?? null
    // A mark in the rail: its name starts its tooltip text ("Fastmail · 2 new").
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
    function press(item) {
        check(item !== null, "a control to press")
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }

    Sidebar {
        id: single
        visible: false
        width: Theme.sidebarWidth
        height: test.height
        selectedAccount: 41
        readonly property string longParent: "Organization/Engineering/Shared projects/Development/"
        property var sample: [
            { key: "sent", folder: "", label: "Sent", icon: "send", count: 0 },
            { key: "", folder: "Social", label: "Social", icon: "folder", count: 0 },
            { key: "", folder: "Work/2026", label: "2026", icon: "folder", count: 4 },
            { key: "", folder: "Travel/2026", label: "2026", icon: "folder", count: 1 },
            { key: "", folder: longParent + "Planning", label: "Planning", icon: "folder", count: 0 },
            { key: "", folder: longParent + "Delivery", label: "Delivery", icon: "folder", count: 0 }
        ]
        property var sampleRows: sample
        accounts: [{ id: 41, name: "Demo", rows: sampleRows }]
        onMailboxActivated: (account, key, path) => {
            test.check(account === 41 && key === "", "single account and folder key")
            selectedFolder = path
        }
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the Unified Inbox with three accounts", until: () => shell.nav.accounts.length === 3 && shell.threads.threadCount === 16 && test.mark("Work") !== null,
              then: () => {
                  check(shell.windowTitle === "Unified Inbox · Hyperbox", "the window title, got " + shell.windowTitle)
                  check(workspace.rail.scopeIndex === -1, "the rail shows all accounts")
                  test.press(test.mark("Work"))
              } },
            { what: "Work's Inbox", until: () => shell.scope === test.work.id && test.list.listView.count > 0 && test.list.listView.count < 16,
              then: () => {
                  check(test.list.title === "Inbox", "the title is Inbox, got " + test.list.title)
                  check(shell.windowTitle === "Inbox · Work · Hyperbox", "the window title, got " + shell.windowTitle)
                  check(test.list.footerEnd.endsWith(test.list.listView.count + " threads"), "the footer counts Work's threads, got " + test.list.footerEnd)
                  check(workspace.rail.scopeIndex === shell.nav.accounts.indexOf(test.work), "the rail's ring is on Work")
                  check(!!test.control(shell, "Archive") && !test.control(shell, "Unified Inbox"), "the panel shows Work's mailboxes")
                  test.click("Clients")
              } },
            { what: "Work's Clients folder", until: () => shell.folder === "Clients" && test.emptyState() !== null,
              then: () => {
                  check(test.emptyState().title === "Nothing in Clients", "the empty folder, got " + test.emptyState().title)
                  check(shell.windowTitle === "Clients · Work · Hyperbox", "the window title, got " + shell.windowTitle)
                  check(test.control(shell, "Clients").current, "Clients is the current row")
                  test.list.listView.forceActiveFocus()
                  test.keys(Qt.Key_G, Qt.Key_S)
              } },
            { what: "G S: Work's Starred", until: () => shell.mailbox === "starred",
              then: () => {
                  check(shell.scope === test.work.id && test.list.title === "Starred", "Starred stays in Work")
                  test.keys(Qt.Key_G, Qt.Key_I)
              } },
            { what: "G I: the Unified Inbox", until: () => shell.scope === -1 && shell.mailbox === "inbox" && test.list.listView.count === 16,
              then: () => {
                  check(test.list.title === "Unified Inbox", "the title, got " + test.list.title)
                  check(workspace.rail.scopeIndex === -1, "the ring goes back to all accounts")
                  test.click("Collapse sidebar")
              } },
            { what: "the rail alone after Collapse", until: () => !shell.sidebarExpanded && test.control(workspace, "Expand sidebar") !== null,
              then: () => test.keys(Qt.Key_L) },
            { what: "L: the panel again", until: () => shell.sidebarExpanded && test.control(workspace, "Collapse sidebar") !== null,
              then: () => {
                  check(shell.openAccounts[test.work.id] === true, "Work's folder group stays open")
                  const group = test.findBy(shell, c => c.clicked !== undefined && c.Accessible.name === "Work" && c.Accessible.checked)
                  check(group !== null, "Work's group has an open head")
                  test.workGroup = test.findBy(shell, c => c.lift !== undefined && c.head === group)
                  Theme.motionScale = 1
                  test.press(group)
              } },
            { what: "Work's group glides closed", layout: false, until: () => test.workGroup?.moving,
              then: () => {
                  check(test.workGroup.progress > 0 && test.workGroup.progress < 1 && !test.workGroup.open,
                        "the group moves from open to closed, got " + test.workGroup.progress)
                  Theme.motionScale = 0
              } },
            { what: "the head hides Work's folders", until: () => shell.openAccounts[test.work.id] === false && test.control(shell, "Clients") === null,
              then: () => {
                  check(shell.scope === -1, "the head does not change the mailbox")
                  // The palette opens and closes every group.
                  const items = shell.folderGroupItems()
                  check(items.length === 2, "the palette has Open all groups and Close all groups")
                  items[0].run()
                  check(shell.nav.accounts.every(a => shell.openAccounts[a.id] === true), "Open all groups opens every group")
                  items[1].run()
                  check(shell.nav.accounts.every(a => shell.openAccounts[a.id] === false), "Close all groups closes every group")
                  viewport.width = 950
                  shell.setOpen(test.work.id, true)
              } },
            { what: "medium: the rail alone", until: () => !shell.docked && test.control(workspace, "Expand sidebar"),
              then: () => test.click("Expand sidebar") },
            { what: "the panel floats over the list", until: () => shell.sidebarOverlay.opened && test.control(overlay, "North"),
              then: () => {
                  check(shell.sidebarOverlay.x === 0, "the panel is beside the rail")
                  const item = test.control(overlay, "North")
                  events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "the panel's choice opens the folder", until: () => shell.folder === "Clients/North" && !shell.sidebarOverlay.visible,
              then: () => {
                  check(shell.scope === test.work.id, "the choice keeps its account")
                  shell.visible = false
                  single.visible = true
                  check(!!test.control(single, "Sent") && !!test.control(single, "Social") && !!test.control(single, "Planning"), "one account shows its mailboxes and folders")
                  check(test.findBy(single, c => c.text === "2026" && c.unread === true) !== null, "a folder with unread mail is 600")
                  check(test.control(single, "Social").unread === false, "a folder without unread mail is 400")
                  check(test.control(single, "Social").count === 0, "a folder shows no number")
                  test.press(test.control(single, "Planning"))
              } },
            { what: "a nested folder opens", until: () => single.selectedFolder === single.longParent + "Planning",
              then: () => {
                  check(test.control(single, "Planning").current, "the folder is the current row")
                  single.sampleRows = single.sample.slice(0, 1)
              } },
            { what: "sync removes the folders", until: () => !test.control(single, "Planning"),
              then: () => {
                  check(!!test.control(single, "Sent"), "a built-in mailbox stays visible")
                  single.visible = false
                  shell.visible = true
                  shell.go(test.work.id, "spam", "")
              } },
            // A folder opened from an empty mailbox: the empty state never reads a mailbox key ""
            // (AppShell.qml printed TypeErrors here).
            { what: "Work's empty Spam", until: () => test.emptyState()?.title === "No spam",
              then: () => shell.go(test.work.id, "", "Clients") },
            { what: "Clients from the empty Spam", until: () => test.emptyState()?.title === "Nothing in Clients",
              then: () => {
                  // Fastmail's unread mail from a person came after an old mark (notifications.md C1).
                  const fastmail = shell.nav.accounts.find(a => a.name === "Fastmail")
                  const marks = Object.assign({}, shell.countMarks)
                  marks[shell.markKey(fastmail)] = 0
                  shell.countMarks = marks
                  viewport.width = 1280
                  shell.go(-1, "starred", "")
              } },
            { what: "Fastmail's new mail on its mark and in the Unified Inbox total",
              until: () => shell.sidebarAccounts.find(a => a.name === "Fastmail").new > 0 && test.control(shell, "Unified Inbox") !== null,
              then: () => {
                  const n = shell.sidebarAccounts.find(a => a.name === "Fastmail").new
                  check(test.mark("Fastmail").text === "Fastmail · " + n + " new" && test.mark("Fastmail").fresh, "the mark shows the new mail")
                  check(test.control(shell, "Unified Inbox").count === shell.newTotal && shell.newTotal >= n, "the Unified Inbox shows the total")
                  check(workspace.rail.mailCount === shell.newTotal, "the Mail button shows the total")
                  check(test.control(shell, "Drafts").count === 0, "Drafts shows no number")
                  test.window.requestActivate()
                  test.press(test.mark("Fastmail"))
              } },
            // C2: its Inbox on screen with the window focused clears the count, and keeps it cleared.
            { what: "looking at Fastmail's Inbox clears its count",
              until: () => {
                  const fastmail = shell.nav.accounts.find(a => a.name === "Fastmail")
                  return shell.Window.active && shell.scope === fastmail.id && fastmail.new === 0
                      && shell.countMarks[shell.markKey(fastmail)] > 0
              },
              then: () => {
                  check(shell.newTotal === 0, "no new mail is left, got " + shell.newTotal)
                  test.list.listView.forceActiveFocus(Qt.TabFocusReason)
                  test.keys(Qt.Key_F6)
              } },
            // F6 (sidebar.md "Keys"): panel → list → reader and round; Shift F6 goes back.
            { what: "F6 from the list reaches the reader", until: () => shell.inside(test.window.activeFocusItem, shell.readerPane),
              then: () => test.keys(Qt.Key_F6) },
            { what: "F6 from the reader reaches the panel's current mailbox", until: () => test.window.activeFocusItem?.current === true,
              then: () => {
                  check(test.window.activeFocusItem.text === "Inbox", "the current mailbox has the focus, got " + test.window.activeFocusItem.text)
                  test.keys(Qt.Key_Tab)
              } },
            // The mailbox list is one Tab stop: Tab leaves it.
            { what: "Tab leaves the mailbox list", until: () => !(test.window.activeFocusItem instanceof SidebarItem) },
        ]
    }
}
