// env: HYPERBOX_DEMO_STATE=fix-smtp
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs (HB-226; artboard FixSmtpOff). The demo's Work account is a
// Microsoft 365 account on IMAP and SMTP whose organization turned off SMTP: its messages go
// through Microsoft (`fix-smtp`, service/staged.rs). Nothing to fix: no banner, the account
// stays synced, and only the Sending row of its page says it. Real clicks on Settings,
// Accounts and the account's card.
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
    function find(item, text) {
        return findBy(item, c => c.clicked !== undefined && (c.text === text || c.Accessible.name === text))
    }
    function click(item) {
        check(item !== null && item.visible && item.enabled, "clickable: " + (item ? item.text : "null"))
        if (item) events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function work() {
        return JSON.parse(MailService.accountStatesJson).find(a => a.name === "Work") ?? null
    }
    TestEvent { id: events }

    Main { id: main }

    readonly property var shell: main.contentItem.children[0].children.find(c => c.item && c.item.compose)?.item ?? null
    readonly property var settings: main.contentItem.children[0].children.find(c => c.item && c.item.removeDialog)?.item ?? null
    readonly property var pages: settings ? settings.pages : null
    readonly property var page: pages ? pages.accountPage : null
    readonly property var banner: shell ? test.findBy(shell, c => c.actionClicked !== undefined && c.secondaryAction !== undefined) : null

    StepDriver {
        id: driver
        windows: [main]
        timeout: 8000
        steps: [
            { what: "Work syncs and sends through Microsoft", until: () => test.shell !== null && main.visible && test.work()?.state === "idle" && test.work().graphSend,
              then: () => {
                  check(test.work().fix === "" && Object.keys(test.work().blocked).length === 0, "nothing to fix: " + JSON.stringify(test.work()))
                  check(!test.banner?.visible, "no banner")
                  test.click(test.find(main.contentItem, "Settings"))
              } },
            { what: "Settings opens", until: () => test.settings?.visible,
              then: () => test.click(test.find(test.settings.nav, "Accounts")) },
            { what: "Accounts lists Work", until: () => test.pages.accountList.visible,
              then: () => {
                  const row = test.findBy(test.pages.accountList, c => c.optionsButton !== undefined && c.name === "Work")
                  check(row !== null, "a row for Work")
                  events.mouseClick(row, 120, row.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "the Sending row says it sends through Microsoft", until: () => test.page?.visible && test.page.services.visible,
              then: () => {
                  check(!test.page.fixCard.visible, "no card")
                  const services = test.page.services.services
                  check(services[0].name === "Mail" && services[0].state === undefined && services[0].detail === "outlook.office365.com", "Mail syncs: " + JSON.stringify(services[0]))
                  check(services[1].name === "Sending" && services[1].state === "info"
                        && services[1].detail === "through Microsoft: your organization turned off SMTP", "Sending is information: " + JSON.stringify(services[1]))
              } },
        ]
    }
}
