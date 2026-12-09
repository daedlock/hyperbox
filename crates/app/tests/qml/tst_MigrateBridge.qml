// env: HYPERBOX_DATA_DIR=migrate-data
// env: HYPERBOX_IMPORT_HOME=crates/migrate/tests/fixtures/thunderbird
// env: HYPERBOX_IMPORT_PLATFORM=linux
import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The Migrate bridge on a real store of this test's own (a
// relative HYPERBOX_DATA_DIR is in the test's scratch folder; not the demo, which answers an
// empty list) with the Thunderbird fixture as the home it scans: `scanned` lists each profile
// with its accounts, and each account that Hyperbox can add carries the `found` answer that
// AddAccount.fill() takes.
Item {
    id: test
    readonly property bool busy: driver.busy

    property var apps: null

    function check(ok, what) {
        if (!ok) driver.fail(what)
    }
    function account(app, address) {
        return app.accounts.find(a => a.address === address)
    }

    Connections {
        target: Migrate
        function onScanned(json) { test.apps = JSON.parse(json) }
    }

    StepDriver {
        id: driver
        timeout: 20000
        steps: [
            {
                what: "the scan looks for other mail apps",
                then: () => Migrate.scan()
            },
            {
                what: "the scan answers with each profile and its accounts",
                until: () => test.apps !== null,
                then: () => {
                    const apps = test.apps
                    check(apps.length === 4, "the profiles: " + JSON.stringify(apps.map(a => a.name + "/" + a.profile_name)))
                    const tb = apps[0]
                    check(tb.app === "thunderbird" && tb.name === "Thunderbird" && tb.profile_name === "default-release",
                          "the first profile: " + JSON.stringify(tb))

                    const ana = test.account(tb, "ana@example.com")
                    check(ana.kind === "imap" && ana.sign_in === "password" && !ana.needs_check && !ana.added,
                          "ana: " + JSON.stringify(ana))
                    check(ana.label === "Work mail" && ana.name === "Ana Lima", "ana's names: " + JSON.stringify(ana))
                    const s = ana.found.settings
                    check(s.imap.host === "imap.example.com" && s.imap.port === 993 && s.imap.security === "tls"
                          && s.smtp.security === "starttls" && s.user === "ana@example.com",
                          "ana's settings: " + JSON.stringify(s))
                    check(ana.found.verified === true && ana.found.duplicate === false && ana.found.address === "ana@example.com",
                          "ana's found: " + JSON.stringify(ana.found))

                    const carla = test.account(tb, "carla@example.net")
                    check(carla.kind === "google" && carla.sign_in === "oauth" && carla.found.profile === "google",
                          "carla: " + JSON.stringify(carla))

                    const bruno = test.account(tb, "bruno@example.org")
                    check(bruno.kind === "pop" && bruno.found === null, "bruno: " + JSON.stringify(bruno))

                    const dev = test.account(tb, "dev@example.net")
                    check(dev.needs_check && dev.found.settings.imap.security === "tls", "dev: " + JSON.stringify(dev))

                    const flatpak = apps[2]
                    const femi = test.account(flatpak, "femi@example.org")
                    check(femi && femi.found.settings.imap.security === "starttls" && femi.found.settings.imap.port === 143,
                          "femi: " + JSON.stringify(femi))

                    const eva = apps[3].accounts[0]
                    check(apps[3].app === "betterbird" && eva.kind === "microsoft" && eva.found.profile === "microsoft",
                          "eva: " + JSON.stringify(eva))
                }
            }
        ]
    }
}
