import QtQuick
import Hyperbox
import Hyperbox.Ui

// Capture driver for account setup on one page (artboard MailOnboard): the out file's name picks
// the state.
//   hyperbox-capture file://$PWD/crates/app/tests/capture/AddAccount.qml /tmp/setup/<state>-dark.png 1280 800 dark
// The artboard's screens: welcome, address, checking, password, wrong, manual, proton, confirm,
// calendar. The states with no screen of their own: adding (another account), invalid, looking,
// typed, icloud, gmail, google, microsoft, unverified, notFound, settings, failed, done, limits,
// bridgeLooking, bridgeOff, bridgePassword, trust, calendarNotFound, calendarChecking, calendarNotCalendar,
// calendarPassword, waiting, blocked, browserError, syncing, finished. The demo service: no
// network; lookup, check and calendar answers are sent as AccountSetup's signals.
// Gmail (artboards GmailConnect, GmailConnectThemes), named as the board's states: google,
// google-typed, google-workspace, another-ownapp, waiting-long, refused, refused-admin, denied,
// partial, app-password (the board's password), password-typed, password-wrong, password-short, no-2sv, no-2sv-limit,
// workspace-off, workspace-off-admin, gmail-calendar (the board's calendar),
// gmail-calendar-refused, gmail-calendar-refused-admin, gmail-calendar-connected, ownapp,
// ownapp-read, ownapp-read-steps, ownapp-bad, ownapp-web, ownapp-testing.
// A state that ends in "-off" runs with Hyperbox's own Google sign-in off, as the app ships until
// Google's security review ends: welcome-off, welcome-tip-off (the Gmail button's tooltip),
// google-off (the chooser's Gmail), google-typed-off, no-2sv-off, gmail-calendar-off.
Item {
    id: test
    property bool busy: true
    width: 1280
    height: 800

    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    // The state; a theme at the end of the name ("-dark", "-system-light") and a size are not part of it.
    readonly property string state: out.replace(/^.*\//, "").replace(/\.png$/, "").replace(/-(system-)?(dark|light)$/, "").replace(/-\d+x\d+$/, "")
    readonly property bool signInOff: state.endsWith("-off")
    readonly property string scenario: state.replace(/-off$/, "")

    AddAccount {
        id: flow
        anchors.fill: parent
        firstRun: test.scenario !== "adding"
        googleSignIn: !test.signInOff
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
    function other(address) {
        flow.pick("other")
        flow.address = address
    }
    // Fastmail, a known provider (MailOnboard password).
    function fastmail() {
        other("sam@example.net")
        AccountSetup.found(found("sam@example.net", {
            known: "fastmail", name: "Fastmail", source: "preset", from: "profile", verified: true, profile: "fastmail",
            calendar: true, calendar_host: "caldav.fastmail.com",
            help: { app_password: "https://www.fastmail.help/hc/en-us/articles/360058752854-App-passwords", settings: null, plans: null },
            settings: { imap: server("imap.fastmail.com", 993), smtp: server("smtp.fastmail.com", 465), user: "sam@example.net", sent_copy: true }
        }))
    }
    function proton() {
        other("lina@example.com")
        AccountSetup.found(found("lina@example.com", { known: "proton", name: "Proton Mail", source: "preset", from: "profile", verified: true, profile: "proton",
            settings: { imap: { host: "127.0.0.1", port: 1143, security: "starttls" }, smtp: { host: "127.0.0.1", port: 1025, security: "starttls" }, user: "lina@example.com", sent_copy: false } }))
    }
    // The mail check passed: the calendar check starts.
    function mailChecked() {
        AccountSetup.checked(JSON.stringify({ ok: true, can_move: true, has_archive: true,
            settings: { imap: flow.settings().imap, smtp: flow.settings().smtp, user: flow.address, sent_copy: true } }))
    }
    // A provider with no profile (north.example), its servers confirmed and checked.
    function north() {
        other("you@north.example")
        AccountSetup.found(found("you@north.example", {}))
        flow.confirmed = true
        flow.password = "abcdabcdabcdabcd"
        mailChecked()
    }
    function calendarAnswer(json) {
        AccountSetup.calendarFound(JSON.stringify(json))
    }
    // A Google address typed under Other provider: the Gmail page.
    function googleTyped(address) {
        other(address)
        AccountSetup.found(found(address, { known: "gmail", name: "Gmail", source: "preset", from: "profile", verified: true, profile: "google",
            settings: { imap: server("imap.gmail.com", 993), smtp: server("smtp.gmail.com", 465), user: address, sent_copy: false } }))
    }
    // A refusal page after Google's answer.
    function refusal(state, text, details) {
        flow.browserIssuer = "google"
        flow.googleFrom = "gmail"
        flow.step = "google"
        flow.googleAnswered(state, text, details)
    }
    // The app password saved the account: the calendar page.
    function appPasswordSaved(address, refusedBy) {
        googleTyped(address)
        flow.refusedBy = refusedBy
        flow.useAppPassword()
        flow.checkStep = "gmailPassword"
        AccountSetup.saved(JSON.stringify({ ok: true, id: 7, name: address, tone: 1 }))
    }
    readonly property string clientFile: "client_secret_802113947286-7fsk2la9qv0h3m5nb8c1.apps.googleusercontent.com.json"
    function ownApp(file) {
        flow.pick("google")
        flow.useOwnApp()
        flow.clientFile = file
    }

    function setUp() {
        switch (scenario) {
        case "address": flow.pick("other"); break
        case "typed": other("lina@north.example"); break
        case "invalid":
            other("lina@north")
            flow.find()
            break
        case "looking":
            other("sam@example.net")
            flow.busy = "finding"
            flow.lookingShown = true
            break
        case "password": fastmail(); break
        case "wrong":
            fastmail()
            flow.password = "abcdefghijklmn"
            AccountSetup.checked(JSON.stringify({ ok: false, side: "imap", kind: "password" }))
            break
        case "checking":
            fastmail()
            flow.password = "abcdabcdabcdabcd"
            flow.busy = "imap"
            break
        case "done":
            fastmail()
            flow.password = "abcdabcdabcdabcd"
            flow.calendar = { calendars: [{ name: "Personal" }, { name: "Family" }] }
            flow.connected = true
            break
        case "failed":
            fastmail()
            flow.password = "abcdabcdabcdabcd"
            AccountSetup.checked(JSON.stringify({ ok: false, side: "imap", kind: "connect" }))
            break
        case "icloud":
            // The demo finds iCloud by its domain.
            other("me@icloud.com")
            flow.find()
            break
        case "google": flow.pick("google"); break
        case "welcome-tip": flow.googleButton.tooltipShown = true; break
        case "google-typed": googleTyped("you@gmail.com"); break
        case "google-workspace": googleTyped("sam@studio.example"); break
        case "another-ownapp":
            flow.ownProject = "hyperbox-me-48213"
            flow.pick("google")
            break
        case "refused": refusal("refused", "", ""); break
        case "refused-admin":
            googleTyped("you@north.example")
            refusal("refusedAdmin", "The admin of your Google Workspace blocks apps that Google has not verified.", "481209537716-hb4kq0v2n8c5ld3e7r1m9t6s.apps.googleusercontent.com")
            break
        case "denied": refusal("denied", "Google did not give Hyperbox access to Gmail. Sign in again, and allow access to Gmail and your email address.", ""); break
        case "partial":
            googleTyped("you@gmail.com")
            refusal("partial", "Google did not give Hyperbox access to mail. Sign in again, and check “Select all”.", "")
            break
        case "app-password":
            flow.pick("google")
            flow.useAppPassword()
            break
        case "password-typed":
        case "password-wrong":
        case "password-short":
        case "no-2sv":
        case "no-2sv-limit":
            googleTyped("you@gmail.com")
            flow.refusedBy = scenario === "no-2sv-limit" ? "limit" : flow.noRefusal
            flow.useAppPassword()
            break
        case "workspace-off":
        case "workspace-off-admin":
            googleTyped("you@north.example")
            flow.refusedBy = scenario === "workspace-off-admin" ? "admin" : "none"
            flow.useAppPassword()
            break
        case "gmail-calendar": appPasswordSaved("you@gmail.com", flow.noRefusal); break
        case "gmail-calendar-refused": appPasswordSaved("you@gmail.com", "limit"); break
        case "gmail-calendar-refused-admin": appPasswordSaved("you@north.example", "admin"); break
        case "gmail-calendar-connected":
            appPasswordSaved("you@gmail.com", "none")
            flow.calendarSignIn = "connected"
            break
        case "ownapp": ownApp(null); break
        case "ownapp-read":
        case "ownapp-read-steps":
            ownApp({ ok: true, file: test.clientFile, project: "hyperbox-me-48213" })
            flow.ownSteps = scenario === "ownapp-read-steps"
            break
        case "ownapp-bad": ownApp({ ok: false, file: "notes.json", kind: "notClient" }); break
        case "ownapp-web": ownApp({ ok: false, file: test.clientFile, kind: "web" }); break
        case "ownapp-testing":
            flow.addedName = "you@gmail.com"
            flow.testingEnds = new Date(2026, 11, 9, 12).getTime()
            flow.step = "ownAppTesting"
            break
        case "microsoft":
            other("sam@work.example.com")
            AccountSetup.found(found("sam@work.example.com", { known: "microsoft365", name: "Microsoft 365", source: "preset", verified: true, profile: "microsoft" }))
            break
        case "unverified":
            other("lina@north.example")
            AccountSetup.found(found("lina@north.example", {}))
            break
        case "settings":
            other("lina@north.example")
            AccountSetup.found(found("lina@north.example", { source: "autoconfig", from: "autoconfig", verified: true }))
            break
        case "notFound":
        case "manual":
            other("you@north.example")
            flow.find()
            break
        case "limits":
            other("lina@north.example")
            AccountSetup.found(found("lina@north.example", {}))
            flow.confirmed = true
            flow.password = "abcdabcdabcdabcd"
            AccountSetup.checked(JSON.stringify({ ok: true, can_move: false, has_archive: true, settings: flow.settings() }))
            break
        case "proton":
            proton()
            flow.primary() // Direct Proton sign-in
            break
        case "bridgeLooking":
        case "bridgeOff":
        case "bridgePassword":
        case "trust":
            proton()
            flow.setUpBridge()
            break
        case "calendar":
            north()
            calendarAnswer({ ok: false, kind: "other_host", host: "dav.hosting.example", url: "https://dav.hosting.example/" })
            break
        case "calendarNotFound":
            north()
            calendarAnswer({ ok: false, kind: "not_found" })
            break
        case "calendarChecking":
            north()
            calendarAnswer({ ok: false, kind: "not_found" })
            flow.calendarUrl = "https://dav.north.example/"
            flow.findCalendar(flow.calendarUrl, false)
            break
        case "calendarNotCalendar":
            north()
            calendarAnswer({ ok: false, kind: "not_found" })
            flow.calendarUrl = "https://www.north.example/"
            flow.findCalendar(flow.calendarUrl, false)
            calendarAnswer({ ok: false, kind: "not_calendar", host: "www.north.example" })
            break
        case "calendarPassword":
            fastmail()
            flow.password = "abcdabcdabcdabcd"
            mailChecked()
            calendarAnswer({ ok: false, kind: "password" })
            break
        // The browser steps without a browser: the sign-in's answers are set as it gives them.
        case "waiting":
        case "waiting-long":
            flow.browserIssuer = "google"
            flow.googleUrl = "https://accounts.google.com/o/oauth2/v2/auth"
            flow.step = "google"
            flow.googleBlocked = scenario === "waiting-long"
            break
        case "browserError":
            flow.browserIssuer = "google"
            flow.step = "google"
            flow.googleError = { state: "timedOut", text: "The sign-in took too long. Try again. If Google said “Access blocked”, add Gmail with an app password.", details: "" }
            break
        case "confirm":
            flow.profile = "microsoft"
            flow.microsoftSignedIn = { address: "you@outlook.com", mail: "outlook.office365.com", sending: "smtp.office365.com" }
            flow.step = "microsoftConfirm"
            break
        case "syncing":
            flow.syncWaitMax = 600000
            flow.holdFirstSync("you@gmail.com", "you@gmail.com")
            break
        case "finished":
            flow.addedAddress = "you@gmail.com"
            flow.hold = "done"
            break
        }
    }
    // The second part of a state, after the first one shows.
    function then() {
        switch (scenario) {
        case "password-wrong":
            flow.password = "abcd efgh ijkl mnop"
            flow.primary()
            AccountSetup.checked(JSON.stringify({ ok: false, side: "imap", kind: "password" }))
            break
        case "password-short":
            flow.password = "correcthorse1"
            flow.passwordTried = true
            break
        case "no-2sv":
        case "no-2sv-limit":
        case "workspace-off":
        case "workspace-off-admin":
            flow.noPasswordPageButton.clicked()
            break
        case "manual":
            flow.primary() // Type settings
            break
        case "bridgeOff":
            AccountSetup.bridgeFound(JSON.stringify({ ok: false }))
            break
        case "bridgePassword":
        case "trust":
            AccountSetup.bridgeFound(JSON.stringify({ ok: true, fingerprint: "B42E917C0A5FD3681EC24B9077AF13E56D08F13A9C52BE0427D96A81F03CE722", valid_from: "2026-11-01T09:00:00Z" }))
            break
        }
    }
    function last() {
        if (scenario === "trust") {
            flow.password = "bridgepassword"
            flow.primary()
        }
    }

    // Each step fades in (duration-base); the scene moves to compact over duration-slow.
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
        interval: 400
        onTriggered: {
            test.then()
            third.start()
        }
    }
    Timer {
        id: third
        interval: 400
        onTriggered: {
            test.last()
            done.start()
        }
    }
    Timer {
        id: done
        interval: 500
        onTriggered: test.busy = false
    }
}
