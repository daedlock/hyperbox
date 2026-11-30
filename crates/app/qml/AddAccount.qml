import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox
import Hyperbox.Ui

// Adding an account: first-run setup and "add account" (journey spec
// the guided setup for every provider).
// Artboards: SetupChooser (three choices) and SetupAddress (Other provider: the address,
// looking, what Hyperbox found, connecting, failed, done); ImapCustom (server settings),
// ImapLimits; SetupCalendar (notFound, checking, notCalendar, otherHost, password); Connecting
// for "Continue with Google"; SetupMicrosoft (waiting, done); SetupAddress proton and SetupProton
// (Proton Mail Bridge: looking, notRunning, password, trust). Motion: the Add account motion spec (Hyperbox Screens)
// (OnboardCard, OnboardRow).
//
// One card whose rows follow `step`, `busy` and `problem`. Google and Microsoft sign in in the
// browser with no lookup. "Other provider" finds the provider from the address (AccountSetup.find,
// ADR 0016 D8) and shows what it found in place: an app-password provider with its how-to and the
// password, a Google or Microsoft domain to sign in with, Proton Mail Bridge, servers to confirm,
// or no settings. Proton reads Bridge's certificate with no sign-in (AccountSetup.findBridge); the
// person trusts it, and the check and the saved account accept only that certificate.
// AccountSetup tests the servers, finds the CalDAV calendar (no pick step: every calendar found
// is connected) and saves the account; the Google and Microsoft paths call MailService.
// A step change slides (OnboardCard); everything inside a step changes in place.
// First-run setup (artboard MailOnboard) shows the chooser, the browser sign-in and the first
// sync on the full window with the onboarding scene; every other step uses the card, and the two
// cross-fade. After the first account is saved the page holds: "Getting your mail" until its
// newest mail is in, then the done sequence and the hand-off to the inbox (`added`).
// The capture driver and the tests set the state properties directly.
Rectangle {
    id: root

    // First run needs an account. A person adding another can close the provider chooser.
    property bool firstRun: true
    // This flow started as first-run setup: it keeps its pages after the account is saved, when
    // `firstRun` turns false.
    property bool onboarding: false
    onFirstRunChanged: if (firstRun) onboarding = true
    // welcome (the chooser) | address (Other provider) | manual | limits | calendar | google |
    // microsoft | microsoftConfirm
    property string step: "welcome"
    // "" | finding | imap | smtp | calendar | saving | keyring | cancelling (Google)
    property string busy: ""
    // What went wrong, or null. From the test: { kind: offline | password | not_found |
    // certificate | connect | keyring, side: imap | smtp, reason }; else { kind: duplicate |
    // microsoft | failed | invalid | google, text }.
    property var problem: null
    // The browser sign-in the person picked: google | microsoft, or "".
    property string profile: ""
    // AccountSetup's `found` answer (settings and profile), or null.
    property var found: null
    // The person said yes to servers that are not confirmed (ADR 0016 D8).
    property bool confirmed: false
    // A Gmail address with an app password instead of the browser sign-in (G2, G4).
    property bool appPassword: false
    // A passed test: { settings, can_move, has_archive }.
    property var checked: null
    // The account is saved: "Connected" shows for min-spinner, then `added` (T7).
    property bool connected: false
    // The calendar step: AccountSetup's `calendarFound` answer that needs the person ({ kind,
    // host, url }), or null.
    property var calendarProblem: null
    // The calendar address the person types, and the calendar's own app password.
    property string calendarUrl: ""
    property string calendarPassword: ""
    // The running request: { url, own } (own: it sends the calendar's own password).
    property var calendarRequest: null
    // The calendar found ({ home_set, host, discovered, calendars, own }), or null.
    property var calendar: null
    // The step that ran the mail check: Back from limits goes there.
    property string checkStep: "address"
    // The step that ran the calendar check: a refused save goes back there.
    property string mailStep: "address"
    // The browser sign-in page (Google or Microsoft), to open it again.
    property string googleUrl: ""
    // A Microsoft sign-in that waits for "Add account": { address, mail, sending }, or null.
    property var microsoftSignedIn: null
    // Which browser sign-in the keyring check is for: google | microsoft.
    property string browserIssuer: "google"
    // How a browser sign-in (Google or Microsoft) ended badly (journey spec G4):
    // { state, text, details }, or null. The Connecting card shows it with its next step.
    property var googleError: null
    // No answer after `blockedAfter` ms: Google may show "Access blocked" (G2). The wait goes on.
    property bool googleBlocked: false
    property int blockedAfter: 60000
    property bool showDetails: false
    readonly property bool hasDetails: googleError !== null && googleError.details !== ""
    // The step that opened a browser sign-in: Cancel after an error goes back there.
    property string googleFrom: "welcome"
    // Proton Mail Bridge (SetupProton): looking | notRunning | password | trust, and the
    // certificate Bridge showed (AccountSetup's `bridgeFound` answer).
    property string bridge: "looking"
    property var bridgeCertificate: null
    // The re-check of a Bridge that is not running.
    property int bridgeRetryAfter: 5000
    // A browser sign-in waits or ended badly (Connecting, SetupMicrosoft waiting).
    readonly property bool inBrowser: step === "google" || step === "microsoft"
    // The IMAP path as a way out for Gmail (G2, and the G4 rows that offer it).
    readonly property bool offersAppPassword: step !== "google" ? false : googleError
        ? ["denied", "timedOut", "noClient", "badClient"].includes(googleError.state) : googleBlocked
    readonly property var googleBanner: {
        if (googleError) {
            const st = googleError.state
            return {
                tone: st === "offline" ? "warning" : st === "duplicate" ? "" : "danger",
                icon: st === "offline" ? "wifi-off" : st === "keyring" ? "lock" : st === "duplicate" ? "check" : "alert",
                text: googleError.text
            }
        }
        if (googleBlocked)
            return { tone: "", icon: "info", text: qsTr("If Google says “Access blocked”, your account isn’t on the Hyperbox test list yet. You can add Gmail with an app password.") }
        return null
    }

    // The form. The ports follow the security until the person types one.
    property string address: ""
    property string password: ""
    property string user: ""
    property string imapHost: ""
    property int imapPort: 993
    property string imapSecurity: "tls"
    property string smtpHost: ""
    property int smtpPort: 465
    property string smtpSecurity: "tls"
    property bool sentCopy: true

    // Back at the first step of a flow opened from the app, or "Open it" for an added address.
    signal closed()
    // The account is saved and syncs; `calendars` ([{ name, color }]) are the ones it connected.
    signal added(string name, var calendars)

    // For the tests: the controls they click and read. First-run setup has its chooser on the
    // full window.
    readonly property Item googleButton: onboarding ? sceneChooser.google : cardChooser.google
    readonly property Item microsoftButton: onboarding ? sceneChooser.microsoft : cardChooser.microsoft
    readonly property Item otherButton: onboarding ? sceneChooser.other : cardChooser.other
    readonly property alias cancelButton: sceneCancel
    readonly property alias scenePage: scenePage
    readonly property alias sceneAppPasswordButton: sceneAppPassword
    readonly property alias sceneTitle: sceneTitle
    readonly property alias sceneBody: sceneBody
    readonly property alias lookingSteps: lookingSteps
    readonly property alias foundCard: foundCard
    readonly property alias foundHead: foundHead
    readonly property alias editButton: editButton
    readonly property alias googleInsteadButton: googleInsteadButton
    readonly property alias addressField: addressField
    readonly property alias passwordField: passwordField
    readonly property alias imapHostField: imapHostField
    readonly property alias imapPortField: imapPortField
    readonly property alias imapSecurityField: imapSecurityField
    readonly property alias statusCard: statusCard
    readonly property alias problemBanner: problemBanner
    readonly property alias connectSteps: connectSteps
    readonly property alias backButton: backButton
    readonly property alias primaryButton: primaryButton
    readonly property alias googleBannerItem: googleBannerItem
    readonly property alias appPasswordButton: appPasswordButton
    readonly property alias anotherAccountButton: anotherAccountButton
    readonly property alias openAgainButton: openAgainButton
    readonly property alias microsoftSteps: microsoftSteps
    readonly property alias detailsButton: detailsButton
    readonly property alias calendarUrlField: calendarUrlField
    readonly property alias calendarHelp: calendarHelp
    readonly property alias calendarPasswordField: calendarPasswordField
    readonly property alias bridgeHelp: bridgeHelp
    readonly property alias bridgeSteps: bridgeSteps
    readonly property alias bridgeAddressField: bridgeAddressField
    readonly property alias bridgePasswordField: bridgePasswordField
    readonly property alias bridgeCard: bridgeCard

    readonly property string preset: found && found.known ? found.known : ""
    readonly property string domain: address.indexOf("@") >= 0 ? address.slice(address.lastIndexOf("@") + 1).trim().toLowerCase() : ""
    readonly property string providerName: found && found.name ? found.name : domain
    readonly property bool hasSettings: found !== null && found.settings !== null && found.settings !== undefined
    // Servers from DNS: the person confirms them before the password goes there (ADR 0016 D8).
    readonly property bool unverified: found !== null && found.source !== "none" && found.verified === false
    readonly property bool working: busy !== ""
    readonly property string problemKind: problem ? problem.kind : ""
    readonly property bool sendingProblem: problem !== null && problem.side === "smtp"
    // The mail check, its calendar check (before the calendar step) and the save (T7).
    readonly property bool connecting: ["imap", "smtp", "saving"].includes(busy) || (busy === "calendar" && step !== "calendar")
    // A CalDAV calendar: the profile names its host, or an unknown provider may have one.
    // Google's calendar uses Google's sign-in.
    readonly property bool wantsCalendar: found !== null && (!!found.calendar_host || found.profile === "generic")
    readonly property string calendarKind: calendarProblem ? calendarProblem.kind : ""
    // SetupCalendar notFound, checking, notCalendar: the calendar address to type.
    readonly property bool calendarAddressCard: ["not_found", "not_calendar", "invalid", "offline"].includes(calendarKind)
    readonly property string calendarHost: calendarProblem && calendarProblem.host ? calendarProblem.host : ""
    // Before discovery answers: the profile's CalDAV host, else the domain.
    readonly property string calendarStart: found && found.calendar_host ? found.calendar_host : domain

    // What the address step found (SetupAddress): "" while typing or looking | provider (an
    // app password with its how-to) | google | microsoft | proton (Proton Mail Bridge) |
    // gmailPassword | unverified | settings (published, no profile) | notFound.
    readonly property string result: {
        if (step !== "address" || !found || busy === "finding") return ""
        if (preset === "gmail") return appPassword ? "gmailPassword" : "google"
        if (found.profile === "microsoft") return "microsoft"
        if (found.profile === "proton") return "proton"
        if (found.source === "none") return "notFound"
        if (appPasswordCard) return "provider"
        return unverified ? "unverified" : "settings"
    }
    // The address step asks for the password.
    readonly property bool wantsPassword: ["provider", "gmailPassword", "settings"].includes(result) || (result === "unverified" && confirmed)
    // While Hyperbox connects, the how-to folds into the card head.
    readonly property bool folded: step === "address" && (connecting || connected)

    // Islands: the page is one island on the chrome.
    readonly property bool islands: Theme.islands && width >= Theme.widthMedium
    color: islands ? Theme.navGround : Theme.canvas
    Rectangle {
        visible: root.islands
        anchors { fill: parent; margins: 6 }
        radius: Theme.radiusMd
        color: Theme.island
    }

    // The words of each preset (journey spec "Provider presets").
    readonly property var help: ({
        gmail: qsTr("Gmail needs an app password. Turn on 2-Step Verification in your Google account, then create an app password."),
        "": qsTr("Some providers need an app password. Your provider’s help pages say if yours does.")
    })
    readonly property string passwordError: problemKind !== "password" || sendingProblem ? ""
        : appPasswordCard ? qsTr("%1 did not accept this app password. Copy it again, or make a new one.").arg(providerName)
        : qsTr("The password was not accepted.") + " "
          + (preset === "gmail" ? qsTr("Use an app password, not your Google password.") : help[""])

    // The app-password how-to of each provider (SetupAddress fastmail, icloud, yahoo). The head
    // button opens the profile's page.
    readonly property var appPasswordCards: ({
        fastmail: {
            action: qsTr("Open Fastmail"),
            text: qsTr("Fastmail needs an app password: a separate password only for Hyperbox."),
            steps: [[qsTr("Open "), { path: qsTr("Settings › Privacy & Security › App passwords") }, "."],
                    [qsTr("Click New app password and pick "), { strong: qsTr("Mail, Contacts & Calendars") }, "."],
                    qsTr("Copy the password and paste it below.")]
        },
        icloud: {
            action: qsTr("Open Apple Account"),
            text: qsTr("Apple calls it an app-specific password. Your Apple Account password stays private."),
            steps: [[qsTr("Sign in at "), { path: "account.apple.com" }, "."],
                    [qsTr("Open "), { path: qsTr("Sign-In and Security › App-Specific Passwords") }, qsTr(" and click Add. Name it Hyperbox.")],
                    qsTr("Copy the password and paste it below.")]
        },
        yahoo: {
            action: qsTr("Open Yahoo"),
            text: qsTr("Yahoo does not let mail apps use your normal password. Make an app password only for Hyperbox."),
            steps: [[qsTr("Open "), { path: qsTr("Yahoo account › Account security") }, "."],
                    qsTr("Click Generate app password and name it Hyperbox."),
                    qsTr("Copy the password and paste it below.")]
        }
    })
    readonly property var appPasswordCard: appPasswordCards[preset] ?? null
    function helpPage(name) {
        return found && found.help ? found.help[name] ?? "" : ""
    }

    function serverFact(s) {
        return s.host + " · " + s.port + " · " + (s.security === "tls" ? "TLS" : "STARTTLS")
    }
    // The card under the address: what Hyperbox found, and what to do next.
    readonly property var foundInfo: {
        const known = found && found.from === "profile"
        const browser = qsTr("Sign in with %1 in your browser. Hyperbox gets mail, sending and calendar from one sign-in, and never sees your password.")
        const servers = () => [{ label: qsTr("Mail"), value: serverFact(settings().imap) },
                               { label: qsTr("Sending"), value: serverFact(settings().smtp) }]
        switch (result) {
        case "provider":
            return {
                icon: "check", tone: "success", title: qsTr("%1 account found").arg(providerName),
                subtitle: known ? qsTr("From the known providers") : qsTr("%1 uses %2").arg(domain).arg(providerName),
                text: appPasswordCard.text, steps: appPasswordCard.steps, action: appPasswordCard.action, facts: []
            }
        case "google":
        case "gmailPassword":
            return {
                icon: "google", tone: "", title: qsTr("Google account found"),
                subtitle: known ? qsTr("From the known providers") : qsTr("%1 uses Google Workspace").arg(domain),
                text: result === "google" ? browser.arg("Google") : help.gmail, steps: [],
                action: result === "google" ? "" : qsTr("Create an app password"), facts: []
            }
        case "microsoft":
            return {
                icon: "microsoft", tone: "", title: qsTr("Microsoft account found"),
                subtitle: known ? qsTr("From the known providers") : qsTr("%1 uses %2").arg(domain).arg(providerName),
                text: browser.arg("Microsoft"), steps: [], action: "", facts: []
            }
        case "proton":
            // A custom domain found by its mail server records: DNS has no proof, so the
            // person says yes to Bridge on this computer before Hyperbox connects to it.
            return known ? {
                icon: "check", tone: "success", title: qsTr("Proton account found"), subtitle: qsTr("From the known providers"),
                text: qsTr("Proton Mail works in Hyperbox through Proton Mail Bridge, an app from Proton that runs on this computer. The next step shows how to set it up."),
                steps: [], action: "", facts: []
            } : {
                icon: "alert", tone: "warning", title: qsTr("Proton account found"),
                subtitle: qsTr("From the mail server records of %1").arg(domain),
                text: qsTr("Proton Mail works in Hyperbox through Proton Mail Bridge on this computer. Continue only if you use Bridge here: Hyperbox sends your Bridge password to it."),
                steps: [], action: "", facts: [{ label: qsTr("Mail"), value: qsTr("Proton Mail Bridge on this computer") }]
            }
        case "unverified":
            return {
                icon: "alert", tone: "warning", title: qsTr("Servers found, not confirmed"),
                subtitle: found.from === "probe" ? qsTr("Found by trying the usual server names of %1").arg(domain)
                    : qsTr("From the mail server records of %1").arg(domain),
                text: qsTr("%1 does not publish its settings. Use these servers only if they belong to your provider: Hyperbox sends your password to them.").arg(domain),
                steps: [], action: "", facts: servers()
            }
        case "settings":
            return {
                icon: "check", tone: "success", title: qsTr("Settings found"),
                subtitle: qsTr("Published by %1").arg(domain), text: "", steps: [], action: "", facts: servers()
            }
        case "notFound":
            return {
                icon: "info", tone: "", title: qsTr("No settings found"), subtitle: domain,
                text: qsTr("Hyperbox did not find the servers for this address. Type them yourself: the help pages of your provider show them. Also check the address for a spelling error."),
                steps: [], action: "", facts: []
            }
        default:
            return null
        }
    }
    // SetupCalendar's words for each state.
    readonly property string calendarTitle: calendarKind === "other_host" ? qsTr("Your calendar is on another server")
        : calendarKind === "password" ? qsTr("This password is for mail only")
        : qsTr("No calendar found")
    readonly property string calendarBody: calendarKind === "other_host" ? qsTr("%1 says its calendars are at another address. Hyperbox sends your password there only if you say yes.").arg(domain)
        : calendarKind === "password" ? qsTr("%1 did not let this app password open your calendars. Mail keeps working with it.").arg(providerName)
        : qsTr("Hyperbox could not find a calendar for %1. If your provider has one, paste its calendar address. Your provider’s help pages list it, often as the CalDAV address.").arg(domain)
    // The host a running re-check asks.
    readonly property string checkingHost: {
        const url = calendarRequest && calendarRequest.url ? calendarRequest.url : ""
        const match = url.match(/^https?:\/\/([^\/:?#]+)/i)
        return match ? match[1] : calendarStart
    }
    // SetupProton: the Bridge certificate as the trust card shows it.
    readonly property var bridgeFacts: [
        { label: qsTr("Address"), value: imapHost },
        { label: qsTr("Valid from"), value: bridgeCertificate ? Format.certificateDate(bridgeCertificate.valid_from) : "" }
    ].filter(f => f.value !== "")
    readonly property var bridgeDetails: bridgeCertificate
        ? [{ label: "SHA-256", value: Format.fingerprint(bridgeCertificate.fingerprint), mono: true }] : []
    readonly property string bridgePasswordError: problemKind === "password" && step === "proton"
        ? qsTr("Bridge did not accept this password. In Bridge, open Mailbox details and copy it again.") : ""
    readonly property string keyringText: qsTr("Hyperbox keeps your password in the system keyring, but no keyring is running. Start one, for example GNOME Keyring or KeePassXC.")
    readonly property var certificateReasons: ({
        unknown_issuer: qsTr("is not from a trusted authority (it may be self‑signed)"),
        expired: qsTr("has expired"),
        wrong_name: qsTr("is for a different server"),
        other: qsTr("is not valid")
    })

    // Text for a RichText line: no tag or entity of it is read as markup.
    function escaped(text) {
        return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;")
    }

    // The host and port a problem is about.
    function problemHost() { return sendingProblem ? smtpHost : imapHost }
    function problemPort() { return sendingProblem ? smtpPort : imapPort }

    // The banner of a problem that has no field of its own (F8–F13).
    readonly property var banner: {
        switch (problemKind) {
        case "connect":
            return sendingProblem
                ? { tone: "danger", icon: "alert", action: qsTr("Edit sending settings"),
                    text: qsTr("Reading mail works, but sending doesn’t: Hyperbox can’t connect to %1 on port %2.").arg(smtpHost).arg(smtpPort) }
                : { tone: "danger", icon: "alert", action: qsTr("Edit"),
                    text: qsTr("Hyperbox can’t connect to %1 on port %2. Check the port and security.").arg(imapHost).arg(imapPort) }
        case "password":
            return sendingProblem
                ? { tone: "danger", icon: "alert", action: qsTr("Edit sending settings"),
                    text: qsTr("Reading mail works, but sending doesn’t: %1 didn’t accept the password.").arg(smtpHost) }
                : null
        case "certificate":
            return { tone: "danger", icon: "shield-off", action: qsTr("Edit"),
                     text: qsTr("The certificate of %1 %2. Hyperbox connects only to servers it can verify. Check the server name.")
                         .arg(problemHost()).arg(certificateReasons[problem.reason] ?? certificateReasons.other) }
        case "offline":
            return { tone: "warning", icon: "wifi-off", action: "", text: qsTr("You’re offline. Connect to the internet.") }
        case "keyring":
            return { tone: "danger", icon: "lock", action: "", text: keyringText }
        case "duplicate":
            return { tone: "", icon: "check", action: "", text: qsTr("%1 is already in Hyperbox.").arg(address.trim()) }
        case "failed":
            return { tone: "danger", icon: "alert", action: "", text: qsTr("Hyperbox couldn’t save the account. Try again.") }
        default:
            return null
        }
    }

    readonly property string primaryText: {
        if (connected) return qsTr("Connected")
        if (step === "calendar") return calendarKind === "other_host" ? qsTr("Use %1").arg(calendarHost)
            : calendarKind === "offline" ? qsTr("Try again") : qsTr("Connect")
        if (inBrowser) return googleError && googleError.state === "duplicate" ? qsTr("Open it") : qsTr("Try again")
        if (step === "microsoftConfirm") return busy === "saving" ? qsTr("Adding…") : qsTr("Add account")
        if (problemKind === "duplicate") return qsTr("Open it")
        if (step === "limits") return qsTr("Continue")
        if (step === "proton") {
            if (bridge === "trust") return qsTr("Trust and connect")
            if (bridge === "notRunning") return qsTr("Try again")
        }
        if (step === "address") {
            if (result === "proton") return found.from === "profile" ? qsTr("Set up Bridge") : qsTr("Use Bridge on this computer")
            if (result === "google") return qsTr("Continue with Google")
            if (result === "microsoft") return qsTr("Continue with Microsoft")
            if (result === "notFound") return qsTr("Type settings")
            if (result === "unverified" && !confirmed) return qsTr("Use these servers")
            if (!wantsPassword) return qsTr("Continue")
        }
        if (["connect", "offline", "keyring", "failed"].includes(problemKind)) return qsTr("Try again")
        return qsTr("Connect")
    }
    // The primary button runs: Looking…, Connecting…, a calendar check (T3a, T4).
    readonly property bool primaryLoading: !connected && (busy === "finding" || connecting || (step === "calendar" && busy === "calendar"))
    readonly property string primaryLoadingText: busy === "finding" ? qsTr("Looking…") : qsTr("Connecting…")
    readonly property bool primaryEnabled: {
        if (connected) return true
        if (working) return false
        if (problemKind === "duplicate") return true
        if (step === "address") return wantsPassword ? password !== "" : result !== "" || address.trim() !== ""
        if (step === "manual") return password !== "" && imapHost.trim() !== "" && smtpHost.trim() !== "" && user.trim() !== ""
        if (step === "proton" && bridge === "password") return password !== "" && address.trim() !== ""
        if (step === "calendar") return calendarKind === "password" ? calendarPassword !== ""
            : calendarKind === "offline" || calendarKind === "other_host" || calendarUrl.trim() !== ""
        return true
    }

    // ---- Actions ----

    // A step change that goes back slides the other way (motion T2).
    function goBack(to) {
        if (step !== to) card.backward = true
        step = to
    }

    // A chooser button. Google and Microsoft sign in in the browser with no lookup; Other provider
    // asks for the address. What was typed and found before stays.
    function pick(key) {
        profile = key === "other" ? "" : key
        problem = null
        switch (key) {
        case "google": continueWithGoogle(); break
        case "microsoft": continueWithMicrosoft(); break
        case "other": step = "address"; break
        }
    }

    function back() {
        // A save cannot be stopped half-way; a Google cancel waits for its answer; "Connected"
        // and the first sync close by themselves.
        if (busy === "cancelling" || busy === "saving" || connected || hold !== "") return
        if (step === "calendar") {
            // Skip: the account is saved without a calendar.
            skipCalendar()
            return
        }
        // Cancel stops a lookup or a test; the step stays.
        if (working && !inBrowser && step !== "microsoftConfirm") {
            AccountSetup.cancel()
            lookingHold.stop()
            busy = ""
            return
        }
        problem = null
        switch (step) {
        case "welcome": if (!firstRun) closed(); break
        case "address": profile = ""; goBack("welcome"); break
        case "manual": goBack("address"); break
        case "proton":
            AccountSetup.cancel()
            bridgeCertificate = null
            goBack("address")
            break
        case "limits": goBack(checkStep); break
        case "google":
        case "microsoft":
            if (googleError) {
                // The sign-in has ended: back to where it started, with no message.
                googleError = null
                goBack(googleFrom)
                break
            }
            // The sign-in may be saving the account already: its signal says how it ended.
            busy = "cancelling"
            MailService.cancelSignIn()
            break
        case "microsoftConfirm":
            // Escape: the sign-in is dropped (nothing was saved) and the step before the
            // browser shows; the browser never opens again.
            MailService.discardMicrosoftSignIn()
            microsoftSignedIn = null
            googleError = null
            goBack(googleFrom)
            break
        }
    }

    function primary() {
        if (!primaryEnabled || connected || hold !== "") return
        if (inBrowser) {
            if (!googleError) return
            if (googleError.state === "duplicate") closed()
            else if (step === "microsoft") continueWithMicrosoft()
            else continueWithGoogle()
            return
        }
        if (step === "microsoftConfirm") {
            busy = "saving"
            MailService.confirmMicrosoftAccount()
            return
        }
        if (problemKind === "duplicate") {
            closed()
            return
        }
        if (step === "limits") return afterCheck()
        if (step === "proton") {
            if (bridge === "notRunning") return findBridge()
            if (bridge === "password") {
                if (!AccountSetup.isAddress(address)) {
                    problem = { kind: "invalid" }
                    bridgeAddressField.input.forceActiveFocus()
                    return
                }
                problem = null
                bridge = "trust"
                Qt.callLater(focusStep)
                return
            }
            if (bridge === "trust") {
                user = address.trim()
                return connect()
            }
            return
        }
        if (step === "calendar") {
            if (calendarKind === "other_host") return findCalendar(calendarProblem.url, calendarRequest.own)
            if (calendarKind === "password") return findCalendar(calendarRequest.url, true)
            if (calendarKind === "offline" && calendarUrl.trim() === "") return findCalendar(calendarRequest.url, calendarRequest.own)
            return findCalendar(calendarUrl.trim(), calendarRequest.own)
        }
        if (step === "address") {
            switch (result) {
            case "":
                return find()
            case "google":
                profile = "google"
                return continueWithGoogle()
            case "microsoft":
                profile = "microsoft"
                return continueWithMicrosoft()
            case "notFound":
                return edit()
            case "proton":
                return setUpBridge()
            case "unverified":
                if (!confirmed) {
                    confirmed = true
                    return
                }
            }
        }
        connect()
    }

    function find() {
        if (!AccountSetup.isAddress(address)) {
            problem = { kind: "invalid" }
            addressField.input.forceActiveFocus()
            return
        }
        problem = null
        found = null
        busy = "finding"
        AccountSetup.find(address.trim())
    }

    // The lookup's answer, after the checks have shown for min-spinner (T4).
    function applyFound(answer) {
        lookingHold.stop()
        busy = ""
        if (answer.duplicate) {
            problem = { kind: "duplicate" }
            return
        }
        fill(answer)
    }

    function fill(answer) {
        found = answer
        confirmed = false
        appPassword = false
        const s = answer.settings
        user = s.user
        imapHost = s.imap.host
        imapPortField.typed = false
        imapSecurity = s.imap.security
        imapPort = s.imap.port
        smtpHost = s.smtp.host
        smtpPortField.typed = false
        smtpSecurity = s.smtp.security
        smtpPort = s.smtp.port
        sentCopy = s.sent_copy
    }

    function settings() {
        const server = (host, port, security) => ({ host: host.trim(), port: port, security: security })
        return {
            imap: server(imapHost, imapPort, imapSecurity),
            smtp: server(smtpHost, smtpPort, smtpSecurity),
            user: user.trim(),
            sent_copy: sentCopy
        }
    }

    // SetupProton: Bridge on this computer, then its password, then its certificate.
    function setUpBridge() {
        problem = null
        password = ""
        step = "proton"
        findBridge()
    }
    // A certificate seen before is never offered again: the person trusts the one found now.
    function findBridge() {
        bridgeCertificate = null
        bridge = "looking"
        AccountSetup.findBridge(JSON.stringify(settings()))
    }

    function connect() {
        problem = null
        checkStep = step
        busy = "imap"
        AccountSetup.check(JSON.stringify(checkRequest()), password)
    }
    // What AccountSetup.check gets: the settings, and Bridge's certificate the person trusted.
    function checkRequest() {
        return { settings: settings(), fallback_user: found ? found.fallback_user : null,
                 certificate: checkStep === "proton" ? bridgeCertificate : null }
    }

    // The record AccountSetup.save gets: the passed settings, the profile and the calendar.
    function saveRequest() {
        return {
            address: address.trim(), name: providerName, settings: checked.settings,
            profile: found && found.profile ? found.profile : "generic",
            calendar: calendar ? { home_set: calendar.home_set, discovered: calendar.discovered } : null,
            certificate: checkStep === "proton" ? bridgeCertificate : null
        }
    }

    function save() {
        problem = null
        busy = "saving"
        AccountSetup.save(JSON.stringify(saveRequest()), password, calendar && calendar.own ? calendarPassword : "")
    }

    // The mail check passed: the calendar next (in place, with the checks), then the save.
    function afterCheck() {
        calendar = null
        mailStep = step
        if (!wantsCalendar) return save()
        calendarProblem = null
        calendarUrl = ""
        calendarPassword = ""
        findCalendar(null, false)
    }

    // A calendar check: from the address (url null), a typed address or a host the person said
    // yes to; with the mail password, or the calendar's own (`own`).
    function findCalendar(url, own) {
        calendarRequest = { url: url, own: own }
        busy = "calendar"
        const request = { address: address.trim(), user: checked.settings.user, profile: found.profile, url: url }
        AccountSetup.findCalendar(JSON.stringify(request), own ? calendarPassword : password)
    }

    // Skip: the account without a calendar.
    function skipCalendar() {
        if (busy === "calendar") AccountSetup.cancel()
        busy = ""
        calendar = null
        save()
    }

    // Edit, Type settings and the banners' Edit: the server form, with the field the problem is
    // about.
    function edit() {
        if (!hasSettings) {
            problem = { kind: "invalid" }
            return
        }
        const focusSmtp = sendingProblem
        if (problemKind !== "not_found") problem = null
        step = "manual"
        Qt.callLater(() => (focusSmtp ? smtpHostField : imapHostField).input.forceActiveFocus())
    }

    // "Continue with Google": the keyring first (F12), so the browser never opens for a
    // sign-in that cannot be kept.
    function continueWithGoogle() {
        startBrowserSignIn("google")
    }

    // "Continue with Microsoft": the same keyring check, then the browser sign-in and
    // "Add this account?".
    function continueWithMicrosoft() {
        startBrowserSignIn("microsoft")
    }

    function startBrowserSignIn(issuer) {
        if (!inBrowser && step !== "microsoftConfirm") googleFrom = step
        browserIssuer = issuer
        problem = null
        googleError = null
        googleBlocked = false
        showDetails = false
        microsoftSignedIn = null
        busy = "keyring"
        AccountSetup.checkKeyring()
    }

    // "Use another account" on "Add this account?": the sign-in is dropped (nothing was saved)
    // and a new one starts, where the person picks another account.
    function useAnotherAccount() {
        if (busy === "saving") return
        MailService.discardMicrosoftSignIn()
        continueWithMicrosoft()
    }

    // "Use an app password" (G2, G4): the Gmail address with an app password when the address is
    // known (Connecting opened from it), else the empty address. A sign-in that still waits
    // ends, so it cannot add the account behind this screen.
    function useAppPassword() {
        if (!googleError) MailService.cancelSignIn()
        googleError = null
        googleBlocked = false
        busy = ""
        if (preset === "gmail") {
            appPassword = true
        } else {
            found = null
            address = ""
        }
        step = "address"
    }

    // "Sign in with Google instead" on the Gmail app password.
    function signInInstead() {
        appPassword = false
        profile = "google"
        continueWithGoogle()
    }

    Timer {
        running: root.step === "google" && root.googleError === null && root.busy === ""
        interval: root.blockedAfter
        onTriggered: root.googleBlocked = true
    }

    // T7: "Connected" holds for min-spinner, then the dialog closes into the app.
    property string addedName: ""
    Timer {
        id: connectedHold
        interval: Theme.timing.minSpinner
        onTriggered: {
            if (root.onboarding) root.holdFirstSync(root.addedName, root.address.trim())
            else root.handOff()
        }
    }
    function handOff() {
        added(addedName, calendar ? calendar.calendars : [])
    }

    // ---- First-run: the first sync and done ----

    // syncing (the newest mail comes in) | done (the success sequence) | "": no hold.
    property string hold: ""
    // The address the done line names.
    property string addedAddress: ""
    // The longest "Getting your mail" waits before done (a big or slow first sync goes on in the
    // inbox), and the shortest it shows.
    property int syncWaitMax: 15000
    property int syncShowMin: 1000
    // Main keeps the page while it may still add the first account: AccountSetup's `needed`
    // turns false when the account is saved, before the flow here ends.
    readonly property bool keepOpen: connected || hold !== "" || inBrowser || step === "microsoftConfirm"

    function holdFirstSync(name, address) {
        addedName = name
        addedAddress = address
        waitedEnough = false
        shownEnough = false
        hold = "syncing"
        syncCap.restart()
        syncMin.restart()
        settleSync()
    }
    // The new account's sync state ({ state }) and its first sync's count ({ messages }).
    readonly property var heldState: hold === "" ? null
        : JSON.parse(MailService.accountStatesJson).find(a => a.name === addedName) ?? null
    readonly property var heldProgress: hold === "" ? null
        : JSON.parse(AccountSetup.syncing).find(a => a.name === addedName) ?? null
    onHeldStateChanged: settleSync()
    onHeldProgressChanged: settleSync()
    property bool waitedEnough: false
    property bool shownEnough: false
    Timer { id: syncCap; interval: root.syncWaitMax; onTriggered: { root.waitedEnough = true; root.settleSync() } }
    Timer { id: syncMin; interval: root.syncShowMin; onTriggered: { root.shownEnough = true; root.settleSync() } }
    // Once: the page goes on showing while Main fades it out.
    property bool handedOff: false
    function toInbox() {
        if (handedOff) return
        handedOff = true
        handOff()
    }
    // Done when the newest mail is in, the first sync ended, or it took long enough. An account
    // that cannot sync goes to the inbox at once: its banner says why.
    function settleSync() {
        if (hold !== "syncing" || handedOff) return
        const state = heldState ? heldState.state : ""
        if (["offline", "signIn", "blocked", "busy", "failed"].includes(state)) return toInbox()
        const mailIn = (heldProgress ? heldProgress.messages : 0) > 0
        if (waitedEnough || (shownEnough && (mailIn || state === "idle"))) {
            hold = "done"
            if (Theme.motionScale === 0) toInbox()
        }
    }
    // 0-1700 ms: the scene's done sequence (the words rise at 600 ms). 1900 ms: the column fades
    // out (ease-exit); 2000 ms: the inbox takes the window (artboard CalendarOnboard's timings).
    SequentialAnimation {
        running: root.hold === "done" && Theme.motionScale > 0
        PauseAnimation { duration: 1900 * Theme.motionScale }
        ScriptAction { script: sceneLeave.start() }
        PauseAnimation { duration: 100 * Theme.motionScale }
        ScriptAction { script: root.toInbox() }
    }

    Connections {
        target: AccountSetup
        function onFound(json) {
            const answer = JSON.parse(json)
            const wait = root.lookingShown ? root.lookingSince + Theme.timing.minSpinner - Date.now() : 0
            if (wait > 0 && root.busy === "finding") {
                root.pendingFound = answer
                lookingHold.interval = wait
                lookingHold.restart()
                return
            }
            root.applyFound(answer)
        }
        function onStage(side) { root.busy = side }
        function onBridgeFound(json) {
            if (root.step !== "proton" || root.bridge !== "looking") return
            const answer = JSON.parse(json)
            root.bridgeCertificate = answer.ok ? { fingerprint: answer.fingerprint, valid_from: answer.valid_from } : null
            root.bridge = answer.ok ? "password" : "notRunning"
            Qt.callLater(root.focusStep)
        }
        function onChecked(json) {
            const answer = JSON.parse(json)
            if (!answer.ok && root.step === "proton") {
                root.busy = ""
                if (answer.kind === "password") {
                    root.problem = answer
                    root.bridge = "password"
                    Qt.callLater(() => {
                        root.bridgePasswordField.input.forceActiveFocus()
                        root.bridgePasswordField.input.selectAll()
                    })
                } else if (answer.kind === "certificate" && answer.reason === "changed") {
                    // Bridge shows another certificate now: the person sees that one.
                    root.problem = null
                    root.findBridge()
                } else if (answer.kind === "connect" || answer.kind === "offline") {
                    root.problem = null
                    root.bridge = "notRunning"
                } else {
                    root.problem = answer
                }
                return
            }
            if (!answer.ok) {
                root.busy = ""
                root.problem = answer
                if (answer.kind === "not_found") root.edit()
                else if (answer.kind === "password" && answer.side === "imap") {
                    passwordField.input.forceActiveFocus()
                    passwordField.input.selectAll()
                }
                return
            }
            root.checked = answer
            root.user = answer.settings.user
            root.sentCopy = answer.settings.sent_copy
            if (!answer.can_move || !answer.has_archive) {
                root.busy = ""
                root.step = "limits"
            } else {
                // The calendar check or the save takes over the busy state (T7).
                root.afterCheck()
            }
        }
        function onCalendarFound(json) {
            if (root.busy !== "calendar") return
            root.busy = ""
            const answer = JSON.parse(json)
            if (answer.ok) {
                root.calendar = Object.assign(answer, { own: root.calendarRequest.own })
                root.save()
                return
            }
            root.calendarProblem = answer
            root.step = "calendar"
            Qt.callLater(root.focusStep)
        }
        function onSaved(json) {
            root.busy = ""
            const answer = JSON.parse(json)
            if (answer.ok) {
                root.addedName = answer.name
                root.connected = true
                connectedHold.restart()
                return
            }
            // The mail step shows why, with Try again.
            if (root.step === "calendar") root.goBack(root.mailStep)
            root.problem = { kind: answer.kind }
        }
        function onKeyringChecked(ready) {
            if (root.busy !== "keyring") return
            root.busy = ""
            if (!ready) {
                if (root.inBrowser)
                    root.googleError = { state: "keyring", text: root.keyringText, details: "" }
                else
                    root.problem = { kind: "keyring" }
                return
            }
            root.googleUrl = ""
            root.step = root.browserIssuer
            if (root.browserIssuer === "microsoft") MailService.addMicrosoftAccount()
            else MailService.addGmailAccount()
        }
    }

    // The browser sign-in for "Continue with Google" (`account` -1 is a new account).
    // `done` says "<name> added."; any other end goes back to Welcome with Google's words.
    Connections {
        target: MailService
        function onGoogleSignIn(account, state, text, url, details) {
            if (account !== -1 || root.step !== "google") return
            if (state === "browser") {
                root.googleUrl = url
                Qt.openUrlExternally(url)
                return
            }
            if (state === "waiting") return
            root.busy = ""
            if (state === "done") {
                // Saved first, as on the IMAP path: refresh() can close this screen. A Gmail
                // account's name is its address.
                const name = text.endsWith(" added.") ? text.slice(0, -" added.".length) : "Gmail"
                if (root.onboarding) root.holdFirstSync(name, name)
                else root.added(name, [])
                AccountSetup.refresh()
            } else if (state === "cancelled" || state === "replaced") {
                // The person asked for it: no message (G4).
                root.goBack(root.googleFrom)
            } else {
                // denied, wrongAccount, duplicate, timedOut, noClient, badClient, offline,
                // keyring, failed: Connecting shows it with its next step.
                root.googleError = { state: state, text: text, details: details }
                root.googleBlocked = false
                root.showDetails = false
            }
        }

        // "Continue with Microsoft" (`account` -1 is a new account). `signedIn` shows
        // "Add this account?"; `done` (after "Add account") says "<name> added."; any other end
        // shows Microsoft's words on the waiting card.
        function onMicrosoftSignIn(account, state, json) {
            if (account !== -1 || (root.step !== "microsoft" && root.step !== "microsoftConfirm")) return
            const step = JSON.parse(json)
            if (state === "browser") {
                root.googleUrl = step.url
                Qt.openUrlExternally(step.url)
                return
            }
            if (state === "waiting") return
            root.busy = ""
            if (state === "signedIn") {
                root.microsoftSignedIn = step
                root.step = "microsoftConfirm"
            } else if (state === "done") {
                const name = step.text.endsWith(" added.") ? step.text.slice(0, -" added.".length) : "Microsoft"
                if (root.onboarding) root.holdFirstSync(name, root.microsoftSignedIn ? root.microsoftSignedIn.address : name)
                else root.added(name, [])
                AccountSetup.refresh()
            } else if (state === "cancelled" || state === "replaced") {
                root.goBack(root.googleFrom)
            } else {
                // An error of the save comes back on the waiting card, with Try again.
                root.step = "microsoft"
                root.googleError = { state: state, text: step.text, details: step.details }
                root.showDetails = false
            }
        }
    }

    // The address stays editable: a change removes what was found for the old one (T5), and
    // Continue comes back.
    onAddressChanged: {
        if (step !== "address" || working) return
        found = null
        checked = null
        confirmed = false
        appPassword = false
        password = ""
        problem = null
    }
    // While Hyperbox connects, every field is read-only: focus leaves the field, so none looks
    // editable (Esc still cancels, a refused password focuses its field again).
    readonly property bool locked: connecting || connected
    onLockedChanged: if (locked) forceActiveFocus()
    onImapSecurityChanged: if (!imapPortField.typed) imapPort = imapSecurity === "tls" ? 993 : 143
    onSmtpSecurityChanged: if (!smtpPortField.typed) smtpPort = smtpSecurity === "tls" ? 465 : 587
    // A new step starts at the top of the page, with its title; then its first field comes
    // into view.
    onStepChanged: {
        page.contentY = 0
        Qt.callLater(focusStep)
        settle.restart()
    }
    onResultChanged: if (step === "address") Qt.callLater(focusStep)
    onWantsPasswordChanged: if (step === "address") Qt.callLater(focusStep)

    function focusStep() {
        if (locked) return
        switch (step) {
        case "welcome": root.googleButton.forceActiveFocus(); break
        case "address":
            if (working) break
            if (wantsPassword) passwordField.input.forceActiveFocus()
            else if (result !== "") primaryButton.forceActiveFocus()
            else addressField.input.forceActiveFocus()
            break
        case "manual": if (!imapHostField.input.activeFocus && !smtpHostField.input.activeFocus) imapHostField.input.forceActiveFocus(); break
        case "proton":
            if (working) break
            if (bridge === "password") bridgePasswordField.input.forceActiveFocus()
            else if (bridge === "looking") backButton.forceActiveFocus()
            else primaryButton.forceActiveFocus()
            break
        case "limits": primaryButton.forceActiveFocus(); break
        case "microsoftConfirm": primaryButton.forceActiveFocus(); break
        case "calendar":
            if (calendarKind === "password") calendarPasswordField.input.forceActiveFocus()
            else if (calendarAddressCard) calendarUrlField.input.forceActiveFocus()
            else if (calendarKind === "other_host") primaryButton.forceActiveFocus()
            break
        }
    }
    Component.onCompleted: {
        onboarding = firstRun
        focusStep()
    }

    // Esc never saves: on a calendar card it does nothing (Skip saves the account).
    Keys.onEscapePressed: if (step !== "calendar") back()
    Keys.onReturnPressed: if (step !== "welcome") primary()
    Keys.onEnterPressed: if (step !== "welcome") primary()

    // T4: the checks show only after delay-spinner (a known domain answers before it), then for
    // at least min-spinner.
    property bool lookingShown: false
    property double lookingSince: 0
    property var pendingFound: null
    Timer {
        running: root.busy === "finding" && !root.lookingShown
        interval: Theme.timing.delaySpinner
        onTriggered: {
            root.lookingSince = Date.now()
            root.lookingShown = true
        }
    }
    Timer {
        id: lookingHold
        onTriggered: root.applyFound(root.pendingFound)
    }
    onBusyChanged: if (busy !== "finding") lookingShown = false
    // SetupProton notRunning: Hyperbox looks for Bridge again every few seconds.
    Timer {
        running: root.step === "proton" && root.bridge === "notRunning" && !root.working
        interval: root.bridgeRetryAfter
        repeat: true
        onTriggered: root.findBridge()
    }

    // ---- The card ----

    // The status line of a passed test with a limit (ImapLimits; .hb-sync as a row).
    component StatusCard: T.Control {
        id: status
        property string title
        property string detail

        implicitWidth: Math.round(implicitContentWidth + leftPadding + rightPadding)
        implicitHeight: Math.round(implicitContentHeight + topPadding + bottomPadding)
        topPadding: 12
        bottomPadding: 12
        leftPadding: 14
        rightPadding: 14
        Accessible.role: Accessible.StatusBar
        Accessible.name: title

        background: Surface {
            level: Theme.shadow.card
            radius: Theme.radiusLg
            color: Theme.surfaceCard
        }
        contentItem: RowLayout {
            spacing: 10
            Icon { name: "check"; size: 16; color: Theme.fgMuted }
            ColumnLayout {
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                spacing: 2
                Label {
                    Layout.fillWidth: true
                    style: Theme.text.labelSm
                    elide: Text.ElideRight
                    text: status.title
                }
                Label {
                    Layout.fillWidth: true
                    style: Theme.text.caption
                    color: Theme.fgMuted
                    elide: Text.ElideRight
                    text: status.detail
                }
            }
        }
    }

    // The card is centered across. Its top is set once by the chooser (OnboardCard, motion T0):
    // the chooser's center at 45% of the window height, never closer than 24 px to the top, and
    // high enough that the tallest usual step (the app-password how-to of Fastmail, iCloud and
    // Yahoo, 683 px) fits below it. The top then stays for every step, so the lockup never moves;
    // a taller step (an error under the how-to) moves the card up only as far as necessary, with
    // its height. A window shorter than the card scrolls. A window resize sets the top again at once.
    readonly property alias page: page
    readonly property alias card: card
    property real chooserHeight: 0
    readonly property int tallestStep: 700
    readonly property real cardTop: Math.max(24, Math.min(Math.round(0.45 * page.height - chooserHeight / 2),
                                                          page.height - 24 - tallestStep))

    // A field that gets focus, or a banner that appears, scrolls into view in a short window.
    readonly property Item focusItem: Window.activeFocusItem
    onFocusItemChanged: Qt.callLater(ensureVisible, focusItem)
    onBannerChanged: settle.restart()
    // After the motion of a change.
    Timer {
        id: settle
        interval: Theme.duration.push * Theme.motionScale + Theme.duration.base + 20
        onTriggered: root.ensureVisible(root.banner !== null && problemBanner.visible ? problemBanner : root.focusItem)
    }
    function ensureVisible(item) {
        if (!item || item === root || !item.visible || page.contentHeight <= page.height) return
        const top = item.mapToItem(page.contentItem, 0, 0).y
        const bottom = top + item.height
        if (top < page.contentY + 24)
            page.contentY = Math.max(0, top - 24)
        else if (bottom > page.contentY + page.height - 24)
            page.contentY = Math.min(page.contentHeight - page.height, bottom + 24 - page.height)
    }

    Flickable {
        id: page
        anchors.fill: parent
        visible: cardFade.progress > 0
        enabled: root.scene === ""
        contentWidth: width
        contentHeight: Math.max(height, card.y + card.height + 24)
        boundsBehavior: Flickable.StopAtBounds
        clip: true

        OnboardCard {
            id: card
            // The modal case of ADR 0003: the card's place comes from the T0 rule.
            x: Math.round((page.width - width) / 2)
            y: Math.max(24, Math.min(root.cardTop, Math.round(page.height - 24 - height)))
            step: root.step
            stepWidth: root.step === "manual" ? 560 : 440
            // The first-run chooser's height: the boards place "Add another account" (with its
            // Cancel row) by it too.
            function chooser() { return implicitHeight - (root.firstRun ? 0 : actionsRow.Layout.preferredHeight + 24) }
            onImplicitHeightChanged: if (root.step === "welcome" && root.banner === null && !held) root.chooserHeight = chooser()
            Component.onCompleted: root.chooserHeight = chooser()
            // The signed-in address is in fg, weight 500 (SetupMicrosoft done).
            bodyFormat: root.step === "microsoftConfirm" ? Text.RichText : Text.PlainText

            title: root.step === "calendar" ? root.calendarTitle
                : root.step === "welcome" ? (root.firstRun ? qsTr("Add your first account") : qsTr("Add another account"))
                : root.step === "address" ? qsTr("Other provider")
                : root.step === "proton" ? (root.bridge === "trust" ? qsTr("Trust the Bridge certificate") : qsTr("Add Proton Mail"))
                : root.inBrowser ? qsTr("Continue in your browser")
                : root.step === "microsoftConfirm" ? qsTr("Add this account?")
                : root.step === "manual" ? qsTr("Server settings")
                : qsTr("Almost ready")
            body: root.step === "calendar" ? root.calendarBody
                : root.step === "welcome" ? root.chooserBody
                : root.step === "address" ? qsTr("Hyperbox finds your provider from your address.")
                : root.step === "proton" ? (root.bridge === "trust" ? qsTr("Bridge makes its own certificate, so no authority can vouch for it. Hyperbox trusts it for Bridge on this computer only, and stops if it ever changes.")
                    : root.bridge === "password" ? qsTr("Type your Proton address and the password from Bridge.")
                    : qsTr("Proton encrypts your mail, so mail apps read it through Proton Mail Bridge, an app from Proton. Bridge runs on this computer, and Hyperbox connects only to it."))
                : root.inBrowser ? root.browserBody
                : root.step === "microsoftConfirm" ? qsTr("Microsoft signed you in as %1.")
                    .arg("<span style=\"color: %1; font-weight: 500\">%2</span>".arg(Theme.fg).arg(root.escaped(root.microsoftSignedIn ? root.microsoftSignedIn.address : "")))
                : root.step === "manual" ? (root.found && root.found.source !== "none"
                    ? qsTr("Check the settings for %1. Your provider’s help pages list them.").arg(root.domain)
                    : qsTr("We couldn’t find published settings for %1. Check the suggested servers with your provider before connecting.").arg(root.domain))
                : qsTr("The connection works. One thing to know first.")

            // F1 Welcome (SetupChooser) for another account: the first-run chooser's buttons.
            OnboardRow {
                card: card
                shown: root.step === "welcome"
                gap: 24
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 12
                    OnboardRow {
                        card: card
                        shown: root.banner !== null
                        gap: 12
                        Banner {
                            Layout.fillWidth: true
                            tone: root.banner ? root.banner.tone : ""
                            icon: root.banner ? root.banner.icon : "alert"
                            text: root.banner ? root.banner.text : ""
                        }
                    }
                    ProviderButtons {
                        id: cardChooser
                        Layout.fillWidth: true
                        working: root.working
                        onPicked: key => root.pick(key)
                    }
                }
            }

            // Signing in in the browser (Connecting, SetupMicrosoft waiting).
            OnboardRow {
                card: card
                shown: root.inBrowser && root.googleError === null
                gap: 24
                RowLayout {
                    spacing: 10
                    Accessible.role: Accessible.StatusBar
                    Spinner { size: 14; decorative: true }
                    Label {
                        style: Theme.text.caption
                        color: Theme.fgMuted
                        text: root.step === "microsoft" ? qsTr("Waiting for Microsoft…") : qsTr("Waiting for Google…")
                    }
                }
            }

            // "Add this account?" (SetupMicrosoft done): the parts and their servers. Hyperbox
            // reads the primary calendar alone (Graph's delta has no other).
            OnboardRow {
                card: card
                shown: root.step === "microsoftConfirm"
                gap: 24
                SetupSteps {
                    id: microsoftSteps
                    Layout.fillWidth: true
                    steps: root.microsoftSignedIn ? [
                        { state: "done", label: qsTr("Mail"), meta: root.microsoftSignedIn.mail },
                        { state: "done", label: qsTr("Sending"), meta: root.microsoftSignedIn.sending },
                        { state: "done", label: qsTr("Calendar"), meta: qsTr("1 calendar") }
                    ] : []
                }
            }

            // G2 and G4: what went wrong (or may have), and the IMAP path as a way out.
            OnboardRow {
                card: card
                shown: root.inBrowser && root.googleBanner !== null
                gap: 24
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 8
                    Banner {
                        id: googleBannerItem
                        Layout.fillWidth: true
                        tone: root.googleBanner ? root.googleBanner.tone : ""
                        icon: root.googleBanner ? root.googleBanner.icon : "info"
                        text: root.googleBanner ? root.googleBanner.text : ""
                    }
                    RowLayout {
                        visible: root.offersAppPassword || root.hasDetails
                        spacing: 8
                        Button {
                            id: appPasswordButton
                            visible: root.offersAppPassword
                            variant: "ghost"
                            size: "sm"
                            icon.name: "lock"
                            text: qsTr("Use an app password")
                            onClicked: root.useAppPassword()
                        }
                        Button {
                            id: detailsButton
                            visible: root.hasDetails
                            variant: "ghost"
                            size: "sm"
                            text: root.showDetails ? qsTr("Hide details") : qsTr("Details")
                            onClicked: root.showDetails = !root.showDetails
                        }
                    }
                    Label {
                        visible: root.showDetails && root.hasDetails
                        Layout.fillWidth: true
                        style: Theme.text.caption
                        color: Theme.fgMuted
                        wrapMode: Text.WordWrap
                        text: root.googleError ? root.googleError.details : ""
                    }
                }
            }

            // SetupAddress: the address. It stays editable: a change starts again (T5).
            OnboardRow {
                card: card
                shown: root.step === "address"
                gap: 24
                TextField {
                    id: addressField
                    Layout.fillWidth: true
                    label: qsTr("Email address")
                    icon: "mail"
                    placeholderText: "name@example.com"
                    readOnly: root.working || root.connected
                    error: root.problemKind === "invalid" ? qsTr("Type a full email address, for example name@example.com.") : ""
                    text: root.address
                    onTextChanged: root.address = text
                }
            }

            // ImapCustom: the address and the login name side by side, then each server with
            // its port and its security.
            OnboardRow {
                card: card
                shown: root.step === "manual"
                gap: 24
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 14
                    GridLayout {
                        Layout.fillWidth: true
                        columns: 2
                        columnSpacing: 8
                        TextField {
                            Layout.fillWidth: true
                            Layout.preferredWidth: 1
                            label: qsTr("Email address")
                            readOnly: true
                            text: root.address
                        }
                        TextField {
                            Layout.fillWidth: true
                            Layout.preferredWidth: 1
                            label: qsTr("User name")
                            readOnly: root.working || root.connected
                            text: root.user
                            onTextChanged: root.user = text
                        }
                    }
                    GridLayout {
                        Layout.fillWidth: true
                        columns: 3
                        columnSpacing: 8
                        rowSpacing: 14

                        TextField {
                            id: imapHostField
                            Layout.fillWidth: true
                            Layout.alignment: Qt.AlignTop
                            label: qsTr("IMAP server")
                            readOnly: root.working || root.connected
                            error: root.problemKind === "not_found" && !root.sendingProblem
                                ? qsTr("Hyperbox can’t find %1. Check the server name.").arg(root.imapHost) : ""
                            text: root.imapHost
                            onTextChanged: root.imapHost = text
                        }
                        PortField {
                            id: imapPortField
                            readOnly: root.working || root.connected
                            port: root.imapPort
                            onEdited: value => root.imapPort = value
                        }
                        Segmented {
                            id: imapSecurityField
                            Layout.alignment: Qt.AlignTop
                            Layout.topMargin: 26
                            label: qsTr("IMAP server security")
                            enabled: !root.working && !root.connected
                            options: [{ value: "tls", label: "TLS" }, { value: "starttls", label: "STARTTLS" }]
                            value: root.imapSecurity
                            onActivated: v => root.imapSecurity = v
                        }
                        TextField {
                            id: smtpHostField
                            Layout.fillWidth: true
                            Layout.alignment: Qt.AlignTop
                            label: qsTr("SMTP server")
                            readOnly: root.working || root.connected
                            error: root.problemKind === "not_found" && root.sendingProblem
                                ? qsTr("Hyperbox can’t find %1. Check the server name.").arg(root.smtpHost) : ""
                            text: root.smtpHost
                            onTextChanged: root.smtpHost = text
                        }
                        PortField {
                            id: smtpPortField
                            readOnly: root.working || root.connected
                            port: root.smtpPort
                            onEdited: value => root.smtpPort = value
                        }
                        Segmented {
                            id: smtpSecurityField
                            Layout.alignment: Qt.AlignTop
                            Layout.topMargin: 26
                            label: qsTr("SMTP server security")
                            enabled: !root.working && !root.connected
                            options: [{ value: "tls", label: "TLS" }, { value: "starttls", label: "STARTTLS" }]
                            value: root.smtpSecurity
                            onActivated: v => root.smtpSecurity = v
                        }
                    }
                }
            }

            // SetupAddress looking: the checks, after delay-spinner (T4).
            OnboardRow {
                card: card
                shown: root.step === "address" && root.lookingShown
                gap: 24
                SetupSteps {
                    id: lookingSteps
                    Layout.fillWidth: true
                    steps: [
                        { state: "done", label: qsTr("Known providers"), meta: qsTr("no match") },
                        { state: "run", label: qsTr("Mail server records of %1…").arg(root.domain) },
                        { state: "wait", label: qsTr("Settings published by %1").arg(root.domain) }
                    ]
                }
            }

            // SetupAddress: "<Provider> account found" and what to do next (T5).
            OnboardRow {
                card: card
                shown: root.foundInfo !== null && !root.folded
                gap: 24
                HelpCard {
                    id: foundCard
                    Layout.fillWidth: true
                    icon: root.foundInfo ? root.foundInfo.icon : ""
                    tone: root.foundInfo ? root.foundInfo.tone : ""
                    title: root.foundInfo ? root.foundInfo.title : ""
                    subtitle: root.foundInfo ? root.foundInfo.subtitle : ""
                    text: root.foundInfo ? root.foundInfo.text : ""
                    steps: root.foundInfo ? root.foundInfo.steps : []
                    facts: root.foundInfo ? root.foundInfo.facts : []
                    headAction: root.foundInfo ? root.foundInfo.action : ""
                    onHeadActionClicked: Qt.openUrlExternally(root.helpPage("app_password"))
                }
            }
            // SetupAddress connecting and done: the how-to folds into the card head.
            OnboardRow {
                card: card
                shown: root.foundInfo !== null && root.folded
                gap: 24
                HelpCard {
                    id: foundHead
                    Layout.fillWidth: true
                    icon: root.foundInfo ? root.foundInfo.icon : ""
                    tone: root.foundInfo ? root.foundInfo.tone : ""
                    title: root.foundInfo ? root.foundInfo.title : ""
                    subtitle: root.foundInfo ? root.foundInfo.subtitle : ""
                }
            }

            // SetupProton looking and notRunning: how to set up Bridge.
            OnboardRow {
                card: card
                shown: root.step === "proton" && (root.bridge === "looking" || root.bridge === "notRunning")
                gap: 24
                HelpCard {
                    id: bridgeHelp
                    Layout.fillWidth: true
                    title: qsTr("Set up Bridge")
                    headAction: qsTr("Get Bridge")
                    steps: [qsTr("Install Proton Mail Bridge and open it."),
                            qsTr("Sign in to your Proton account in Bridge."),
                            qsTr("Keep Bridge open. Hyperbox finds it.")]
                    onHeadActionClicked: Qt.openUrlExternally(root.helpPage("app_password"))
                }
            }
            OnboardRow {
                card: card
                shown: root.step === "proton" && root.bridge === "looking"
                gap: 24
                RowLayout {
                    spacing: 10
                    Accessible.role: Accessible.StatusBar
                    Spinner { size: 14; decorative: true }
                    Label {
                        style: Theme.text.caption
                        color: Theme.fgMuted
                        text: qsTr("Looking for Bridge on this computer…")
                    }
                }
            }
            // notRunning, password: what Hyperbox found on this computer.
            OnboardRow {
                card: card
                shown: root.step === "proton" && (root.bridge === "notRunning" || root.bridge === "password")
                gap: 24
                SetupSteps {
                    id: bridgeSteps
                    Layout.fillWidth: true
                    steps: root.bridge === "notRunning"
                        ? [{ state: "warn", label: qsTr("Bridge is not running on this computer"),
                             detail: qsTr("Open Bridge, then click Try again. Hyperbox also checks again every few seconds.") }]
                        : [{ state: "done", label: qsTr("Bridge is running on this computer"), meta: root.imapHost }]
                }
            }
            OnboardRow {
                card: card
                shown: root.step === "proton" && root.bridge === "password"
                gap: 24
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 14
                    TextField {
                        id: bridgeAddressField
                        Layout.fillWidth: true
                        label: qsTr("Email address")
                        icon: "mail"
                        readOnly: root.working
                        error: root.problemKind === "invalid" ? qsTr("Type a full email address, for example name@example.com.") : ""
                        text: root.address
                        onTextChanged: root.address = text
                    }
                    TextField {
                        id: bridgePasswordField
                        Layout.fillWidth: true
                        label: qsTr("Bridge password")
                        icon: "lock"
                        echoMode: TextInput.Password
                        readOnly: root.working
                        hint: qsTr("Not your Proton password. In Bridge, select your account, open Mailbox details and copy the password.")
                        error: root.bridgePasswordError
                        text: root.password
                        onTextChanged: {
                            root.password = text
                            if (root.problemKind === "password") root.problem = null
                        }
                    }
                }
            }
            // trust: the certificate, its fingerprint under Details.
            OnboardRow {
                card: card
                shown: root.step === "proton" && root.bridge === "trust"
                gap: 24
                HelpCard {
                    id: bridgeCard
                    Layout.fillWidth: true
                    title: qsTr("Proton Mail Bridge")
                    facts: root.bridgeFacts
                    details: root.bridgeDetails
                }
            }

            // ImapLimits: connected, with a limit to know about (F14).
            OnboardRow {
                card: card
                shown: root.step === "limits"
                gap: 24
                StatusCard {
                    id: statusCard
                    Layout.fillWidth: true
                    title: qsTr("Connected to %1").arg(root.domain)
                    detail: root.imapHost + " · " + root.smtpHost
                }
            }

            OnboardRow {
                card: card
                shown: root.banner !== null && ["address", "manual", "limits", "proton"].includes(root.step)
                gap: 24
                Banner {
                    id: problemBanner
                    Layout.fillWidth: true
                    tone: root.banner ? root.banner.tone : ""
                    icon: root.banner ? root.banner.icon : "alert"
                    text: root.banner ? root.banner.text : ""
                    action: root.banner ? root.banner.action : ""
                    onActionClicked: root.edit()
                }
            }

            OnboardRow {
                card: card
                shown: (root.step === "address" && root.wantsPassword) || root.step === "manual"
                gap: 24
                // The server form's rows are 14 px apart (ImapCustom).
                margin: root.step === "manual" ? -10 : 0
                TextField {
                    id: passwordField
                    Layout.fillWidth: true
                    label: root.preset !== "" ? qsTr("App password") : qsTr("Password")
                    icon: "lock"
                    echoMode: TextInput.Password
                    placeholderText: root.preset === "gmail" ? qsTr("16 letters") : ""
                    readOnly: root.working || root.connected
                    hint: root.preset === "" ? root.help[""] : ""
                    error: root.passwordError
                    text: root.password
                    onTextChanged: root.password = text
                }
            }

            // SetupAddress connecting and done: each check ends when its server answers (T7).
            OnboardRow {
                card: card
                shown: (root.connecting || root.connected) && ["address", "manual", "limits", "proton"].includes(root.step)
                gap: 24
                SetupSteps {
                    id: connectSteps
                    Layout.fillWidth: true
                    steps: {
                        const checking = root.busy === "imap" || root.busy === "smtp"
                        const list = [
                            { state: root.busy === "imap" ? "run" : "done", label: qsTr("Mail"), meta: root.imapHost },
                            { state: root.busy === "imap" ? "wait" : root.busy === "smtp" ? "run" : "done", label: qsTr("Sending"), meta: root.smtpHost }
                        ]
                        if (root.wantsCalendar) {
                            const count = root.calendar ? root.calendar.calendars.length : 0
                            list.push({
                                state: root.calendar ? "done" : checking ? "wait" : "run", label: qsTr("Calendar"),
                                meta: root.calendar ? (count === 1 ? qsTr("1 calendar") : qsTr("%1 calendars").arg(count))
                                    : root.busy === "calendar" ? root.calendarStart : ""
                            })
                        }
                        return list
                    }
                }
            }

            // F14: the limit.
            OnboardRow {
                card: card
                shown: root.step === "limits"
                gap: 24
                Banner {
                    Layout.fillWidth: true
                    icon: "archive"
                    text: root.checked && !root.checked.can_move
                        ? qsTr("This server can’t move mail safely. You can read and send mail; Archive and Move are off for this account.")
                        : qsTr("This account has no Archive folder. Archive is off until you make one on the server.")
                }
            }

            // SetupCalendar: the account being added, then what the calendar needs.
            OnboardRow {
                card: card
                shown: root.step === "calendar"
                gap: 24
                AccountName {
                    tone: AccountSetup.nextTone()
                    name: root.providerName
                    address: root.address.trim()
                }
            }
            // notFound, checking, notCalendar: the calendar address.
            OnboardRow {
                card: card
                shown: root.step === "calendar" && root.calendarAddressCard
                gap: 24
                TextField {
                    id: calendarUrlField
                    Layout.fillWidth: true
                    label: qsTr("Calendar address")
                    icon: "calendar"
                    placeholderText: "https://dav.example.com/"
                    readOnly: root.working || root.connected
                    error: root.working ? ""
                        : root.calendarKind === "not_calendar" ? qsTr("%1 answered, but it has no calendars. Check the address with your provider.").arg(root.calendarHost)
                        : root.calendarKind === "invalid" ? qsTr("Enter the full address, starting with https://.")
                        : ""
                    text: root.calendarUrl
                    onTextChanged: root.calendarUrl = text
                }
            }
            OnboardRow {
                card: card
                shown: root.step === "calendar" && root.calendarAddressCard && root.busy === "calendar"
                gap: 24
                SetupSteps {
                    Layout.fillWidth: true
                    steps: [{ state: "run", label: qsTr("Checking %1…").arg(root.checkingHost) }]
                }
            }
            OnboardRow {
                card: card
                shown: root.step === "calendar" && root.calendarKind === "offline" && !root.working
                gap: 24
                Banner {
                    Layout.fillWidth: true
                    tone: "warning"
                    icon: "wifi-off"
                    text: qsTr("You’re offline. Connect to the internet.")
                }
            }
            // otherHost and password: what the person says yes to, or how to make the password.
            OnboardRow {
                card: card
                shown: root.step === "calendar" && (root.calendarKind === "other_host"
                    || (root.calendarKind === "password" && root.preset === "fastmail"))
                gap: 24
                HelpCard {
                    id: calendarHelp
                    Layout.fillWidth: true
                    title: root.calendarKind === "password" ? qsTr("Make a calendar password") : ""
                    headAction: root.calendarKind === "password" ? qsTr("Open Fastmail") : ""
                    facts: root.calendarKind === "other_host"
                        ? [{ label: qsTr("You typed"), value: root.domain }, { label: qsTr("Calendars"), value: qsTr("%1 · TLS").arg(root.calendarHost) }]
                        : []
                    steps: root.calendarKind === "password"
                        ? [[qsTr("In Fastmail, open "), { path: qsTr("Settings › Privacy & Security › App passwords") }, "."],
                           [qsTr("Make a new app password with "), { strong: qsTr("Calendars") }, qsTr(" or "), { strong: qsTr("Mail, Contacts & Calendars") }, "."],
                           qsTr("Paste it below.")]
                        : []
                    onHeadActionClicked: Qt.openUrlExternally(root.helpPage("app_password"))
                }
            }
            OnboardRow {
                card: card
                shown: root.step === "calendar" && root.calendarKind === "password"
                gap: 24
                TextField {
                    id: calendarPasswordField
                    Layout.fillWidth: true
                    label: qsTr("Calendar app password")
                    icon: "lock"
                    echoMode: TextInput.Password
                    readOnly: root.working || root.connected
                    text: root.calendarPassword
                    onTextChanged: root.calendarPassword = text
                }
            }

            // Back or Cancel, followed by the step's primary action when there is one.
            OnboardRow {
                id: actionsRow
                card: card
                shown: root.step !== "welcome" || !root.firstRun
                gap: 24
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 8
                    Button {
                        id: editButton
                        visible: root.step === "address" && (root.result === "unverified" || root.result === "settings")
                            && !root.connecting && !root.connected
                        variant: "ghost"
                        size: "lg"
                        text: qsTr("Edit")
                        onClicked: root.edit()
                    }
                    Button {
                        id: googleInsteadButton
                        visible: root.result === "gmailPassword" && !root.connecting && !root.connected
                        variant: "ghost"
                        size: "lg"
                        text: qsTr("Sign in with Google instead")
                        onClicked: root.signInInstead()
                    }
                    Button {
                        id: anotherAccountButton
                        visible: root.step === "microsoftConfirm"
                        variant: "ghost"
                        size: "lg"
                        text: qsTr("Use another account")
                        enabled: root.busy !== "saving"
                        onClicked: root.useAnotherAccount()
                    }
                    Item { Layout.fillWidth: true }
                    Button {
                        id: backButton
                        visible: root.step !== "microsoftConfirm" && !root.connected
                        variant: "ghost"
                        size: "lg"
                        text: root.step === "calendar" ? qsTr("Skip")
                            : (root.working && root.busy !== "keyring") || root.inBrowser || root.step === "welcome" ? qsTr("Cancel") : qsTr("Back")
                        enabled: root.busy !== "cancelling" && root.busy !== "saving"
                        onClicked: root.back()
                    }
                    Button {
                        id: primaryButton
                        // On Connecting only after an error; a bad client file has no new try.
                        visible: root.step !== "welcome" && !(root.step === "proton" && root.bridge === "looking") && (!root.inBrowser
                            || (root.googleError !== null && root.googleError.state !== "badClient"))
                        variant: "primary"
                        size: "lg"
                        icon.name: root.connected ? "check"
                            : root.result === "google" ? "google" : root.result === "microsoft" ? "microsoft" : ""
                        enabled: root.primaryEnabled
                        loading: root.primaryLoading
                        loadingLabel: root.primaryLoadingText
                        text: root.primaryText
                        onClicked: root.primary()
                    }
                    Button {
                        id: openAgainButton
                        visible: root.inBrowser && root.googleError === null
                        size: "lg"
                        icon.name: "external"
                        enabled: root.googleUrl !== ""
                        text: qsTr("Open the browser again")
                        onClicked: Qt.openUrlExternally(root.googleUrl)
                    }
                }
            }
        }
    }

    // ---- First-run pages (artboard MailOnboard) ----

    // The full-window page on show: welcome | waiting | syncing | done, or "" for the card.
    readonly property string scene: hold !== "" ? hold
        : !onboarding ? ""
        : step === "welcome" ? "welcome"
        : inBrowser && googleError === null ? "waiting" : ""
    // The page's words and parts: the last page, also while it fades out.
    property string shownScene: ""
    onSceneChanged: {
        if (scene !== "") shownScene = scene
        // The card took its new step behind the page: it shows it at once, with no motion.
        else Qt.callLater(card.jump)
    }
    // The card and the page cross-fade; the card leaves at once, so its new words never show
    // on the way out.
    WorkspaceTransition { id: sceneFade; shown: root.scene !== ""; target: scenePage }
    WorkspaceTransition { id: cardFade; shown: root.scene === ""; animate: root.scene === ""; target: page }

    readonly property string chooserBody: qsTr("Read Gmail, Outlook, iCloud and all your other mail in one fast inbox.")
    readonly property string browserBody: browserIssuer === "microsoft"
        ? qsTr("Sign in to Microsoft, then come back.") : qsTr("Sign in to Google, then come back.")
    readonly property var sceneCopy: ({
        welcome: [qsTr("Add your first account"), chooserBody],
        waiting: [qsTr("Continue in your browser"), browserBody],
        syncing: [qsTr("Getting your mail"), qsTr("Your newest mail comes first.")],
        done: [qsTr("Your inbox is ready"), qsTr("%1 is on this computer.").arg(addedAddress)]
    })
    // A problem on the chooser (the keyring), or Google's "Access blocked" hint while it waits.
    readonly property var sceneBanner: shownScene === "welcome" ? banner : shownScene === "waiting" ? googleBanner : null

    Flickable {
        id: scenePage
        anchors.fill: parent
        visible: sceneFade.progress > 0
        enabled: root.scene !== ""
        contentWidth: width
        contentHeight: Math.max(height, sceneLayout.implicitHeight)
        boundsBehavior: Flickable.StopAtBounds
        clip: true

        // The column sits a little above the middle of the free space: 2 parts above, 3 below,
        // as CSS flex shares it (Qt's stretch factors would share only what is left after each
        // gap's minimum).
        ColumnLayout {
            id: sceneLayout
            width: scenePage.width
            height: scenePage.contentHeight
            spacing: 0
            Item { Layout.preferredHeight: Math.max(Theme.space6, 0.4 * (scenePage.height - sceneColumn.implicitHeight)) }
            ColumnLayout {
                id: sceneColumn
                Layout.alignment: Qt.AlignHCenter
                Layout.leftMargin: 32
                Layout.rightMargin: 32
                Layout.maximumWidth: 380
                spacing: 0

                Loader {
                    Layout.alignment: Qt.AlignHCenter
                    Layout.preferredWidth: 200
                    Layout.preferredHeight: 228
                    active: scenePage.visible
                    sourceComponent: OnboardScene {
                        kind: "mail"
                        size: 200
                        ground: root.islands ? Theme.island : Theme.canvas
                        mode: ({ welcome: "idle", waiting: "waiting", syncing: "syncing", done: "done" })[root.shownScene] ?? "idle"
                    }
                }
                ColumnLayout {
                    id: sceneWords
                    Layout.alignment: Qt.AlignHCenter
                    Layout.fillWidth: true
                    Layout.topMargin: 16
                    spacing: 6
                    // The done words rise 4 px as they fade in, from 600 ms.
                    property real shown: 1
                    opacity: shown
                    transform: Translate { y: 4 * (1 - sceneWords.shown) }
                    SequentialAnimation {
                        running: root.hold === "done" && Theme.motionScale > 0
                        PropertyAction { target: sceneWords; property: "shown"; value: 0 }
                        PauseAnimation { duration: 600 * Theme.motionScale }
                        NumberAnimation {
                            target: sceneWords; property: "shown"; to: 1; duration: 400 * Theme.motionScale
                            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
                        }
                    }
                    Label {
                        id: sceneTitle
                        Layout.fillWidth: true
                        horizontalAlignment: Text.AlignHCenter
                        wrapMode: Text.WordWrap
                        style: Theme.text.title
                        color: Theme.fg
                        text: root.sceneCopy[root.shownScene]?.[0] ?? ""
                        Accessible.role: Accessible.Heading
                    }
                    Label {
                        id: sceneBody
                        Layout.fillWidth: true
                        horizontalAlignment: Text.AlignHCenter
                        wrapMode: Text.WordWrap
                        style: Theme.text.body
                        color: Theme.fgMuted
                        text: root.sceneCopy[root.shownScene]?.[1] ?? ""
                    }
                }
                Banner {
                    visible: root.sceneBanner !== null
                    Layout.fillWidth: true
                    Layout.topMargin: 24
                    tone: root.sceneBanner ? root.sceneBanner.tone : ""
                    icon: root.sceneBanner ? root.sceneBanner.icon : "alert"
                    text: root.sceneBanner ? root.sceneBanner.text : ""
                }
                ProviderButtons {
                    id: sceneChooser
                    visible: root.shownScene === "welcome"
                    Layout.alignment: Qt.AlignHCenter
                    Layout.topMargin: 28
                    Layout.fillWidth: false
                    Layout.preferredWidth: 300
                    working: root.working
                    onPicked: key => root.pick(key)
                }
                RowLayout {
                    visible: root.shownScene === "waiting"
                    Layout.alignment: Qt.AlignHCenter
                    Layout.topMargin: 24
                    spacing: 8
                    Button {
                        id: sceneAppPassword
                        visible: root.offersAppPassword
                        variant: "ghost"
                        size: "lg"
                        icon.name: "lock"
                        text: qsTr("Use an app password")
                        onClicked: root.useAppPassword()
                    }
                    Button {
                        id: sceneCancel
                        size: "lg"
                        text: qsTr("Cancel")
                        enabled: root.busy !== "cancelling"
                        onClicked: root.back()
                    }
                }
            }
            Item { Layout.fillHeight: true; Layout.minimumHeight: Theme.space6 }
        }
        WheelScroller { flickable: scenePage; enabled: scenePage.contentHeight > scenePage.height }

        // The hand-off: the column fades out (200 ms, ease-exit) while the inbox comes.
        ParallelAnimation {
            id: sceneLeave
            NumberAnimation {
                target: sceneColumn; property: "opacity"; to: 0; duration: 200 * Theme.motionScale
                easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit
            }
            NumberAnimation {
                target: sceneColumn; property: "scale"; to: 0.98; duration: 200 * Theme.motionScale
                easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit
            }
        }
    }

    // The chooser's three choices (artboard MailOnboard welcome): Google first and filled, then
    // Microsoft, then Other provider as a ghost.
    component ProviderButtons: ColumnLayout {
        property bool working: false
        readonly property alias google: google
        readonly property alias microsoft: microsoft
        readonly property alias other: other
        signal picked(string key)
        spacing: 8
        Button {
            id: google
            Layout.fillWidth: true
            variant: "primary"
            size: "lg"
            icon.name: "google"
            text: qsTr("Continue with Google")
            enabled: !parent.working
            onClicked: parent.picked("google")
        }
        Button {
            id: microsoft
            Layout.fillWidth: true
            size: "lg"
            icon.name: "microsoft"
            text: qsTr("Continue with Microsoft")
            enabled: !parent.working
            onClicked: parent.picked("microsoft")
        }
        Button {
            id: other
            Layout.fillWidth: true
            variant: "ghost"
            size: "lg"
            icon.name: "mail"
            text: qsTr("Other provider")
            enabled: !parent.working
            onClicked: parent.picked("other")
        }
    }

    // A port: digits only; once the person types one, the security no longer changes it.
    component PortField: TextField {
        property int port
        property bool typed: false
        signal edited(int value)
        Layout.preferredWidth: 76
        Layout.minimumWidth: 76
        Layout.maximumWidth: 76
        Layout.alignment: Qt.AlignTop
        label: qsTr("Port")
        text: String(port)
        input.validator: IntValidator { bottom: 1; top: 65535 }
        input.onTextEdited: {
            typed = true
            const value = parseInt(input.text)
            if (value > 0) edited(value)
        }
    }
}
