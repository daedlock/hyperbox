// env: HYPERBOX_DEMO_STATE=fix-fastmail
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Run by crates/app/tests/qml.rs (artboard FixFastmailPlan). The demo's Fastmail account
// is a password account whose server refuses the app password: its first sync and the first new
// password fail, the second password works (service/staged.rs, `fix-fastmail`). Real clicks on
// the banner's Fix, Open Fastmail plans, Sign in again, Sign in (twice) and Cancel, on the real
// MailService: the banner names the cause, the page shows the card with every service paused,
// the plans page from the profile opens, a refused password says so in the field, and a working
// one syncs ("Fastmail is syncing again").
Item {
    id: test
    readonly property bool busy: driver.busy
    property var opened: []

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
        check(item !== null && item.visible && item.enabled, "clickable: " + (item ? item.text : "null"))
        if (!item) return
        Scroll.reveal(item)
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function type(text) {
        for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1)
    }
    function fastmail() {
        return JSON.parse(MailService.accountStatesJson).find(a => a.fix === "fastmailPlan") ?? null
    }
    TestEvent { id: events }

    Main { id: main }

    readonly property var shell: main.contentItem.children[0].children.find(c => c.item && c.item.compose)?.item ?? null
    readonly property var settings: main.contentItem.children[0].children.find(c => c.item && c.item.removeDialog)?.item ?? null
    readonly property var pages: settings ? settings.pages : null
    readonly property var page: pages ? pages.accountPage : null
    readonly property var card: page ? page.fixCard : null
    readonly property var banner: shell ? test.findBy(shell, c => c.actionClicked !== undefined && c.secondaryAction !== undefined) : null

    StepDriver {
        id: driver
        windows: [main]
        timeout: 8000
        steps: [
            { what: "the refused password shows in the banner", until: () => test.shell !== null && main.visible && test.fastmail() !== null
                  && test.shell.problem?.fix === "fastmailPlan" && test.banner?.visible,
              then: () => {
                  check(test.banner.text === "Fastmail stopped syncing. Your plan may not allow mail apps.", "the banner names the cause, got " + test.banner.text)
                  check(test.banner.tone === "danger" && test.banner.primary, "a danger banner with a primary action")
                  check(test.shell.fixStatus === "Fastmail: password not accepted", "the footer, got " + test.shell.fixStatus)
                  check(test.shell.sidebarAccounts.find(a => a.name === "Fastmail")?.health === "signIn", "the rail mark has its badge")
                  test.click(test.find(test.banner, "Fix"))
              } },
            { what: "Fix opens the account page with the focus on the card", until: () => test.page?.visible && test.card?.visible && test.card.actionButton(0)?.activeFocus,
              then: () => {
                  check(test.card.title === "Your plan may not allow mail apps", "the card's title, got " + test.card.title)
                  const services = test.page.services.services
                  check(services.length === 2 && services.every(s => s.state === "paused" && s.detail === "paused until you sign in"),
                        "every service is paused: " + JSON.stringify(services))
                  test.pages.openUrl = url => test.opened.push(url)
                  test.click(test.card.headButton)
              } },
            { what: "Open Fastmail plans opens the profile's page", until: () => test.opened.length === 1,
              then: () => {
                  check(test.opened[0] === "https://www.fastmail.com/pricing/", "the plans page, got " + test.opened[0])
                  test.click(test.card.actionButton(0))
              } },
            { what: "Sign in again opens the password field in the card", until: () => test.page.passwordField.visible && test.page.passwordField.input.activeFocus,
              then: () => {
                  check(test.card.actionButton(0).text === "Sign in" && test.card.actionButton(1).text === "Cancel", "Sign in and Cancel")
                  test.click(test.card.actionButton(1))
              } },
            { what: "Cancel closes the field", until: () => !test.page.passwordField.visible && test.card.actionButton(0).activeFocus,
              then: () => test.click(test.card.actionButton(0)) },
            { what: "the field opens again", until: () => test.page.passwordField.input.activeFocus,
              then: () => {
                  test.type("wrong-password")
                  test.click(test.card.actionButton(0))
                  check(test.card.actionButton(0).loading && test.page.passwordField.readOnly, "Sign in runs; the field is read-only")
              } },
            { what: "the refused password says so in the field", until: () => test.page.fixStep === "refused",
              then: () => {
                  check(test.page.passwordField.error === "Fastmail did not accept it. Check your plan, or make a new app password.",
                        "the field's error, got " + test.page.passwordField.error)
                  check(test.fastmail() !== null, "the account still needs the card")
                  events.keyClick(Qt.Key_A, Qt.ControlModifier, -1)
                  test.type("abcd-efgh-ijkl-mnop")
                  check(test.page.passwordField.error === "", "typing clears the error")
                  test.click(test.card.actionButton(0))
              } },
            { what: "the new password syncs", until: () => test.pages.toast.message === "Fastmail is syncing again" && test.fastmail() === null,
              then: () => {
                  check(!test.card.visible, "the card goes")
                  check(test.pages.health(test.page.account.id)[0] !== "error", "the account row is not an error")
              } },
        ]
    }
}
