// env: HYPERBOX_DEMO_STATE=fix-outlook
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Run by crates/app/tests/qml.rs (artboard FixOutlookImap). The demo's third account is an
// Outlook.com account whose sign-in Microsoft refuses for mail (`fix-outlook`, service/staged.rs).
// Real clicks on the banner's Fix, Open Outlook settings, Sign in again, Open the browser again,
// Cancel and the account row's Fix. The sign-in in the browser is the page's seam: the clicks
// reach it with the account, and the steps Microsoft would report (browser, waiting, cancelled,
// refused, done) come as MailService's signals, so no browser opens. The refused answer turns
// the card into "IMAP is still off" with the focus on Sign in again.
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
    function outlook() {
        return JSON.parse(MailService.accountStatesJson).find(a => a.fix === "outlookImap") ?? null
    }
    function signIn(state, json) {
        MailService.microsoftSignIn(test.outlook().id, state, JSON.stringify(json))
    }
    property var reconnects: []
    property int cancels: 0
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
            { what: "the refused sign-in shows in the banner", until: () => test.shell !== null && main.visible && test.outlook() !== null
                  && test.shell.problem?.fix === "outlookImap" && test.banner?.visible,
              then: () => {
                  check(test.banner.text === "Outlook stopped syncing. IMAP may be off in Outlook settings.", "the banner names the cause, got " + test.banner.text)
                  check(test.shell.fixStatus === "Outlook: IMAP is off", "the footer, got " + test.shell.fixStatus)
                  check(test.shell.sidebarAccounts.find(a => a.name === "Outlook")?.health === "signIn", "the rail mark has its badge")
                  test.click(test.find(test.banner, "Fix"))
              } },
            { what: "Fix opens the page with the focus on Sign in again", until: () => test.page?.visible && test.card?.visible && test.card.actionButton(0)?.activeFocus,
              then: () => {
                  check(test.card.title === "Turn on IMAP in Outlook settings" && test.card.steps.length === 3, "the card's title and how-to")
                  check(test.card.actionButton(0).text === "Sign in again" && test.card.actionButton(0).variant === "primary", "Sign in again is primary")
                  const services = test.page.services.services
                  check(services[0].state === "paused" && services[0].detail === "paused: IMAP is off in Outlook", "only Mail is paused: " + JSON.stringify(services))
                  check(services[1].state === undefined && services[1].detail === "smtp-mail.outlook.com", "Sending works: " + JSON.stringify(services[1]))
                  test.pages.openUrl = url => test.opened.push(url)
                  test.pages.reconnectAccount = id => test.reconnects.push(id)
                  test.pages.cancelSignIn = () => test.cancels += 1
                  test.click(test.card.headButton)
              } },
            { what: "Open Outlook settings opens the profile's page", until: () => test.opened.length === 1,
              then: () => {
                  check(test.opened[0] === test.page.account.help.settings && test.opened[0].startsWith("https://support.microsoft.com/"),
                        "the settings page, got " + test.opened[0])
                  test.click(test.card.actionButton(0))
              } },
            { what: "Sign in again starts the sign-in of this account", until: () => test.reconnects.length === 1,
              then: () => {
                  check(test.reconnects[0] === test.outlook().id, "the account signs in again")
                  check(test.card.actionButton(0).loading, "Sign in again runs")
                  test.signIn("browser", { text: "", url: "https://login.example.com/authorize?x=1" })
                  test.signIn("waiting", { text: "Waiting for Microsoft…" })
              } },
            { what: "the card waits for Microsoft", until: () => test.card.waiting && test.card.actionButton(1)?.text === "Cancel",
              then: () => {
                  check(test.opened[1] === "https://login.example.com/authorize?x=1", "the browser opens the sign-in")
                  const row = test.findBy(test.page, c => c.title === "Sign-in" && c.description !== undefined)
                  check(row?.description === "Microsoft’s sign-in page is open in your browser. Sign in there, then come back here.", "the row says where to sign in")
                  check(test.card.actionButton(0).text === "Open the browser again", "Open the browser again")
                  test.click(test.card.actionButton(0))
              } },
            { what: "Open the browser again opens the same page", until: () => test.opened.length === 3,
              then: () => {
                  check(test.opened[2] === test.opened[1], "the same sign-in page")
                  test.click(test.card.actionButton(1))
              } },
            { what: "Cancel ends the sign-in", until: () => test.cancels === 1,
              then: () => test.signIn("cancelled", { text: "" }) },
            { what: "the card is back", until: () => !test.card.waiting && test.card.actionButton(0)?.text === "Sign in again" && !test.card.actionButton(0).loading,
              then: () => test.click(test.card.actionButton(0)) },
            { what: "a second sign-in starts", until: () => test.reconnects.length === 2,
              then: () => test.signIn("refused", { text: "" }) },
            { what: "a refused sign-in says IMAP is still off", until: () => test.card.title === "IMAP is still off" && test.card.actionButton(0)?.activeFocus,
              then: () => {
                  check(test.card.tone === "danger" && test.card.icon === "alert", "the head is the result")
                  check(test.card.subtitle === "Outlook can take a few minutes to turn it on. Wait, then sign in again.", "when to try again")
                  check(!test.pages.toast.visible, "no toast for a refused sign-in")
                  test.click(test.find(test.page, "Accounts"))
              } },
            { what: "the account row says the cause and offers Fix", until: () => test.pages.accountList.visible,
              then: () => {
                  const row = test.findBy(test.pages.accountList, c => c.objectName === "accountRow" && c.title === "Outlook")
                  check(row && row.status === "danger" && row.description.startsWith("IMAP is off · ") && row.action === "Fix", "the row: " + (row && row.description))
                  test.click(test.find(row, "Fix Outlook"))
              } },
            { what: "the row's Fix opens the page with the focus on the card", until: () => test.page.visible && test.card.actionButton(0)?.activeFocus,
              then: () => {
                  test.click(test.card.actionButton(0))
                  test.signIn("done", { text: "Outlook is syncing again" })
              } },
            { what: "a working sign-in says so", until: () => test.pages.toast.message === "Outlook is syncing again",
              then: () => check(test.reconnects.length === 3, "the third sign-in") },
        ]
    }
}
