// env: HYPERBOX_DATA_DIR=migrate-data
// env: HYPERBOX_IMPORT_HOME=crates/migrate/tests/fixtures/thunderbird
import QtQuick
import QtCore
import Hyperbox
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The Migrate bridge on a real store of this test's own (a
// relative HYPERBOX_DATA_DIR is in the test's scratch folder) with the Thunderbird fixture as
// the home it scans: the scan lists the app with its accounts and local mail, a count fills the
// messages, a run of the local mail and the signatures ends with `finished`, `local` shows the
// mail on this computer, a picked file that is not there gets a hint, and "Export everything"
// writes a new folder and answers `exported`.
Item {
    id: test
    readonly property bool busy: driver.busy

    property var apps: JSON.parse(Migrate.apps)
    property var run: JSON.parse(Migrate.run)
    property var local: JSON.parse(Migrate.local)
    property var exporting: JSON.parse(Migrate.exporting)
    property var thunderbird: apps.find(a => a.app === "thunderbird") ?? null
    property var finishedRun: null
    property var exportedAnswer: null
    property var inspectedAnswer: null
    readonly property url scratch: StandardPaths.writableLocation(StandardPaths.TempLocation)

    function check(ok, what) {
        if (!ok) driver.fail(what)
    }
    function store(label) {
        return thunderbird.local.find(s => s.label === label)
    }

    Connections {
        target: Migrate
        function onFinished(json) { test.finishedRun = JSON.parse(json) }
        function onExported(json) { test.exportedAnswer = JSON.parse(json) }
        function onInspected(json) { test.inspectedAnswer = JSON.parse(json) }
    }

    StepDriver {
        id: driver
        timeout: 20000
        steps: [
            {
                what: "the scan finds Thunderbird",
                then: () => Migrate.scan()
            },
            {
                what: "the scan lists its accounts, local mail and signatures",
                until: () => !Migrate.scanning && test.thunderbird !== null,
                then: () => {
                    const tb = test.thunderbird
                    check(tb.name === "Thunderbird", "the name: " + tb.name)
                    const ana = tb.accounts.find(a => a.address === "ana@example.com")
                    check(ana && ana.kind === "imap" && !ana.alreadyAdded, "ana: " + JSON.stringify(ana))
                    check(ana.request.settings.imap.host === "imap.example.com", "the request: " + JSON.stringify(ana.request))
                    check(test.store("Local Folders").messages === -1, "not counted yet")
                    check(tb.signatures.length >= 1, "the signatures")
                    Migrate.count(tb.id)
                }
            },
            {
                what: "the count fills the messages",
                until: () => !Migrate.counting && test.store("Local Folders").messages > 0,
                then: () => {
                    const space = JSON.parse(Migrate.space(JSON.stringify({
                        app: test.thunderbird.id, local: [test.store("Local Folders").key]
                    })))
                    check(space.needed === test.store("Local Folders").bytes, "space: " + JSON.stringify(space))
                    check(space.enough === (space.free >= space.needed * 1.1 + 200 * 1024 * 1024), "enough: " + JSON.stringify(space))
                    Migrate.start(JSON.stringify({
                        app: test.thunderbird.id,
                        local: test.thunderbird.local.map(s => s.key),
                        signatures: test.thunderbird.signatures.map(s => s.key)
                    }))
                }
            },
            {
                what: "the run ends with finished",
                until: () => test.finishedRun !== null,
                then: () => {
                    const done = test.finishedRun
                    check(done.state === "done", "the run: " + JSON.stringify(done))
                    check(done.added > 0 && done.done === done.total, "the counts: " + JSON.stringify(done))
                    check(test.run.state === "done", "run: " + Migrate.run)
                    check(done.signatures.skipped >= 1, "no account has the signatures' addresses yet")
                }
            },
            {
                what: "lastRun and local show the mail on this computer",
                until: () => Migrate.lastRun !== "null" && test.local.messages > 0,
                then: () => {
                    const last = JSON.parse(Migrate.lastRun)
                    check(last.app === "Thunderbird" && last.added === test.finishedRun.added, "lastRun: " + Migrate.lastRun)
                    check(test.local.messages === test.finishedRun.added, "local: " + Migrate.local)
                    check(test.local.bytes > 0 && test.local.folders > 0, "local: " + Migrate.local)
                    check(String(Migrate.problemsFolder()).startsWith("file://"), "problemsFolder: " + Migrate.problemsFolder())
                    Migrate.inspect(test.scratch + "/archive.pst")
                }
            },
            {
                what: "a picked file that is not there says what to do",
                until: () => test.inspectedAnswer !== null,
                then: () => {
                    const answer = test.inspectedAnswer
                    check(!answer.ok && answer.unsupported === "" && answer.hint.length > 0, "inspected: " + JSON.stringify(answer))
                    Migrate.exportEverything(test.scratch)
                    check(test.exporting.state === "running", "exporting: " + Migrate.exporting)
                }
            },
            {
                what: "Export everything writes a new folder",
                until: () => test.exportedAnswer !== null,
                then: () => {
                    const answer = test.exportedAnswer
                    check(answer.ok && answer.what === "everything", "exported: " + JSON.stringify(answer))
                    check(decodeURIComponent(answer.path).indexOf("/Hyperbox export ") > 0, "the folder: " + answer.path)
                    check(answer.count >= test.finishedRun.added, "the mail: " + JSON.stringify(answer))
                    check(test.exporting.state === "done" && test.exporting.path === answer.path, "exporting: " + Migrate.exporting)
                }
            }
        ]
    }
}
