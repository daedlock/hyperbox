// nightly
// serial
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. How fast booking opens: from the click to the first frame that
// shows the page, for Settings › Booking (the booking settings, made when it opens) and for each
// step of the setup; each is measured 5 times and the median must be under 50 ms. And the local
// copy is read once per change: one JSON.parse of the snapshot for every screen that shows it.
// The numbers print as info lines, which test runs hide; to see them:
//     QT_LOGGING_RULES=qml.info=true dbus-run-session --config-file=tools/dbus/session.conf -- \
//         env HYPERBOX_QML_SOURCE=1 target/debug/hyperbox-capture file://$PWD/crates/app/tests/qml/tst_BookingSpeed.qml /tmp/s.png 800 600
Item {
    id: test
    readonly property bool busy: driver.busy
    onBusyChanged: if (!busy) app.close()
    BookingHarness { id: app }
    readonly property var kit: app.kit
    function check(ok, what) { app.check(ok, what) }

    // A click and the first frame after it that shows what `shown` waits for.
    property real clickedAt: 0
    property var shown: null
    property var times: ({})
    function measure(name, item, until) {
        test.shown = until
        test.clickedAt = Date.now()
        app.click(item)
    }
    property string measuring: ""
    Connections {
        target: app.main
        function onFrameSwapped() {
            if (!test.shown || !test.shown()) return
            const list = test.times[test.measuring] ?? []
            list.push(Date.now() - test.clickedAt)
            test.times[test.measuring] = list
            test.shown = null
        }
    }
    function median(list) { const s = list.slice().sort((a, b) => a - b); return s[Math.floor(s.length / 2)] }
    function report() {
        for (const name of Object.keys(times)) {
            console.info("speed: " + name + " " + times[name].join(" ") + " ms, median " + median(times[name]) + " ms")
            check(median(times[name]) < 50, name + " opens in under 50 ms: median " + median(times[name]) + " ms")
        }
    }
    function nav(name) {
        const list = app.find(i => i.sectionActivated !== undefined)
        return list ? app.findIn(list, i => i.clicked !== undefined && i.text === name) : null
    }
    function waiting() { return test.shown === null }
    function setupStep() { return app.named("bookingSetup")?.step ?? 0 }

    // Snapshot changes and parses while booking shows.
    property int changes: 0
    Connections {
        target: Booking
        function onSnapshotJsonChanged() { test.changes++ }
    }

    readonly property var rounds: [0, 1, 2, 3, 4]
    property int round: 0
    StepDriver {
        id: driver
        windows: app.main ? [app.main] : []
        timeout: 8000
        steps: [
            { what: "the app is up", until: () => !!app.main && !!app.shell(), then: () => Booking.useDemo("on") },
            { what: "booking is on", until: () => kit.loaded && kit.turnedOn, then: () => app.main.showSettings() },
            { what: "Settings", until: () => !!test.nav(qsTr("Booking")) && app.settled(test.nav(qsTr("Booking"))) },
        ].concat(...test.rounds.map(() => [
            { what: "Appearance", then: () => app.click(test.nav(qsTr("Appearance"))) },
            { what: "Appearance shows", until: () => !app.named("bookingHub") && app.settled(test.nav(qsTr("Booking"))), then: () => {
                test.measuring = "Settings › Booking"
                test.measure("hub", test.nav(qsTr("Booking")), () => !!app.named("bookingHub") && !!app.named("bookingLinkState"))
              } },
            { what: "the booking settings show", until: () => test.waiting() }
        ])).concat([
            { what: "booking off", then: () => Booking.useDemo("off") },
            { what: "a setup", until: () => kit.loaded && !kit.turnedOn, then: () => Booking.call("setup", "{}") },
            { what: "the setup exists", until: () => !!kit.setup, then: () => app.main.openBookingAt("setup") },
            { what: "Resume", until: () => !!app.named("bookingContinueSetup") && app.settled(app.named("bookingContinueSetup")), then: () => {
                test.measuring = "the setup"
                test.measure("setup", app.named("bookingContinueSetup"), () => test.setupStep() === 1 && !!app.named("bookingSetupSlug"))
              } },
            { what: "step 1", until: () => test.waiting() && app.named("bookingSlugState")?.text === qsTr("Free") && app.settled(app.named("bookingSetupNext")) }
        ]).concat(...test.rounds.map(() => [
            { what: "step 1 to 2", then: () => {
                test.measuring = "setup step 1 → 2"
                test.measure("2", app.named("bookingSetupNext"), () => test.setupStep() === 2 && !!app.named("bookingCalendarsStep"))
              } },
            { what: "step 2", until: () => test.waiting() && app.settled(app.named("bookingSetupNext")), then: () => {
                test.measuring = "setup step 2 → 3"
                test.measure("3", app.named("bookingSetupNext"), () => test.setupStep() === 3 && !!app.named("bookingHoursStep"))
              } },
            { what: "step 3", until: () => test.waiting() && app.settled(app.named("bookingSetupBack")), then: () => {
                test.measuring = "setup step 3 → 2"
                test.measure("2", app.named("bookingSetupBack"), () => test.setupStep() === 2 && !!app.named("bookingCalendarsStep"))
              } },
            { what: "step 2 again", until: () => test.waiting() && app.settled(app.named("bookingSetupBack")), then: () => {
                test.measuring = "setup step 2 → 1"
                test.measure("1", app.named("bookingSetupBack"), () => test.setupStep() === 1 && !!app.named("bookingSetupSlug"))
              } },
            { what: "step 1 again", until: () => test.waiting() && app.named("bookingSlugState")?.text === qsTr("Free") && app.settled(app.named("bookingSetupNext")) }
        ])).concat([
            { what: "the numbers", then: () => {
                test.report()
                console.info("speed: snapshot changes " + test.changes)
                const stats = BookingKit.stats
                if (stats) {
                    console.info("speed: " + stats.parses + " parses for " + test.changes + " snapshot changes")
                    check(stats.parses <= test.changes + 1, "one parse per change: " + stats.parses + " for " + test.changes)
                }
              } }
        ])
    }
}
