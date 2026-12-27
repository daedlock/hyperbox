// motion: it checks the Motion setting itself
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Run by crates/app/tests/qml.rs. Settings moves between pages in one NavStack, with real
// clicks in the demo: a section in the menu replaces the page (the old page fades out, then the new
// one comes in) and keeps the focus in the menu; the menu's pill moves to the new section; an
// account row opens the account's page on top (a push) and moves the focus into it; its "Accounts"
// button goes back (a pop) and returns the focus to where it was. With reduced motion a change
// does not move the page, it only crossfades. In a narrow window there is one column: the section
// list is a page, a row opens its section over it, "Settings", a swipe and Esc go back to the list, and Esc
// on the list goes back to the mail (Main keeps the Settings view hidden for the next open).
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
    // The first visible button under `item` whose text (or accessible name) is `text`.
    function find(item, text) {
        return findBy(item, c => c.clicked !== undefined && c.title === undefined && (c.text === text || c.Accessible.name === text))
    }
    function click(item) {
        check(item !== null && item !== undefined, "a control to click")
        if (item) Scroll.reveal(item)
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function accountRows() {
        return test.settings.accountList.children[0].children.filter(c => c.objectName === "accountRow")
    }
    TestEvent { id: events }

    Main { id: main; width: 1280; height: 800 }

    readonly property var shell: main.contentItem.children[0].children.find(c => c.item && c.item.compose)?.item ?? null
    readonly property var settings: main.contentItem.children[0].children.find(c => c.item && c.item.removeDialog)?.item ?? null
    readonly property var pages: settings?.pages ?? null
    readonly property var stack: pages?.stack ?? null
    property var opener: null
    property real pillFrom: 0

    StepDriver {
        id: driver
        windows: [main]
        timeout: 3000
        steps: [
            { what: "the inbox loads", until: () => test.shell !== null && main.visible && JSON.parse(MailService.accountsJson).length > 0,
              then: () => test.click(test.find(main.contentItem, "Settings")) },
            { what: "Settings opens on General", until: () => test.settings !== null && test.settings.parent.opacity === 1 && !test.stack.busy,
              then: () => {
                  check(test.stack.depth === 1 && test.stack.holds(test.stack.currentItem, test.pages.loginSwitch), "General is the one page")
                  check(test.settings.nav.visible && !test.pages.narrow, "a wide window shows the menu")
                  test.settings.appearance.motion = "full"
              } },
            { what: "full motion applies", until: () => Theme.motionScale === 1,
              then: () => {
                  test.pillFrom = test.settings.nav.pill.y
                  test.click(test.find(test.settings.nav, "Accounts"))
                  check(test.stack.busy && test.stack.kind === "show", "the section change animates")
                  check(test.stack.leaving.z > test.stack.entering.z, "the old page fades out on top")
                  check(test.settings.nav.pill.y === test.pillFrom, "the pill starts where it was")
              }, layout: false },
            { what: "Accounts replaces General", until: () => !test.stack.busy && test.settings.nav.pill.y > test.pillFrom,
              then: () => {
                  check(test.stack.depth === 1 && test.settings.accountList.visible, "Accounts is the one page")
                  check(test.stack.currentItem.x === 0 && test.stack.currentItem.opacity === 1, "the page ends in place")
                  check(test.stack.holds(test.settings.nav, main.activeFocusItem), "the focus stays in the menu")
                  test.opener = main.activeFocusItem
                  test.click(test.accountRows()[0])
                  check(test.stack.busy && test.stack.kind === "open", "the account page animates in")
              }, layout: false },
            { what: "the account row opens its page on top", until: () => !test.stack.busy,
              then: () => {
                  check(test.stack.depth === 2, "two pages, got " + test.stack.depth)
                  check(test.pages.accountPage.visible && test.stack.currentItem.x === 0, "the account page is in place")
                  check(test.stack.holds(test.stack.currentItem, main.activeFocusItem), "the focus moves into the account page")
                  test.click(test.find(test.pages.accountPage, "Accounts"))
                  check(test.stack.busy && test.stack.kind === "back", "back animates")
              }, layout: false },
            { what: "Back returns to the account list", until: () => !test.stack.busy,
              then: () => {
                  check(test.stack.depth === 1 && test.settings.accountList.visible, "the account list is back")
                  check(!test.pages.accountPage.visible, "the account page is hidden")
                  test.settings.appearance.motion = "reduced"
              } },
            { what: "reduced motion applies", until: () => Theme.motionScale === 0,
              then: () => {
                  test.click(test.find(test.settings.nav, "Notifications"))
                  check(test.stack.busy && test.stack.entering.x === 0 && test.stack.entering.opacity === 0, "reduced motion crossfades and does not move the page")
              }, layout: false },
            { what: "Notifications shows", until: () => !test.stack.busy && test.stack.currentItem.opacity === 1,
              then: () => {
                  check(test.stack.depth === 1 && !test.pages.accountList.visible, "Notifications is the one page")
                  test.settings.appearance.motion = "system"
                  main.width = 720
              } },
            { what: "a narrow window shows one column, at once", until: () => test.pages.narrow && !test.settings.nav.visible,
              then: () => {
                  check(test.stack.depth === 2 && test.stack.holds(test.stack.pages[0], test.pages.listPage), "the list under the section, got " + test.stack.depth)
                  check(test.stack.currentItem.visible && !test.stack.busy, "the section stays, with no motion")
                  test.click(test.find(test.stack.currentItem, "Settings"))
              } },
            { what: "Settings goes back to the list", until: () => !test.stack.busy && test.stack.holds(test.stack.currentItem, test.pages.listPage),
              then: () => {
                  check(test.stack.depth === 1, "the list is the one page")
                  const row = test.findBy(test.pages.listPage, c => c.title === "Privacy")
                  check(row && row.clickable, "a row for Privacy")
                  test.click(row)
              } },
            { what: "a row opens its section over the list", until: () => !test.stack.busy && test.settings.section === "Privacy" && test.stack.depth === 2,
              then: () => {
                  // The stack's swipe (tst_NavStackSwipe sends it through the platform path).
                  test.stack.beginSwipe(10)
                  test.stack.moveSwipe(test.stack.width * 0.6)
                  test.stack.endSwipe(0)
              } },
            { what: "a swipe goes back to the list", until: () => !test.stack.busy && test.stack.holds(test.stack.currentItem, test.pages.listPage),
              then: () => {
                  check(test.stack.depth === 1 && test.pages.listOpen, "the list is open in the state too, got depth " + test.stack.depth)
                  test.click(test.findBy(test.pages.listPage, c => c.title === "Privacy"))
              } },
            { what: "the row opens its section again", until: () => !test.stack.busy && test.stack.depth === 2,
              then: () => {
                  main.requestActivate()
                  events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
              } },
            { what: "Esc goes back to the list", until: () => !test.stack.busy && test.stack.holds(test.stack.currentItem, test.pages.listPage) && test.settings !== null,
              then: () => {
                  main.width = 1280
              } },
            { what: "a wide window shows the menu and the section again", until: () => !test.pages.narrow && test.settings.nav.visible,
              then: () => {
                  check(test.stack.depth === 1 && !test.stack.holds(test.stack.currentItem, test.pages.listPage), "the section is the one page")
                  main.width = 720
              } },
            { what: "narrow again", until: () => test.pages.narrow,
              then: () => {
                  test.pages.showList()
                  main.requestActivate()
              } },
            { what: "the list shows", until: () => test.stack.holds(test.stack.currentItem, test.pages.listPage) && !test.stack.busy,
              then: () => events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1) },
            { what: "Esc on the list goes back to the mail", until: () => !test.settings.visible && test.shell.visible,
              then: () => main.width = 1280 },
        ]
    }
}
