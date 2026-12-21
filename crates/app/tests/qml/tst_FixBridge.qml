// env: HYPERBOX_DEMO_STATE=fix-bridge
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Run by crates/app/tests/qml.rs (artboards FixBridgeCert, AccountProvider proton). The
// demo's third account is a Proton account on Proton Mail Bridge whose Bridge shows a new
// certificate (`Blocked::TrustChanged`): its first sync is blocked, and "Trust the new
// certificate" syncs it (service/staged.rs, `fix-bridge`). Real clicks on the banner's Review,
// Details, Do not trust, Open Bridge, the account row's Review and Trust the new certificate, on
// the real MailService and engine: the banner and the page name the cause, both certificates
// show, Do not trust keeps the block (the banner goes, the rail badge and the row stay), Open
// Bridge reaches the launcher, Trust waits until the certificate is read, a `changed` answer
// (Bridge refused another certificate since) reads it again, Trust sends the certificate the
// card shows, and the trust syncs ("Proton is syncing again").
Item {
    id: test
    readonly property bool busy: driver.busy
    property int bridgeOpened: 0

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
    function proton() {
        return JSON.parse(MailService.accountStatesJson).find(a => a.name === "Proton") ?? null
    }
    TestEvent { id: events }
    SignalSpy { id: trusts; target: test.page; signalName: "trustCertificate" }

    Main { id: main }

    readonly property var shell: main.contentItem.children[0].children.find(c => c.item && c.item.compose)?.item ?? null
    readonly property var settings: main.contentItem.children[0].children.find(c => c.item && c.item.removeDialog)?.item ?? null
    readonly property var pages: settings ? settings.pages : null
    readonly property var page: pages ? pages.accountPage : null
    readonly property var card: page ? page.bridgeCard : null
    readonly property var banner: shell ? test.findBy(shell, c => c.actionClicked !== undefined && c.secondaryAction !== undefined) : null
    readonly property string was: "B4:2E:91:7C:0A:5F:D3:68\n1E:C2:4B:90:77:AF:13:E5\n6D:08:F1:3A:9C:52:BE:04\n27:D9:6A:81:F0:3C:E7:22"
    readonly property string now: "1A:C7:30:9E:F4:62:0B:D8\n55:E1:7A:2C:94:3F:B6:08\nE9:41:7D:C3:12:A6:58:FB\n0E:93:2D:74:C8:61:BF:35"

    StepDriver {
        id: driver
        windows: [main]
        timeout: 8000
        steps: [
            { what: "the new certificate shows in the banner", until: () => test.shell !== null && main.visible && test.proton()?.fix === "bridgeCert"
                  && test.shell.problem?.fix === "bridgeCert" && test.banner?.visible,
              then: () => {
                  check(test.banner.text === "Proton stopped syncing: Bridge has a new certificate.", "the banner, got " + test.banner.text)
                  check(test.banner.tone === "danger" && test.banner.primary, "a danger banner with a primary action")
                  check(test.shell.fixStatus === "Proton: Bridge certificate changed", "the footer, got " + test.shell.fixStatus)
                  check(test.shell.sidebarAccounts.find(a => a.name === "Proton")?.health === "cert", "the rail mark has the certificate badge")
                  check(test.proton().blocked.mail?.reason === "trustChanged", "the engine blocked the mail")
                  test.click(test.find(test.banner, "Review"))
              } },
            { what: "Review opens the page with the focus on the trust", until: () => test.page?.visible && test.card?.visible
                  && test.page.bridgeFacts !== null && test.card.actionButton(0)?.activeFocus,
              then: () => {
                  check(test.page.account.address === "me@proton.me" && test.page.providerName === "Proton Mail Bridge", "the header names Bridge")
                  const facts = test.card.facts
                  check(facts.length === 2 && facts[0].label === "Was" && facts[0].value === "valid from 2 Mar 2026" && facts[0].old,
                        "the old certificate, struck: " + JSON.stringify(facts))
                  check(facts[1].label === "Now" && facts[1].value === "valid from 18 Nov 2026 · 127.0.0.1", "the new one: " + JSON.stringify(facts[1]))
                  const labels = [0, 1, 2].map(i => test.card.actionButton(i)?.text)
                  check(JSON.stringify(labels) === JSON.stringify(["Trust the new certificate", "Open Bridge", "Do not trust"]), "the actions, got " + labels)
                  const services = test.page.services.services
                  check(services[0].state === "paused" && services[0].detail === "paused: Bridge certificate changed"
                        && services[1].state === "paused", "Mail and Sending are paused: " + JSON.stringify(services))
                  check(services[2].name === "Calendar" && services[2].state === "info"
                        && services[2].detail === "Proton does not share its calendar with mail apps", "the calendar row: " + JSON.stringify(services[2]))
                  test.click(test.card.detailsButton)
              } },
            { what: "Details shows both fingerprints", until: () => test.card.detailsOpen,
              then: () => {
                  const details = test.card.details
                  check(details[0].value === test.was && details[0].mono && details[0].old, "the old fingerprint: " + JSON.stringify(details[0]))
                  check(details[1].value === test.now && details[1].mono, "the new fingerprint: " + JSON.stringify(details[1]))
                  test.click(test.card.actionButton(2))
              } },
            { what: "Do not trust keeps the block", until: () => test.proton()?.declined === true && test.card.actionButton(0)?.activeFocus,
              then: () => {
                  check(test.proton().fix === "bridgeCert" && test.proton().blocked.mail !== undefined, "still blocked")
                  check(test.page.declined && test.card.actionButton(0).text === "Trust the new certificate" && test.card.actionButton(0).variant === "secondary",
                        "the trust stays offered, quieter")
                  check(test.card.actionButton(2) === null, "no second Do not trust")
                  check(test.page.services.services[0].detail === "paused: certificate not trusted", "the services say why")
                  check(!test.banner?.visible, "the banner goes")
                  check(test.shell.fixStatus === "Proton: paused", "the footer stays, got " + test.shell.fixStatus)
                  check(test.shell.sidebarAccounts.find(a => a.name === "Proton")?.health === "cert", "the rail badge stays")
                  test.pages.openBridge = () => test.bridgeOpened += 1
                  test.click(test.card.actionButton(1))
              } },
            { what: "Open Bridge reaches the launcher", until: () => test.bridgeOpened === 1,
              then: () => test.click(test.find(test.page, "Accounts")) },
            { what: "the account row stays, with Review", until: () => test.pages.accountList.visible,
              then: () => {
                  const row = test.findBy(test.pages.accountList, c => c.objectName === "accountRow" && c.title === "Proton")
                  check(row && row.status === "danger" && row.description.startsWith("Bridge certificate changed · ") && row.action === "Review", "the row: " + (row && row.description))
                  test.click(test.find(row, "Review Proton"))
              } },
            { what: "the row's Review opens the page with the focus on the trust", until: () => test.page.visible && test.card.actionButton(0)?.activeFocus,
              then: () => {
                  // Before the certificate is read, Trust has nothing to trust.
                  test.page.bridgeFacts = null
                  const trust = test.card.actionButton(0)
                  check(trust.text === "Trust the new certificate" && !trust.enabled, "Trust waits for the certificate")
                  check(trust.tooltip === "Hyperbox has not read the new certificate yet.", "the reason, got " + trust.tooltip)
                  Scroll.reveal(trust)
                  events.mouseClick(trust, trust.width / 2, trust.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
                  check(trusts.count === 0 && !trust.loading, "a click before the read trusts nothing")
                  // The backend's answer when Bridge refused another certificate since the read.
                  MailService.fixFinished(test.proton().id, "changed", "")
              } },
            { what: "a changed answer reads the certificate again, with the focus on the trust",
              until: () => test.page.bridgeFacts?.now && test.card.actionButton(0)?.enabled && test.card.actionButton(0).activeFocus,
              then: () => {
                  check(test.page.fixStep === "" && !test.page.bridgeFailed, "no failed card")
                  test.click(test.card.actionButton(0))
                  check(test.card.actionButton(0).loading, "the trust runs")
                  check(trusts.count === 1 && trusts.signalArguments[0][0] === test.page.bridgeFacts.now.fingerprint
                        && /^[0-9a-f]{64}$/.test(trusts.signalArguments[0][0]),
                        "Trust sends the certificate the card shows: " + JSON.stringify(trusts.signalArguments))
              } },
            { what: "the trusted Bridge syncs", until: () => test.pages.toast.message === "Proton is syncing again" && test.proton()?.fix === "",
              then: () => {
                  check(!test.card.visible && test.proton().declined === false, "the card goes")
                  const services = test.page.services.services
                  check(services[0].detail === "Bridge · 127.0.0.1:1143" && services[1].detail === "Bridge · 127.0.0.1:1025"
                        && services[2].state === "info", "Bridge's servers: " + JSON.stringify(services))
                  check(test.shell.sidebarAccounts.find(a => a.name === "Proton")?.health !== "cert", "the badge goes")
              } },
        ]
    }
}
