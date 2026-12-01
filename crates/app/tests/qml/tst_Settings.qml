import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Run by crates/app/tests/qml.rs. The real window in the demo: a real click on the rail's
// Settings button opens Settings, a click on "Light" changes the theme at once, a click on
// "Comfortable" changes the list's rows at once, the account
// options open the remove dialog, Cancel keeps the account, and Esc goes back to the mail. The
// mail's one-key shortcuts stay off while Settings shows.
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
    property int accounts: 0

    StepDriver {
        id: driver
        windows: [main]
        timeout: 3000
        steps: [
            { what: "the inbox loads", until: () => test.shell !== null && main.visible && JSON.parse(MailService.accountsJson).length > 0,
              then: () => {
                  test.accounts = JSON.parse(MailService.accountsJson).length
                  test.click(test.find(main.contentItem, "Settings"))
              } },
            // Settings fades in over the mail (render thread); the mail hides when the fade ends.
            { what: "the rail's Settings button opens Settings", until: () => test.settings !== null && test.settings.visible && test.settings.parent.opacity === 1,
              then: () => {
                  check(!test.shell.visible, "the mail is hidden")
                  check(test.settings.section === "Appearance", "Appearance opens first")
                  check(test.settings.themeControl.value === "system", "System is the default mode")
                  test.click(test.find(test.settings.themeControl, "Light"))
              } },
            // The default theme is Desktop: its light version (made by the engine) shows.
            { what: "Light applies at once", until: () => Theme.current === "system-light",
              then: () => {
                  check(test.settings.appearance.mode === "light", "the choice is kept")
                  // A mail shortcut does nothing in Settings.
                  const row = test.shell.listPane.currentIndex
                  main.requestActivate()
                  events.keyClick(Qt.Key_J, Qt.NoModifier, -1)
                  check(test.shell.listPane.currentIndex === row, "J does not move the hidden list")
                  check(test.settings.layoutControl.value === "classic", "Classic is the default layout")
                  check(!Theme.islands, "classic draws no islands")
                  test.click(test.find(test.settings.layoutControl, "Islands"))
              } },
            { what: "Islands applies at once", until: () => Theme.islands,
              then: () => {
                  check(test.settings.appearance.layout === "islands", "the layout is kept")
                  check(Theme.navGround === Theme.chrome, "the navigation sits on the chrome")
                  check(test.settings.densityControl.value === "compact", "Compact is the default density")
                  test.click(test.find(test.settings.densityControl, "Comfortable"))
              } },
            { what: "Comfortable applies at once", until: () => test.shell.density === "comfortable",
              then: () => {
                  check(test.settings.appearance.density === "comfortable", "the density is kept")
                  const top = test.shell.listPane.listView.itemAtIndex(0)
                  check(top && top.height === Theme.rowComfortable, "the rows are comfortable, got " + (top && top.height))
                  const dimSwitch = test.find(test.settings.pages, "Dim read threads")
                  check(dimSwitch && dimSwitch.checked && top.dimReadThreads, "read dimming starts on")
                  test.click(dimSwitch)
              } },
            { what: "read dimming turns off in the list", until: () => !test.shell.listPane.listView.itemAtIndex(0).dimReadThreads,
              then: () => {
                  check(!test.settings.appearance.dimReadThreads, "the appearance preference is off")
                  test.click(test.find(test.settings.pages, "Dim read threads"))
              } },
            { what: "read dimming turns back on", until: () => test.shell.listPane.listView.itemAtIndex(0).dimReadThreads,
              then: () => {
                  const stamp = test.find(test.settings.pages, "Relative timestamps")
                  check(stamp && stamp.checked && Format.relativeTimestamps, "relative timestamps default on")
                  test.click(stamp)
              } },
            { what: "absolute timestamps apply", until: () => !Format.relativeTimestamps,
              then: () => {
                  const row = test.shell.listPane.listView.itemAtIndex(0)
                  check(row.time === Format.mailTime(row.model.date), "list switched to absolute time")
                  test.click(test.find(test.settings.pages, "Relative timestamps"))
              } },
            { what: "relative timestamps apply", until: () => Format.relativeTimestamps,
              then: () => {
                  const row = test.shell.listPane.listView.itemAtIndex(0)
                  check(row.time === Format.displayTime(row.model.date) && row.time !== Format.mailTime(row.model.date), "list switched back to relative time")
                  test.click(test.find(test.settings.nav, "Accounts"))
              } },
            { what: "Accounts lists the accounts", until: () => test.settings.section === "Accounts" && test.settings.accountList.visible,
              then: () => {
                  const rows = test.settings.accountList.children.filter(c => c.optionsButton !== undefined)
                  check(rows.length === test.accounts, "one row per account, got " + rows.length)
                  test.click(rows[0].optionsButton)
              } },
            { what: "the account options open", until: () => test.settings.accountMenu.opened,
              then: () => test.click(test.find(test.settings.accountMenu.contentItem, "Remove account")) },
            { what: "Remove account opens the dialog", until: () => test.settings.removeDialog.opened,
              then: () => {
                  const name = JSON.parse(MailService.accountsJson)[0].name
                  check(test.settings.removeDialog.title === "Remove " + name + "?", "the dialog names the account, got " + test.settings.removeDialog.title)
                  test.click(test.find(test.settings.removeDialog.contentItem, "Cancel"))
              } },
            { what: "Cancel closes the dialog", until: () => test.settings && !test.settings.removeDialog.visible,
              then: () => {
                  check(JSON.parse(MailService.accountsJson).length === test.accounts, "the account stays")
                  // Back to the default, for the next test in the same settings folder.
                  test.settings.appearance.theme = "system"
                  test.settings.appearance.density = "compact"
                  test.settings.appearance.layout = "classic"
                  main.requestActivate()
                  events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
              } },
            { what: "Esc goes back to the mail", until: () => test.shell.visible && test.settings === null,
              then: () => test.shell.openAccountSettings(test.shell.accounts[0].id) },
            { what: "the sign-in shortcut opens the selected account",
              until: () => test.settings && test.settings.pages.accountPage.visible,
              then: () => {
                  const page = test.settings.pages.accountPage
                  check(page.account.id === test.shell.accounts[0].id, "the account that needs sign-in")
                  check(page.signInButton.visible, "Google sign-in is available")
                  const previousToast = test.settings.pages.toast.message
                  MailService.googleSignIn(-1, "failed", "New account sign-in failed", "", "")
                  check(test.settings.pages.toast.message === previousToast, "add-account handles its own sign-in")
                  test.click(test.find(test.settings.nav, "Back to mail"))
              } },
            { what: "Back to mail closes Settings", until: () => test.shell.visible && test.settings === null },
        ]
    }
}
