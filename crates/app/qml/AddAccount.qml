import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox
import Hyperbox.Ui

// Adding an account: first-run setup and "add account" (journey spec
// the guided setup for every provider).
// Artboard MailOnboard (Hyperbox Screens): one page for the whole flow. The onboarding scene and
// its words stay; under them one 320 px slot holds the step (welcome, address, checking, password,
// wrong, manual, proton, confirm, calendar, waiting, syncing, done). The states with no board of
// their own keep the parts of SetupAddress, ImapLimits, SetupCalendar, SetupMicrosoft and
// SetupProton in that slot: what Hyperbox found, the limits, the calendar on another host, the
// Bridge certificate, the browser sign-in that ended badly.
//
// The slot follows `step`, `busy` and `problem` (`view`). Google and Microsoft sign in in the
// browser with no lookup. "Other provider" finds the provider from the address (AccountSetup.find,
// ADR 0016 D8) and shows what it found in place: an app-password provider with its how-to and the
// password, a Google or Microsoft domain to sign in with, Proton Mail Bridge, servers to confirm,
// or no settings. Proton reads Bridge's certificate with no sign-in (AccountSetup.findBridge); the
// person trusts it, and the check and the saved account accept only that certificate.
// AccountSetup tests the servers, finds the CalDAV calendar (no pick step: every calendar found
// is connected) and saves the account; the Google and Microsoft paths call MailService.
// A step change cross-fades the words and the slot in place; the scene follows the step and
// never leaves. After the first account is saved, first-run setup holds the page: "Getting your
// mail" until its newest mail is in, then the done sequence and the hand-off to the inbox (`added`).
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
    // Opens a page in the browser; a test puts its own function here.
    property var openUrl: url => Qt.openUrlExternally(url)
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
            return { tone: "", icon: "info", text: qsTr("If Google says “Access blocked”, your account is not on the Hyperbox test list yet. You can add Gmail with an app password.") }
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

    // For the tests: the controls they click and read.
    readonly property Item googleButton: chooser.google
    readonly property Item microsoftButton: chooser.microsoft
    readonly property Item otherButton: chooser.other
    readonly property alias cancelButton: sceneCancel
    readonly property alias scenePage: scenePage
    readonly property Item sceneItem: sceneLoader.item
    readonly property alias sceneAppPasswordButton: sceneAppPassword
    readonly property Item sceneTitle: sceneWords.titleItem
    readonly property Item sceneBody: sceneWords.bodyItem
    readonly property alias lookingSteps: lookingSteps
    readonly property alias foundCard: foundCard
    readonly property alias editButton: editButton
    readonly property alias settingsLink: settingsLink
    readonly property alias openAgainLink: openAgainLink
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
    readonly property alias detailsButton: detailsButton
    readonly property alias calendarUrlField: calendarUrlField
    readonly property alias calendarHelp: calendarHelp
    readonly property alias calendarFacts: calendarFacts
    readonly property alias calendarPasswordField: calendarPasswordField
    readonly property alias bridgeHelp: bridgeHelp
    readonly property alias bridgeSteps: bridgeSteps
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
        if (appPasswordHint !== "") return "provider"
        return unverified ? "unverified" : "settings"
    }
    // The address step asks for the password.
    readonly property bool wantsPassword: ["provider", "gmailPassword", "settings"].includes(result) || (result === "unverified" && confirmed)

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
        : preset === "gmail" ? qsTr("Gmail did not accept this password. Use an app password, not your Google password.")
        : qsTr("%1 did not accept this password. Check it, or make a new one.").arg(providerName)

    // The providers that need an app password (MailOnboard password): the hint under the field.
    // "Open <Provider> settings" opens the profile's page.
    readonly property var appPasswordHints: ({
        fastmail: qsTr("Fastmail needs an app password for mail apps. Make one in your Fastmail settings."),
        icloud: qsTr("Apple needs an app-specific password for mail apps. Make one in your Apple Account."),
        yahoo: qsTr("Yahoo needs an app password for mail apps. Make one in your Yahoo account security settings.")
    })
    readonly property string appPasswordHint: appPasswordHints[preset] ?? ""
    function helpPage(name) {
        return found && found.help ? found.help[name] ?? "" : ""
    }

    function serverFact(s) {
        return s.host + " · " + s.port + " · " + (s.security === "tls" ? "TLS" : "STARTTLS")
    }
    // What Hyperbox found, and what to do next: the title over the scene, the rest in a help card.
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
                text: appPasswordHint, facts: []
            }
        case "google":
        case "gmailPassword":
            return {
                icon: "google", tone: "", title: qsTr("Google account found"),
                subtitle: known ? qsTr("From the known providers") : qsTr("%1 uses Google Workspace").arg(domain),
                text: result === "google" ? browser.arg("Google") : help.gmail, facts: []
            }
        case "microsoft":
            return {
                icon: "microsoft", tone: "", title: qsTr("Microsoft account found"),
                subtitle: known ? qsTr("From the known providers") : qsTr("%1 uses %2").arg(domain).arg(providerName),
                text: browser.arg("Microsoft"), facts: []
            }
        case "proton":
            // A custom domain found by its mail server records: DNS has no proof, so the
            // person says yes to Bridge on this computer before Hyperbox connects to it.
            return known ? {
                icon: "check", tone: "success", title: qsTr("Proton account found"), subtitle: qsTr("From the known providers"),
                text: qsTr("Proton Mail works in Hyperbox through Proton Mail Bridge, an app from Proton that runs on this computer. The next step shows how to set it up."),
                facts: []
            } : {
                icon: "alert", tone: "warning", title: qsTr("Proton account found"),
                subtitle: qsTr("From the mail server records of %1").arg(domain),
                text: qsTr("Proton Mail works in Hyperbox through Proton Mail Bridge on this computer. Continue only if you use Bridge here: Hyperbox sends your Bridge password to it."),
                facts: [{ label: qsTr("Mail"), value: qsTr("Proton Mail Bridge on this computer") }]
            }
        case "unverified":
            return {
                icon: "alert", tone: "warning", title: qsTr("Servers found, not confirmed"),
                subtitle: found.from === "probe" ? qsTr("Found by trying the usual server names of %1").arg(domain)
                    : qsTr("From the mail server records of %1").arg(domain),
                text: qsTr("%1 does not publish its settings. Use these servers only if they belong to your provider: Hyperbox sends your password to them.").arg(domain),
                facts: servers()
            }
        case "settings":
            return {
                icon: "check", tone: "success", title: qsTr("Settings found"),
                subtitle: qsTr("Published by %1").arg(domain), text: "", facts: servers()
            }
        case "notFound":
            return {
                icon: "info", tone: "", title: qsTr("No settings found"), subtitle: domain,
                text: qsTr("Hyperbox did not find the servers for this address. Type them yourself: the help pages of your provider show them. Also check the address for a spelling error."),
                facts: []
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

    // The host and port a problem is about.
    function problemHost() { return sendingProblem ? smtpHost : imapHost }
    function problemPort() { return sendingProblem ? smtpPort : imapPort }

    // The banner of a problem that has no field of its own (F8–F13).
    readonly property var banner: {
        switch (problemKind) {
        case "connect":
            return sendingProblem
                ? { tone: "danger", icon: "alert", action: qsTr("Edit sending settings"),
                    text: qsTr("Reading mail works, but sending does not: Hyperbox cannot connect to %1 on port %2.").arg(smtpHost).arg(smtpPort) }
                : { tone: "danger", icon: "alert", action: qsTr("Edit"),
                    text: qsTr("Hyperbox cannot connect to %1 on port %2. Check the port and security.").arg(imapHost).arg(imapPort) }
        case "password":
            return sendingProblem
                ? { tone: "danger", icon: "alert", action: qsTr("Edit sending settings"),
                    text: qsTr("Reading mail works, but sending does not: %1 did not accept the password.").arg(smtpHost) }
                : null
        case "certificate":
            return { tone: "danger", icon: "shield-off", action: qsTr("Edit"),
                     text: qsTr("The certificate of %1 %2. Hyperbox connects only to servers it can verify. Check the server name.")
                         .arg(problemHost()).arg(certificateReasons[problem.reason] ?? certificateReasons.other) }
        case "offline":
            return { tone: "warning", icon: "wifi-off", action: "", text: qsTr("You are offline. Connect to the internet.") }
        case "keyring":
            return { tone: "danger", icon: "lock", action: "", text: keyringText }
        case "duplicate":
            return { tone: "", icon: "check", action: "", text: qsTr("%1 is already in Hyperbox.").arg(address.trim()) }
        case "failed":
            return { tone: "danger", icon: "alert", action: "", text: qsTr("Hyperbox could not save the account. Try again.") }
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
            if (bridge === "notRunning" || bridge === "looking") return qsTr("Try again")
        }
        if (step === "address") {
            if (result === "proton") return found.from === "profile" ? qsTr("Set up Bridge") : qsTr("Use Bridge on this computer")
            if (result === "google") return qsTr("Continue with Google")
            if (result === "microsoft") return qsTr("Continue with Microsoft")
            if (result === "notFound") return qsTr("Type settings")
            if (result === "unverified" && !confirmed) return qsTr("Use these servers")
            if (!wantsPassword) return qsTr("Continue")
            return ["password", "connect", "offline", "keyring", "failed"].includes(problemKind) ? qsTr("Try again") : qsTr("Continue")
        }
        if (["connect", "offline", "keyring", "failed"].includes(problemKind)) return qsTr("Try again")
        return qsTr("Connect")
    }
    // The primary button runs: Looking…, Connecting…, a calendar check (T3a, T4), Bridge looked for.
    readonly property bool primaryLoading: !connected && (busy === "finding" || connecting || (step === "calendar" && busy === "calendar")
        || (step === "proton" && bridge === "looking"))
    readonly property string primaryLoadingText: busy === "finding" || (step === "proton" && bridge === "looking") ? qsTr("Looking…") : qsTr("Connecting…")
    readonly property bool primaryEnabled: {
        if (connected) return true
        if (working) return false
        if (problemKind === "duplicate") return true
        if (step === "address") return wantsPassword ? password !== "" : result !== "" || AccountSetup.isAddress(address)
        if (step === "manual") return password !== "" && imapHost.trim() !== "" && smtpHost.trim() !== "" && user.trim() !== ""
        if (step === "proton" && bridge === "password") return password !== ""
        if (step === "calendar") return calendarKind === "password" ? calendarPassword !== ""
            : calendarKind === "offline" || calendarKind === "other_host" || calendarUrl.trim() !== ""
        return true
    }

    // ---- Actions ----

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
        case "address":
            // What was found goes: the address again (MailOnboard address).
            if (found !== null) forget()
            else {
                profile = ""
                step = "welcome"
            }
            break
        case "manual": step = "address"; break
        case "proton":
            AccountSetup.cancel()
            bridgeCertificate = null
            step = "address"
            break
        case "limits": step = checkStep; break
        case "google":
        case "microsoft":
            if (googleError) {
                // The sign-in has ended: back to where it started, with no message.
                googleError = null
                step = googleFrom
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
            step = googleFrom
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
                problem = null
                bridge = "trust"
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
        focusSmtp = sendingProblem
        if (problemKind !== "not_found") problem = null
        step = "manual"
        Qt.callLater(focusStep)
    }
    // The server form focuses the sending server when the problem is about it.
    property bool focusSmtp: false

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
            if (root.step === "calendar") root.step = root.mailStep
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
                root.openUrl(url)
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
                root.step = root.googleFrom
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
                root.openUrl(step.url)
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
                root.step = root.googleFrom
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
    onAddressChanged: if (step === "address" && !working) forget()
    function forget() {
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
    // Each step shows with focus on its first field, or on its primary action; a refused
    // password is selected.
    function focusStep() {
        if (locked) return
        switch (shownView) {
        case "welcome": root.googleButton.forceActiveFocus(); break
        case "address": if (!working) addressField.input.forceActiveFocus(); break
        case "password":
            passwordField.input.forceActiveFocus()
            if (problemKind === "password") passwordField.input.selectAll()
            break
        case "manual":
            if (!imapHostField.input.activeFocus && !smtpHostField.input.activeFocus)
                (focusSmtp ? smtpHostField : imapHostField).input.forceActiveFocus()
            focusSmtp = false
            break
        case "proton":
            if (bridge === "password") {
                bridgePasswordField.input.forceActiveFocus()
                if (problemKind === "password") bridgePasswordField.input.selectAll()
            } else if (bridge === "looking") backButton.forceActiveFocus()
            else primaryButton.forceActiveFocus()
            break
        case "found":
        case "trust":
        case "limits":
        case "confirm": primaryButton.forceActiveFocus(); break
        case "browserError": (primaryButton.visible ? primaryButton : backButton).forceActiveFocus(); break
        case "calendar":
            if (calendarKind === "password") calendarPasswordField.input.forceActiveFocus()
            else if (calendarAddressCard) calendarUrlField.input.forceActiveFocus()
            else if (calendarKind === "other_host") primaryButton.forceActiveFocus()
            break
        }
    }
    Component.onCompleted: {
        onboarding = firstRun
        resizing.start()
        show()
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

    // ---- Parts ----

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

    // ---- The page (artboard MailOnboard) ----

    // What the page shows under the scene: welcome | waiting (the browser is open) | browserError |
    // address | looking (the lookup's checks) | found | password | checking (the mail check, the
    // calendar check and the save) | manual | proton | trust | limits | confirm | calendar |
    // syncing | done.
    readonly property string view: {
        if (hold !== "") return hold
        if (step === "welcome") return "welcome"
        if (inBrowser) return googleError ? "browserError" : "waiting"
        if (step === "microsoftConfirm") return "confirm"
        if (step === "calendar") return "calendar"
        if (connecting || connected) return "checking"
        switch (step) {
        case "address":
            if (busy === "finding" && lookingShown) return "looking"
            return result === "" ? "address" : wantsPassword ? "password" : "found"
        case "proton": return bridge === "trust" ? "trust" : "proton"
        default: return step // manual | limits
        }
    }
    // A change of this key cross-fades the words and the slot. Everything else (a banner, a field
    // error, a check that ends, Bridge found not running again) changes in place.
    readonly property string viewKey: view + "/" + (view === "found" ? result
        : view === "proton" ? (bridge === "password" ? "password" : "setup")
        : view === "calendar" ? (calendarAddressCard ? "address" : calendarKind) : "")

    readonly property string chooserBody: qsTr("Read Gmail, Outlook, iCloud and all your other mail in one fast inbox.")
    readonly property string browserBody: browserIssuer === "microsoft"
        ? qsTr("Sign in to Microsoft, then come back.") : qsTr("Sign in to Google, then come back.")
    // The title and the line under the scene.
    readonly property var words: {
        switch (view) {
        case "welcome": return [firstRun ? qsTr("Add your first account") : qsTr("Add another account"), chooserBody]
        case "waiting":
        case "browserError": return [qsTr("Continue in your browser"), browserBody]
        case "address": return [qsTr("Your email address"), qsTr("Hyperbox finds the settings of your provider.")]
        case "looking": return [qsTr("Looking for your provider"), address.trim()]
        case "found": return [foundInfo ? foundInfo.title : "", address.trim()]
        case "password": return [qsTr("Sign in to %1").arg(providerName), address.trim()]
        case "checking": return [qsTr("Connecting to %1").arg(providerName), address.trim()]
        case "manual": return [qsTr("Server settings"), found && found.source !== "none"
            ? qsTr("Check the settings for %1. Your provider’s help pages list them.").arg(domain)
            : qsTr("Hyperbox found no settings for %1. Your provider’s help pages list them.").arg(domain)]
        case "proton": return [qsTr("Add Proton Mail"), qsTr("Proton encrypts your mail, so mail apps read it through Proton Mail Bridge, an app from Proton on this computer.")]
        case "trust": return [qsTr("Trust the Bridge certificate"), qsTr("Bridge makes its own certificate, so no authority can vouch for it. Hyperbox trusts it for Bridge on this computer only, and stops if it ever changes.")]
        case "limits": return [qsTr("Almost ready"), qsTr("The connection works. One thing to know first.")]
        case "confirm": return [qsTr("Add this account?"), qsTr("Microsoft signed you in as %1.").arg(microsoftSignedIn ? microsoftSignedIn.address : "")]
        case "calendar": return [calendarTitle, calendarBody]
        case "syncing": return [qsTr("Getting your mail"), qsTr("Your newest mail comes first.")]
        case "done": return [qsTr("Your inbox is ready"), qsTr("%1 is on this computer.").arg(addedAddress)]
        default: return ["", ""]
        }
    }

    // What is on show: the last view until the fade-out ends, then the new one. The words keep
    // up with their view while no fade runs.
    property string shownView: ""
    property string shownKey: ""
    property var shownWords: ["", ""]
    // The view on show is the current one and no fade runs.
    readonly property bool settled: shownKey === viewKey && !stepFade.running
    // The found card keeps its last words while it fades out.
    property var shownFound: null
    onFoundInfoChanged: if (foundInfo) shownFound = foundInfo
    onViewKeyChanged: if (shownKey !== "") stepFade.restart()
    onWordsChanged: if (!stepFade.running && view === shownView) shownWords = words
    // A refused password in the view on show: its field again, the password selected.
    onProblemKindChanged: if (problemKind === "password" && settled) Qt.callLater(focusStep)
    function show() {
        shownView = view
        shownKey = viewKey
        shownWords = words
        scenePage.contentY = 0
        Qt.callLater(focusStep)
    }
    // Out over duration-fast, in over duration-base (the motion tokens); the scene stays.
    SequentialAnimation {
        id: stepFade
        NumberAnimation {
            target: stepColumn; property: "opacity"; to: 0; duration: Theme.fade(Theme.duration.fast)
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit
        }
        ScriptAction { script: root.show() }
        NumberAnimation {
            target: stepColumn; property: "opacity"; to: 1; duration: Theme.fade(Theme.duration.base)
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
        }
    }

    // The scene follows the step: the stream on the chooser; cards at rest while the person types
    // or reads; dashes march while Hyperbox checks or the browser is open; the fast stream while
    // the first mail comes in; then done.
    readonly property string sceneMode: hold !== "" ? hold
        : view === "welcome" ? "idle"
        : view === "waiting" || view === "looking" || view === "checking" || working
          || (step === "proton" && bridge === "looking") ? "waiting" : "rest"
    // A tall step (server settings, Proton Mail Bridge) makes the scene compact, so the column fits.
    property real sceneSize: hold === "" && (step === "manual" || step === "proton") ? 120 : 200
    Behavior on sceneSize {
        NumberAnimation {
            duration: Theme.duration.slow * Theme.motionScale
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard
        }
    }

    // The chooser's column sits a little above the middle of the free space: 2 parts above, 3
    // below, as CSS flex shares it (Qt's stretch factors would share only what is left after each
    // gap's minimum). Every later step keeps that top, so the scene never moves; a step too tall
    // to end 48 px above the window's bottom moves up only as far as necessary, eased over
    // duration-slow. A window resize moves it at once.
    property real restHeight: 0
    readonly property real columnTop: {
        const rest = 0.4 * (scenePage.height - (restHeight > 0 ? restHeight : sceneColumn.implicitHeight))
        return Math.max(Theme.space6, Math.min(rest, scenePage.height - 2 * Theme.space6 - sceneColumn.implicitHeight))
    }
    property real columnY: columnTop
    Behavior on columnY {
        enabled: !resizing.running
        NumberAnimation {
            duration: Theme.duration.slow * Theme.motionScale
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard
        }
    }
    Timer { id: resizing; interval: 100 }

    // A problem on the chooser (the keyring), or Google's "Access blocked" hint while it waits.
    readonly property var sceneBanner: shownView === "welcome" ? banner : shownView === "waiting" ? googleBanner : null
    // The steps that hold a form in the slot, and those that show a problem banner there.
    readonly property bool formView: !["welcome", "waiting", "syncing", "done"].includes(shownView)
    readonly property bool bannerView: ["address", "found", "password", "manual", "limits", "proton", "trust"].includes(shownView)
    // The provider's app-password page, as a link under the password field.
    readonly property string settingsText: shownView !== "password" || helpPage("app_password") === "" ? ""
        : appPasswordHint !== "" ? qsTr("Open %1 settings").arg(providerName)
        : preset === "gmail" ? qsTr("Create an app password") : ""

    // A field that gets focus, or a banner that appears, scrolls into view in a short window.
    readonly property Item focusItem: Window.activeFocusItem
    onFocusItemChanged: Qt.callLater(ensureVisible, focusItem)
    onBannerChanged: Qt.callLater(() => ensureVisible(problemBanner))
    function ensureVisible(item) {
        if (!item || item === root || !item.visible || scenePage.contentHeight <= scenePage.height) return
        const top = item.mapToItem(scenePage.contentItem, 0, 0).y
        const bottom = top + item.height
        if (top < scenePage.contentY + 24)
            scenePage.contentY = Math.max(0, top - 24)
        else if (bottom > scenePage.contentY + scenePage.height - 24)
            scenePage.contentY = Math.min(scenePage.contentHeight - scenePage.height, bottom + 24 - scenePage.height)
    }

    Flickable {
        id: scenePage
        anchors.fill: parent
        contentWidth: width
        contentHeight: Math.max(height, sceneLayout.implicitHeight)
        boundsBehavior: Flickable.StopAtBounds
        clip: true
        onHeightChanged: resizing.restart()

        ColumnLayout {
            id: sceneLayout
            width: scenePage.width
            height: scenePage.contentHeight
            spacing: 0
            Item { Layout.preferredHeight: root.columnY }
            ColumnLayout {
                id: sceneColumn
                Layout.alignment: Qt.AlignHCenter
                Layout.leftMargin: 32
                Layout.rightMargin: 32
                Layout.maximumWidth: 380
                spacing: 0
                onImplicitHeightChanged: if (root.shownView === "welcome" && !stepFade.running) root.restHeight = implicitHeight

                Loader {
                    id: sceneLoader
                    Layout.alignment: Qt.AlignHCenter
                    Layout.preferredWidth: root.sceneSize
                    Layout.preferredHeight: Math.round(root.sceneSize * 182 / 160)
                    sourceComponent: OnboardScene {
                        kind: "mail"
                        size: root.sceneSize
                        ground: root.islands ? Theme.island : Theme.canvas
                        mode: root.sceneMode
                    }
                }

                ColumnLayout {
                    id: stepColumn
                    Layout.fillWidth: true
                    spacing: 0

                    OnboardWords {
                        id: sceneWords
                        title: root.shownWords[0]
                        body: root.shownWords[1]
                        rising: root.hold === "done"
                    }

                    // The chooser (welcome) and the browser sign-in (waiting).
                    Banner {
                        visible: root.sceneBanner !== null
                        Layout.fillWidth: true
                        Layout.topMargin: 24
                        tone: root.sceneBanner ? root.sceneBanner.tone : ""
                        icon: root.sceneBanner ? root.sceneBanner.icon : "alert"
                        text: root.sceneBanner ? root.sceneBanner.text : ""
                    }
                    ProviderButtons {
                        id: chooser
                        visible: root.shownView === "welcome"
                        Layout.alignment: Qt.AlignHCenter
                        Layout.topMargin: 28
                        Layout.fillWidth: false
                        Layout.preferredWidth: 300
                        working: root.working
                        onPicked: key => root.pick(key)
                    }
                    RowLayout {
                        visible: root.shownView === "waiting" || (root.shownView === "welcome" && !root.firstRun)
                        Layout.alignment: Qt.AlignHCenter
                        Layout.topMargin: 24
                        spacing: 8
                        Button {
                            id: sceneAppPassword
                            visible: root.shownView === "waiting" && root.offersAppPassword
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
                    // The browser sign-in waits: its page again, for a browser that was closed.
                    Button {
                        id: openAgainLink
                        visible: root.shownView === "waiting"
                        Layout.alignment: Qt.AlignHCenter
                        Layout.topMargin: 4
                        variant: "ghost"
                        size: "sm"
                        icon.name: "external"
                        enabled: root.googleUrl !== ""
                        text: qsTr("Open the browser again")
                        onClicked: root.openUrl(root.googleUrl)
                    }

                    // The slot (.ob-form): every other step, 320 px wide. In order: the checks,
                    // the help card, facts, the server grid, the fields, then the actions.
                    ColumnLayout {
                        id: slot
                        visible: root.formView
                        Layout.alignment: Qt.AlignHCenter
                        Layout.fillWidth: false
                        Layout.preferredWidth: 320
                        Layout.topMargin: 24
                        spacing: 14

                        // SetupAddress looking: the checks, after delay-spinner (T4).
                        SetupSteps {
                            id: lookingSteps
                            visible: root.shownView === "looking"
                            Layout.fillWidth: true
                            steps: [
                                { state: "done", label: qsTr("Known providers"), meta: qsTr("no match") },
                                { state: "run", label: qsTr("Mail server records of %1…").arg(root.domain) },
                                { state: "wait", label: qsTr("Settings published by %1").arg(root.domain) }
                            ]
                        }
                        // Connecting and done: each check ends when its server answers (T7).
                        SetupSteps {
                            id: connectSteps
                            visible: root.shownView === "checking"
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
                        // SetupProton looking and notRunning: Hyperbox looks for Bridge again
                        // every few seconds.
                        SetupSteps {
                            id: bridgeSteps
                            visible: root.shownView === "proton" && root.bridge !== "password"
                            Layout.fillWidth: true
                            steps: root.bridge === "notRunning"
                                ? [{ state: "warn", label: qsTr("Bridge is not running on this computer"),
                                     detail: qsTr("Open Bridge, then click Try again. Hyperbox also checks again every few seconds.") }]
                                : [{ state: "run", label: qsTr("Looking for Bridge on this computer…") }]
                        }
                        // SetupCalendar checking: the typed calendar address.
                        SetupSteps {
                            visible: root.shownView === "calendar" && root.calendarAddressCard && root.busy === "calendar"
                            Layout.fillWidth: true
                            steps: [{ state: "run", label: qsTr("Checking %1…").arg(root.checkingHost) }]
                        }
                        // ImapLimits: connected, with a limit to know about (F14).
                        StatusCard {
                            id: statusCard
                            visible: root.shownView === "limits"
                            Layout.fillWidth: true
                            title: qsTr("Connected to %1").arg(root.domain)
                            detail: root.imapHost + " · " + root.smtpHost
                        }

                        // G2 and G4: how the browser sign-in ended, and the IMAP path as a way out.
                        Banner {
                            id: googleBannerItem
                            visible: root.shownView === "browserError"
                            Layout.fillWidth: true
                            tone: root.googleBanner ? root.googleBanner.tone : ""
                            icon: root.googleBanner ? root.googleBanner.icon : "info"
                            text: root.googleBanner ? root.googleBanner.text : ""
                        }
                        RowLayout {
                            visible: root.shownView === "browserError" && (root.offersAppPassword || root.hasDetails)
                            Layout.topMargin: -6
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
                            visible: root.shownView === "browserError" && root.showDetails && root.hasDetails
                            Layout.fillWidth: true
                            style: Theme.text.caption
                            color: Theme.fgMuted
                            wrapMode: Text.WordWrap
                            text: root.googleError ? root.googleError.details : ""
                        }

                        // SetupAddress: what Hyperbox found, and what to do next (T5). The
                        // password of an app-password provider needs no card: its field says how.
                        HelpCard {
                            id: foundCard
                            visible: root.shownView === "found"
                                || (root.shownView === "password" && !["provider", "gmailPassword"].includes(root.result))
                            Layout.fillWidth: true
                            icon: root.shownFound ? root.shownFound.icon : ""
                            tone: root.shownFound ? root.shownFound.tone : ""
                            title: root.shownFound ? root.shownFound.subtitle : ""
                            text: root.shownFound ? root.shownFound.text : ""
                            facts: root.shownFound ? root.shownFound.facts : []
                        }
                        // SetupProton: how to set up Bridge.
                        HelpCard {
                            id: bridgeHelp
                            visible: root.shownView === "proton"
                            Layout.fillWidth: true
                            title: qsTr("Set up Bridge first")
                            headAction: qsTr("Get Bridge")
                            steps: [qsTr("Install and open Proton Mail Bridge."),
                                    qsTr("Sign in to Proton in Bridge."),
                                    qsTr("Copy the password that Bridge shows for this address.")]
                            onHeadActionClicked: root.openUrl(root.helpPage("app_password"))
                        }
                        // SetupProton trust: the certificate, its fingerprint under Details.
                        HelpCard {
                            id: bridgeCard
                            visible: root.shownView === "trust"
                            Layout.fillWidth: true
                            title: qsTr("Proton Mail Bridge")
                            facts: root.bridgeFacts
                            details: root.bridgeDetails
                        }
                        // SetupCalendar password: how to make the calendar's own password.
                        HelpCard {
                            id: calendarHelp
                            visible: root.shownView === "calendar" && root.calendarKind === "password" && root.preset === "fastmail"
                            Layout.fillWidth: true
                            title: qsTr("Make a calendar password")
                            headAction: qsTr("Open Fastmail")
                            steps: [[qsTr("In Fastmail, open "), { path: qsTr("Settings › Privacy & Security › App passwords") }, "."],
                                    [qsTr("Make a new app password with "), { strong: qsTr("Calendars") }, qsTr(" or "), { strong: qsTr("Mail, Contacts & Calendars") }, "."],
                                    qsTr("Paste it below.")]
                            onHeadActionClicked: root.openUrl(root.helpPage("app_password"))
                        }
                        // SetupCalendar otherHost: what the person says yes to.
                        Facts {
                            id: calendarFacts
                            visible: root.shownView === "calendar" && root.calendarKind === "other_host"
                            facts: [{ label: qsTr("You typed"), value: root.domain }, { label: qsTr("Calendars"), value: qsTr("%1 · TLS").arg(root.calendarHost) }]
                        }

                        // ImapCustom: each server with its port (92 px) and its security, then the
                        // user name.
                        GridLayout {
                            visible: root.shownView === "manual"
                            Layout.fillWidth: true
                            columns: 2
                            columnSpacing: 12
                            rowSpacing: 14
                            TextField {
                                id: imapHostField
                                Layout.fillWidth: true
                                Layout.alignment: Qt.AlignTop
                                label: qsTr("Incoming server (IMAP)")
                                readOnly: root.working || root.connected
                                error: root.problemKind === "not_found" && !root.sendingProblem
                                    ? qsTr("Hyperbox cannot find %1. Check the server name.").arg(root.imapHost) : ""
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
                                Layout.columnSpan: 2
                                Layout.topMargin: -6
                                label: qsTr("Incoming server security")
                                enabled: !root.working && !root.connected
                                options: [{ value: "tls", label: "TLS" }, { value: "starttls", label: "STARTTLS" }]
                                value: root.imapSecurity
                                onActivated: v => root.imapSecurity = v
                            }
                            TextField {
                                id: smtpHostField
                                Layout.fillWidth: true
                                Layout.alignment: Qt.AlignTop
                                label: qsTr("Outgoing server (SMTP)")
                                readOnly: root.working || root.connected
                                error: root.problemKind === "not_found" && root.sendingProblem
                                    ? qsTr("Hyperbox cannot find %1. Check the server name.").arg(root.smtpHost) : ""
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
                                Layout.columnSpan: 2
                                Layout.topMargin: -6
                                label: qsTr("Outgoing server security")
                                enabled: !root.working && !root.connected
                                options: [{ value: "tls", label: "TLS" }, { value: "starttls", label: "STARTTLS" }]
                                value: root.smtpSecurity
                                onActivated: v => root.smtpSecurity = v
                            }
                            TextField {
                                Layout.columnSpan: 2
                                Layout.fillWidth: true
                                label: qsTr("User name")
                                readOnly: root.working || root.connected
                                text: root.user
                                onTextChanged: root.user = text
                            }
                        }

                        // SetupAddress: the address. It stays editable: a change starts again (T5).
                        TextField {
                            id: addressField
                            visible: root.shownView === "address"
                            Layout.fillWidth: true
                            label: qsTr("Email address")
                            icon: "mail"
                            placeholderText: "name@example.com"
                            readOnly: root.working || root.connected
                            error: root.problemKind === "invalid" ? qsTr("Type a full email address, for example name@example.com.") : ""
                            text: root.address
                            onTextChanged: root.address = text
                        }
                        TextField {
                            id: passwordField
                            visible: root.shownView === "password" || root.shownView === "manual"
                            Layout.fillWidth: true
                            label: root.preset !== "" ? qsTr("App password") : qsTr("Password")
                            icon: "lock"
                            echoMode: TextInput.Password
                            placeholderText: root.preset === "gmail" ? qsTr("16 letters") : ""
                            readOnly: root.working || root.connected
                            hint: root.shownView !== "password" ? ""
                                : root.appPasswordHint !== "" ? root.appPasswordHint
                                : root.preset === "gmail" ? root.help.gmail : root.help[""]
                            error: root.passwordError
                            text: root.password
                            onTextChanged: root.password = text
                        }
                        Button {
                            id: settingsLink
                            visible: root.settingsText !== ""
                            Layout.topMargin: -8
                            variant: "ghost"
                            size: "sm"
                            icon.name: "external"
                            text: root.settingsText
                            onClicked: root.openUrl(root.helpPage("app_password"))
                        }
                        TextField {
                            id: bridgePasswordField
                            visible: root.shownView === "proton" && root.bridge === "password"
                            Layout.fillWidth: true
                            label: qsTr("Bridge password")
                            icon: "lock"
                            echoMode: TextInput.Password
                            readOnly: root.working
                            error: root.bridgePasswordError
                            text: root.password
                            onTextChanged: {
                                root.password = text
                                if (root.problemKind === "password") root.problem = null
                            }
                        }
                        // SetupCalendar notFound, checking, notCalendar: the calendar address.
                        TextField {
                            id: calendarUrlField
                            visible: root.shownView === "calendar" && root.calendarAddressCard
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
                        TextField {
                            id: calendarPasswordField
                            visible: root.shownView === "calendar" && root.calendarKind === "password"
                            Layout.fillWidth: true
                            label: qsTr("Calendar app password")
                            icon: "lock"
                            echoMode: TextInput.Password
                            readOnly: root.working || root.connected
                            text: root.calendarPassword
                            onTextChanged: root.calendarPassword = text
                        }

                        // What went wrong with no field of its own (F8–F13), and the limit (F14).
                        Banner {
                            id: problemBanner
                            visible: root.banner !== null && root.bannerView
                            Layout.fillWidth: true
                            tone: root.banner ? root.banner.tone : ""
                            icon: root.banner ? root.banner.icon : "alert"
                            text: root.banner ? root.banner.text : ""
                            action: root.banner ? root.banner.action : ""
                            onActionClicked: root.edit()
                        }
                        Banner {
                            visible: root.shownView === "limits"
                            Layout.fillWidth: true
                            icon: "archive"
                            text: root.checked && !root.checked.can_move
                                ? qsTr("This server cannot move mail safely. You can read and send mail; Archive and Move are off for this account.")
                                : qsTr("This account has no Archive folder. Archive is off until you make one on the server.")
                        }
                        Banner {
                            visible: root.shownView === "calendar" && root.calendarKind === "offline" && !root.working
                            Layout.fillWidth: true
                            tone: "warning"
                            icon: "wifi-off"
                            text: qsTr("You are offline. Connect to the internet.")
                        }

                        // The primary action full width, the others under it as large ghosts.
                        ColumnLayout {
                            Layout.fillWidth: true
                            Layout.topMargin: 4
                            spacing: 6
                            Button {
                                id: primaryButton
                                // A browser sign-in shows it only after an error; a bad client
                                // file has no new try.
                                visible: root.shownView !== "browserError" || root.googleError?.state !== "badClient"
                                Layout.fillWidth: true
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
                                id: googleInsteadButton
                                visible: root.shownView === "password" && root.result === "gmailPassword"
                                Layout.fillWidth: true
                                variant: "ghost"
                                size: "lg"
                                text: qsTr("Sign in with Google instead")
                                onClicked: root.signInInstead()
                            }
                            Button {
                                id: editButton
                                visible: (root.shownView === "found" && root.result === "unverified")
                                    || (root.shownView === "password" && (root.result === "unverified" || root.result === "settings"))
                                Layout.fillWidth: true
                                variant: "ghost"
                                size: "lg"
                                text: qsTr("Edit")
                                onClicked: root.edit()
                            }
                            Button {
                                id: anotherAccountButton
                                visible: root.shownView === "confirm"
                                Layout.fillWidth: true
                                variant: "ghost"
                                size: "lg"
                                text: qsTr("Use another account")
                                enabled: root.busy !== "saving"
                                onClicked: root.useAnotherAccount()
                            }
                            Button {
                                id: backButton
                                visible: !root.connected && root.shownView !== "confirm"
                                Layout.fillWidth: true
                                variant: "ghost"
                                size: "lg"
                                text: root.shownView === "calendar" ? qsTr("Skip the calendar")
                                    : (root.working && root.busy !== "keyring") || root.inBrowser ? qsTr("Cancel") : qsTr("Back")
                                enabled: root.busy !== "cancelling" && root.busy !== "saving"
                                onClicked: root.back()
                            }
                        }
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

    // Facts as a plain list (MailOnboard calendar, .hb-facts): the label muted, then the value.
    component Facts: GridLayout {
        id: list
        property var facts: []
        Layout.fillWidth: true
        columns: 2
        columnSpacing: 12
        rowSpacing: 4
        Repeater {
            model: list.facts.length * 2
            Label {
                required property int index
                readonly property var fact: list.facts[Math.floor(index / 2)]
                Layout.fillWidth: index % 2 === 1
                Layout.minimumWidth: 0
                style: Theme.text.caption
                color: index % 2 === 0 ? Theme.fgMuted : Theme.fg
                elide: Text.ElideRight
                text: index % 2 === 0 ? fact.label : fact.value
            }
        }
    }

    // A port: digits only; once the person types one, the security no longer changes it.
    component PortField: TextField {
        property int port
        property bool typed: false
        signal edited(int value)
        Layout.preferredWidth: 92
        Layout.minimumWidth: 92
        Layout.maximumWidth: 92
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
