import QtQuick
import Hyperbox
import Hyperbox.Ui

// Frame capture of the Add account transitions on one page (artboard MailOnboard: the words and
// the slot cross-fade, the scene stays). The out file's name picks the scene:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/AddAccountMotion.qml <dir>/<scene>-<theme>.png 1280 800 <theme>
// Scenes: T1 (chooser to the address), T2 (Back), T4 (looking), T5 (Fastmail found after the
// checks: the password), T5g (Google found before delay-spinner), T6 (the checks end with a
// refused app password), T7 (the checks end, Connected holds), T1w (Type settings: the scene
// moves to compact, 200 to 120 px), G1 (back from the Google sign-in: Continue in your browser to
// Getting your mail, the cube from waiting to the fast stream), T8 (Back from server settings: the scene
// grows back to 200 px with the swap), R1 and R5 (T1 and T5 with reduced motion). The start state
// is set with motion off; the change runs at motion scale 1 (R*: 0). Frames:
// <dir>/<scene>-<theme>/f<NNN>-<ms>.png every 16 ms, named by the time since the change.
Item {
    id: test
    property bool busy: true
    width: 1280
    height: 800

    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    readonly property string scene: out.replace(/^.*\//, "").replace(/\.png$/, "").replace(/-(dark|light)$/, "")
    readonly property string dir: out.replace(/\.png$/, "")
    readonly property bool reduced: scene.startsWith("R")

    AddAccount { id: flow; anchors.fill: parent }

    function server(host, port) { return { host: host, port: port, security: "tls" } }
    function found(address, extra) {
        const domain = address.slice(address.indexOf("@") + 1)
        return JSON.stringify(Object.assign({
            address: address, duplicate: false, known: "", name: domain, source: "autoconfig",
            from: "mx", verified: false, calendar: false, calendar_host: null, profile: "generic", fallback_user: null,
            help: { app_password: null, settings: null, plans: null },
            settings: { imap: server("mail." + domain, 993), smtp: server("mail." + domain, 465), user: address, sent_copy: true }
        }, extra))
    }
    function fastmail() {
        return found("lina@north.example", {
            known: "fastmail", name: "Fastmail", source: "preset", verified: true, profile: "fastmail",
            calendar: true, calendar_host: "caldav.fastmail.com",
            settings: { imap: server("imap.fastmail.com", 993), smtp: server("smtp.fastmail.com", 465), user: "lina@north.example", sent_copy: true }
        })
    }
    function address(text) {
        flow.pick("other")
        flow.address = text
    }

    // The start state, with motion off.
    function before() {
        Theme.motionScale = 0
        switch (scene) {
        case "T2": address(""); break
        case "T4": address("lina@north.example"); break
        case "T5":
        case "R5":
            address("lina@north.example")
            flow.busy = "finding"
            flow.lookingShown = true
            flow.lookingSince = Date.now() - Theme.timing.minSpinner
            break
        case "T5g": address("sam@studio.example"); break
        case "T6":
        case "T7":
            address("lina@north.example")
            AccountSetup.found(fastmail())
            flow.password = "abcdabcdabcdabcd"
            flow.busy = "smtp"
            break
        case "T1w":
            address("lina@north.example")
            flow.find() // the demo finds nothing: No settings found
            break
        case "G1":
            flow.googleFrom = "welcome"
            flow.step = "google"
            break
        case "T8":
            address("lina@north.example")
            flow.find() // the demo finds nothing: No settings found
            toManual.start()
            break
        }
    }
    Timer { id: toManual; interval: 200; onTriggered: flow.primary() }
    // The change, with motion on (reduced: off).
    function change() {
        Theme.motionScale = reduced ? 0 : 1
        switch (scene) {
        case "T1":
        case "R1": flow.pick("other"); break
        case "T2": flow.back(); break
        case "T4":
        case "T5g": flow.busy = "finding"; break
        case "T5":
        case "R5": AccountSetup.found(fastmail()); break
        case "T6": AccountSetup.checked(JSON.stringify({ ok: false, side: "imap", kind: "password" })); break
        case "T7": AccountSetup.checked(JSON.stringify({ ok: true, can_move: true, has_archive: true, settings: flow.settings() })); break
        case "T1w": flow.primary(); break
        case "T8": flow.back(); break
        case "G1": MailService.googleSignIn(-1, "done", "sam@example.com added.", "", ""); break
        }
    }
    // Later answers: Google before delay-spinner; the calendar check and the save end.
    Timer {
        id: later
        interval: test.scene === "T5g" ? 150 : 300
        onTriggered: {
            if (test.scene === "T5g") {
                AccountSetup.found(test.found("sam@studio.example", { known: "gmail", name: "Gmail", source: "preset", verified: true, profile: "google" }))
            } else if (test.scene === "T7") {
                flow.calendar = { calendars: [{ name: "Personal" }, { name: "Family" }, { name: "Team" }, { name: "Birthdays" }] }
                AccountSetup.saved(JSON.stringify({ ok: true, name: "Fastmail", tone: 2 }))
            }
        }
    }

    property double t0: 0
    property int n: 0
    readonly property int length: scene === "T7" ? 1100 : scene === "T4" || scene === "T1w" || scene === "G1" || scene === "T8" ? 700 : 520
    Timer {
        id: shoot
        interval: 16
        repeat: true
        onTriggered: {
            const ms = Date.now() - test.t0
            if (ms > test.length) {
                stop()
                done.start()
                return
            }
            const name = test.dir + "/f" + String(test.n++).padStart(3, "0") + "-" + String(ms).padStart(4, "0") + ".png"
            flow.grabToImage(r => r.saveToFile(name))
        }
    }
    // The last grabs finish saving before the capture ends.
    Timer { id: done; interval: 500; onTriggered: test.busy = false }
    Timer {
        running: true
        interval: 300
        onTriggered: {
            test.before()
            settle.start()
        }
    }
    Timer {
        id: settle
        interval: 500
        onTriggered: {
            test.t0 = Date.now()
            test.change()
            if (test.scene === "T5g" || test.scene === "T7") later.start()
            shoot.start()
        }
    }
}
