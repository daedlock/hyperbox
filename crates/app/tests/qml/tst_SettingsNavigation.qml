import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Run by crates/app/tests/qml.rs. Settings moves between pages in one NavStack, with real
// clicks in the demo: a section in the menu replaces the page with a motion and keeps the focus in
// the menu; an account row opens the account's page on top (a push) and moves the focus into it;
// its "Accounts" button goes back (a pop) and returns the focus to where it was. With reduced
// motion a section change does not move the page, it only crossfades.
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    // The first visible control under `item` whose text (or accessible name) is `text`.
    function find(item, text) {
        for (const c of item.children) {
            if (c.visible && c.clicked !== undefined && (c.text === text || c.Accessible.name === text)) return c
            const found = find(c, text)
            if (found) return found
        }
        return null
    }
    function click(item) {
        check(item !== null, "a control to click")
        if (item) Scroll.reveal(item)
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    TestEvent { id: events }

    Main { id: main }

    readonly property var shell: main.contentItem.children[0].children.find(c => c.item && c.item.compose)?.item ?? null
    readonly property var settings: main.contentItem.children[0].children.find(c => c.item && c.item.removeDialog)?.item ?? null
    readonly property var stack: settings?.pages.stack ?? null
    property var opener: null

    StepDriver {
        id: driver
        windows: [main]
        timeout: 3000
        steps: [
            { what: "the inbox loads", until: () => test.shell !== null && main.visible && JSON.parse(MailService.accountsJson).length > 0,
              then: () => test.click(test.find(main.contentItem, "Settings")) },
            { what: "Settings opens on Appearance", until: () => test.settings !== null && test.settings.parent.opacity === 1 && !test.stack.busy,
              then: () => {
                  check(test.stack.depth === 1 && test.stack.holds(test.stack.currentItem, test.settings.themeControl), "Appearance is the one page")
                  test.click(test.find(test.settings.pages.motionControl, "Full"))
              } },
            { what: "full motion applies", until: () => Theme.motionScale === 1,
              then: () => {
                  test.click(test.find(test.settings.nav, "Accounts"))
                  // The new page is lower in the menu: it comes up from push-offset below.
                  check(test.stack.busy, "the section change animates")
                  check(test.stack.forward && test.stack.offset === Theme.pushOffset, "Accounts comes from below")
              }, layout: false },
            { what: "Accounts replaces Appearance", until: () => !test.stack.busy,
              then: () => {
                  check(test.stack.depth === 1 && test.settings.accountList.visible, "Accounts is the one page")
                  check(test.stack.currentItem.y === 0 && test.stack.currentItem.opacity === 1, "the page ends in place")
                  check(test.stack.holds(test.settings.nav, main.activeFocusItem), "the focus stays in the menu")
                  test.opener = main.activeFocusItem
                  const rows = test.settings.accountList.children.filter(c => c.optionsButton !== undefined)
                  test.click(rows[0])
                  check(test.stack.busy, "the account page animates in")
              }, layout: false },
            { what: "the account row opens its page on top", until: () => !test.stack.busy,
              then: () => {
                  check(test.stack.depth === 2, "two pages, got " + test.stack.depth)
                  check(test.settings.pages.accountPage.visible && test.stack.currentItem.x === 0, "the account page is in place")
                  check(test.stack.holds(test.stack.currentItem, main.activeFocusItem), "the focus moves into the account page")
                  test.click(test.find(test.settings.pages.accountPage, "Accounts"))
                  check(test.stack.busy, "back animates")
              }, layout: false },
            { what: "Back returns to the account list", until: () => !test.stack.busy,
              then: () => {
                  check(test.stack.depth === 1 && test.settings.accountList.visible, "the account list is back")
                  check(!test.settings.pages.accountPage.visible, "the account page is hidden")
                  check(main.activeFocusItem === test.opener, "the focus returns to the control that had it")
                  test.click(test.find(test.settings.nav, "Appearance"))
                  check(test.stack.busy && !test.stack.forward, "Appearance comes from above")
              }, layout: false },
            { what: "Appearance is back", until: () => !test.stack.busy,
              then: () => test.click(test.find(test.settings.pages.motionControl, "Reduced")) },
            { what: "reduced motion applies", until: () => Theme.motionScale === 0,
              then: () => {
                  test.click(test.find(test.settings.nav, "Notifications"))
                  check(test.stack.busy && test.stack.offset === 0, "reduced motion crossfades and does not move the page")
              }, layout: false },
            { what: "Notifications shows", until: () => !test.stack.busy && test.stack.currentItem.opacity === 1,
              then: () => {
                  check(test.stack.depth === 1 && !test.settings.themeControl.visible, "Notifications is the one page")
                  test.settings.appearance.motion = "system"
              } },
        ]
    }
}
