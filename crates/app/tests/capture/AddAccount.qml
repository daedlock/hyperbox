import QtQuick
import Hyperbox
import Hyperbox.Ui

// Capture driver for account setup (HB-249; artboards SetupChooser, SetupAddress; HB-225:
// SetupMicrosoft; HB-190: SetupCalendar; ImapCustom, ImapLimits): the out file's name picks the
// state.
//   hyperbox-capture file://$PWD/crates/app/tests/capture/AddAccount.qml /tmp/setup/<board>-<state>-dark.png 1280 800 dark
// States: SetupChooser-first, -adding, -hover, -pressed, -focus, -addingFocus; SetupAddress-empty,
// -typed, -hover, -pressed, -focus, -invalid, -looking, -fastmail, -fastmailHover, -icloud,
// -yahoo, -google, -microsoft, -unverified, -notFound, -connecting, -failed, -done;
// ImapCustom-manual, ImapLimits-limits; microsoft-waiting, microsoft-done; calendar-notFound,
// calendar-checking, calendar-notCalendar, calendar-otherHost, calendar-password. The demo
// service: no network; lookup, check and calendar answers are sent as AccountSetup's signals.
Item {
    id: test
    property bool busy: true
    width: 1280
    height: 800

    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    // The state; a theme at the end of the name ("-dark", "-light") and a size are not part of it.
    readonly property string scenario: out.replace(/^.*\//, "").replace(/\.png$/, "").replace(/-(dark|light)$/, "").replace(/-\d+x\d+$/, "")

    AddAccount {
        id: flow
        anchors.fill: parent
        firstRun: !test.scenario.startsWith("SetupChooser-adding")
    }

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
    // A custom domain on Fastmail, found by its mail server records (SetupAddress fastmail).
    function fastmail() {
        flow.pick("other")
        flow.address = "lina@north.example"
        AccountSetup.found(found("lina@north.example", {
            known: "fastmail", name: "Fastmail", source: "preset", verified: true, profile: "fastmail",
            calendar: true, calendar_host: "caldav.fastmail.com",
            help: { app_password: "https://www.fastmail.help/hc/en-us/articles/360058752854-App-passwords", settings: null, plans: null },
            settings: { imap: server("imap.fastmail.com", 993), smtp: server("smtp.fastmail.com", 465), user: "lina@north.example", sent_copy: true }
        }))
    }
    // The mail check passed: the calendar check starts.
    function mailChecked() {
        AccountSetup.checked(JSON.stringify({ ok: true, can_move: true, has_archive: true,
            settings: { imap: flow.settings().imap, smtp: flow.settings().smtp, user: flow.address, sent_copy: true } }))
    }
    // A provider with no profile (north.example), its servers confirmed and checked.
    function north() {
        flow.pick("other")
        flow.address = "you@north.example"
        AccountSetup.found(found("you@north.example", {}))
        flow.confirmed = true
        flow.password = "abcdabcdabcdabcd"
        mailChecked()
    }
    function calendarAnswer(json) {
        AccountSetup.calendarFound(JSON.stringify(json))
    }

    function setUp() {
        switch (scenario) {
        case "SetupChooser-hover": flow.otherButton.forceState = "hover"; break
        case "SetupChooser-pressed": flow.microsoftButton.forceState = "active"; break
        case "SetupChooser-focus": flow.otherButton.forceState = "focus"; break
        case "SetupChooser-addingFocus": flow.backButton.forceState = "focus"; break
        case "SetupAddress-empty":
            flow.pick("other")
            break
        case "SetupAddress-typed":
        case "SetupAddress-hover":
        case "SetupAddress-pressed":
        case "SetupAddress-focus":
            flow.pick("other")
            flow.address = "lina@north.example"
            flow.primaryButton.forceState = { "SetupAddress-hover": "hover", "SetupAddress-pressed": "active", "SetupAddress-focus": "focus" }[scenario] ?? ""
            break
        case "SetupAddress-invalid":
            flow.pick("other")
            flow.address = "lina@north"
            flow.find()
            break
        case "SetupAddress-looking":
            flow.pick("other")
            flow.address = "lina@north.example"
            flow.busy = "finding"
            flow.lookingShown = true
            break
        case "SetupAddress-fastmail":
            fastmail()
            break
        case "SetupAddress-fastmailHover":
            fastmail()
            flow.password = "abcdabcdabcdabcd"
            flow.foundCard.headButton.forceState = "hover"
            break
        case "SetupAddress-icloud":
        case "SetupAddress-yahoo":
            // The demo finds both by domain.
            flow.pick("other")
            flow.address = scenario === "SetupAddress-icloud" ? "me@icloud.com" : "me@yahoo.com"
            flow.find()
            break
        case "SetupAddress-google":
            flow.pick("other")
            flow.address = "sam@studio.example"
            AccountSetup.found(found("sam@studio.example", { known: "gmail", name: "Gmail", source: "preset", verified: true, profile: "google" }))
            break
        case "SetupAddress-microsoft":
            flow.pick("other")
            flow.address = "sam@work.example.com"
            AccountSetup.found(found("sam@work.example.com", { known: "microsoft365", name: "Microsoft 365", source: "preset", verified: true, profile: "microsoft" }))
            break
        case "SetupAddress-unverified":
            flow.pick("other")
            flow.address = "lina@north.example"
            AccountSetup.found(found("lina@north.example", {}))
            break
        case "SetupAddress-notFound":
            flow.pick("other")
            flow.address = "lina@north.example"
            flow.find()
            break
        case "SetupAddress-connecting":
            fastmail()
            flow.password = "abcdabcdabcdabcd"
            flow.busy = "smtp"
            break
        case "SetupAddress-failed":
            fastmail()
            flow.password = "abcdabcdabcdabcd"
            AccountSetup.checked(JSON.stringify({ ok: false, side: "imap", kind: "password" }))
            break
        case "SetupAddress-done":
            fastmail()
            flow.password = "abcdabcdabcdabcd"
            flow.calendar = { calendars: [{ name: "Personal" }, { name: "Family" }, { name: "Team" }, { name: "Birthdays" }] }
            flow.connected = true
            break
        case "ImapCustom-manual":
            flow.pick("other")
            flow.address = "lina@north.example"
            flow.find()
            break
        case "ImapLimits-limits":
            flow.pick("other")
            flow.address = "lina@north.example"
            AccountSetup.found(found("lina@north.example", {}))
            flow.confirmed = true
            flow.password = "abcdabcdabcdabcd"
            AccountSetup.checked(JSON.stringify({ ok: true, can_move: false, has_archive: true, settings: flow.settings() }))
            break
        case "calendar-password":
            fastmail()
            flow.password = "abcdabcdabcdabcd"
            mailChecked()
            calendarAnswer({ ok: false, kind: "password" })
            flow.calendarPassword = "wxyzwxyzwxyzwxyz"
            break
        case "calendar-notFound":
            north()
            calendarAnswer({ ok: false, kind: "not_found" })
            break
        case "calendar-checking":
            north()
            calendarAnswer({ ok: false, kind: "not_found" })
            flow.calendarUrl = "https://dav.north.example/"
            flow.findCalendar(flow.calendarUrl, false)
            break
        case "calendar-notCalendar":
            north()
            calendarAnswer({ ok: false, kind: "not_found" })
            flow.calendarUrl = "https://www.north.example/"
            flow.findCalendar(flow.calendarUrl, false)
            calendarAnswer({ ok: false, kind: "not_calendar", host: "www.north.example" })
            break
        case "calendar-otherHost":
            north()
            calendarAnswer({ ok: false, kind: "other_host", host: "dav.hosting.example", url: "https://dav.hosting.example/" })
            break
        // The browser steps without a browser: the sign-in's answers are set as it gives them.
        case "microsoft-waiting":
            flow.profile = "microsoft"
            flow.googleUrl = "https://login.microsoftonline.com/common/oauth2/v2.0/authorize"
            flow.step = "microsoft"
            break
        case "microsoft-done":
            flow.profile = "microsoft"
            flow.microsoftSignedIn = { address: "you@work.example.com", mail: "outlook.office365.com", sending: "smtp.office365.com" }
            flow.step = "microsoftConfirm"
            break
        }
    }
    // After the lookup answers (demo) or the first state: the second part of a state.
    function then() {
        switch (scenario) {
        case "SetupAddress-icloud":
        case "SetupAddress-yahoo":
            flow.password = "abcdabcdabcdabcd"
            break
        case "ImapCustom-manual":
            flow.primary() // Type settings
            break
        }
    }

    // The card is ready after its first layout; fades still run at motion scale 0 (100 ms).
    Timer {
        running: true
        interval: 200
        onTriggered: {
            test.setUp()
            second.start()
        }
    }
    Timer {
        id: second
        interval: 300
        onTriggered: {
            test.then()
            done.start()
        }
    }
    Timer {
        id: done
        interval: 400
        onTriggered: test.busy = false
    }
}
