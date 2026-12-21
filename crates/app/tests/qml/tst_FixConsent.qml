// env: HYPERBOX_DEMO_STATE=fix-consent
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Run by crates/app/tests/qml.rs (artboard FixAdminConsent). The demo's Work account is
// a Microsoft 365 account whose mail waits for an approval (`Blocked::AdminConsent`): its first
// sync and the first Try again are blocked, the second Try again syncs (`fix-consent`,
// service/staged.rs). Real clicks on the banner's Fix, Copy link, Try again (twice) and Sign in
// again, on the real MailService and engine (Try again is `Engine::retry_service`). The link on
// the clipboard is the approval page the engine reported; a blocked answer turns the card into
// "Not approved yet" with the time; Sign in again starts this account's sign-in (the page's
// seam, so no browser opens).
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
    function work() {
        return JSON.parse(MailService.accountStatesJson).find(a => a.name === "Work") ?? null
    }
    property var reconnects: []
    property int copies: 0
    TextEdit { id: pasted; visible: false }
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
            { what: "the blocked mail shows in the banner", until: () => test.shell !== null && main.visible && test.work()?.fix === "adminConsent"
                  && test.shell.problem?.fix === "adminConsent" && test.banner?.visible,
              then: () => {
                  check(test.banner.text === "Work mail is paused. Hyperbox needs your approval or your admin’s.", "the banner, got " + test.banner.text)
                  check(test.shell.fixStatus === "Work: mail paused", "the footer, got " + test.shell.fixStatus)
                  check(test.work().blocked.mail?.reason === "adminConsent", "the engine blocked the mail")
                  test.click(test.find(test.banner, "Fix"))
              } },
            { what: "Fix opens the page with the focus on Try again", until: () => test.page?.visible && test.card?.visible && test.card.actionButton(0)?.activeFocus,
              then: () => {
                  check(test.card.title === "Approve Hyperbox again", "the card's title, got " + test.card.title)
                  check(test.card.actionButton(0).text === "Try again" && test.card.actionButton(1).text === "Sign in again", "Try again and Sign in again")
                  check(test.page.approvalLink.value === test.work().blocked.mail.help && test.page.approvalLink.value.indexOf("/adminconsent?client_id=") > 0,
                        "the approval link from the engine, got " + test.page.approvalLink.value)
                  const services = test.page.services.services
                  check(services[0].state === "paused" && services[0].detail === "paused until Hyperbox is approved", "Mail is paused: " + JSON.stringify(services[0]))
                  check(services[1].state === undefined, "only the blocked services are paused: " + JSON.stringify(services[1]))
                  test.page.approvalLink.copied.connect(() => test.copies += 1)
                  test.click(test.page.approvalLink.button)
                  // Read at once: "Copied" shows for duration-copied only.
                  check(test.page.approvalLink.button.text === "Copied", "the button says Copied, got " + test.page.approvalLink.button.text)
              } },
            { what: "Copy link puts the link on the clipboard", until: () => test.copies === 1,
              then: () => {
                  pasted.text = ""
                  pasted.paste()
                  check(pasted.text === test.page.approvalLink.value, "the clipboard has the link, got " + pasted.text)
                  test.click(test.card.actionButton(0))
                  check(test.card.actionButton(0).loading, "Try again runs")
              } },
            { what: "a blocked answer says it is not approved yet", until: () => test.page.fixStep === "refused" && test.card.actionButton(0)?.activeFocus,
              then: () => {
                  check(test.card.title === "Not approved yet" && test.card.tone === "danger", "the head is the result")
                  check(test.card.subtitle.startsWith("Checked at "), "when it was checked, got " + test.card.subtitle)
                  check(test.work()?.fix === "adminConsent", "the mail is still blocked")
                  test.pages.reconnectAccount = id => test.reconnects.push(id)
                  test.click(test.card.actionButton(1))
              } },
            { what: "Sign in again starts the sign-in of this account", until: () => test.reconnects.length === 1,
              then: () => {
                  check(test.reconnects[0] === test.work().id, "the account signs in again")
                  check(test.card.actionButton(1).loading, "Sign in again runs")
                  MailService.microsoftSignIn(test.work().id, "cancelled", "{}")
              } },
            { what: "the sign-in ends", until: () => !test.card.actionButton(1).loading,
              then: () => test.click(test.card.actionButton(0)) },
            { what: "the approved mail syncs", until: () => test.pages.toast.message === "Work mail is syncing again" && test.work()?.fix === "",
              then: () => check(!test.card.visible, "the card goes") },
        ]
    }
}
