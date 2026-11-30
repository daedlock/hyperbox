import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The calendar page with no calendar yet (artboard CalendarOnboard): the onboarding scene, a
// title, one line and one centered action. One Google account: Connect Google Calendar. One
// CalDAV account: Connect calendar (it signs in with the mail password). More: a row for each
// account. `alone`: the person picked one account whose calendar is off while others are on
// (artboard CalendarTurnOn "partial"); the page names it. The phase follows the connection: start,
// waiting (Google's page is open in the browser), connecting (CalDAV), password (the mail password
// did not open the calendar: an app password field), none (no calendar found), failed, denied,
// offline. No account here can have a calendar (only Proton, say): the scene rests, the line names
// the providers and the action adds another account (artboard CalendarTurnOn "none"). The page
// scoped to such an account while other accounts have calendars says so and goes back to them
// (CalendarTurnOn partial "proton"). After an account connects it holds the page through syncing
// and done, then `handOff` shows the week while the column fades out.
Flickable {
    id: setup

    property bool online: true
    // Accounts whose calendar is not connected: { key, name, address, tone, google, caldav,
    // service (the provider's name), passwordHelp (its app password page, or null) }.
    property var accounts: []
    // One account the person picked while other calendars are on.
    property bool alone: false
    // The account whose Google consent is open, or "".
    property string authorizing: ""
    // The account whose CalDAV calendar connects now, or "".
    property string connecting: ""
    // An account's connection notice: { state, message } (CalendarSync.consent).
    property var noticeFor: key => ({})
    // Each account's sync: { syncing, state } (CalendarSync.states).
    property var syncStates: ({})
    property bool calendarsAvailable: false
    // The providers, by name, of the accounts that cannot have a calendar ("Proton").
    property var calendarless: []
    // The one account in scope when it has no calendar and no way to turn one on while other
    // accounts have calendars: { name, provider, calendarless }, else null.
    property var scopedAccount: null
    // The color behind the page: the scene's opening has it.
    property color ground: Theme.pageGround
    // Connect the account's calendar; `password` is a CalDAV app password, else "".
    signal connectRequested(var account, string password)
    signal cancelRequested()
    signal addAccountRequested()
    // Back to Unified Calendar, from an account with no calendar.
    signal showAllRequested()
    // The person picks one account (a row that needs its own app password).
    signal scopeRequested(string key)
    // The week takes the page: done has played, or there was nothing to play.
    signal handOff()

    // The account that connected from this page, and the hold it keeps: "", syncing or done.
    property var connected: null
    property string hold: ""
    // True from the hand-off until the column has faded out.
    readonly property bool leaving: leave.running
    readonly property bool holding: hold !== "" && !leaving
    // The account the page holds for, until the week takes the page (no step between).
    property string keeping: ""
    // The list keeps its form and order while the page holds: the connected account stays in it.
    property var keptAccounts: []
    readonly property var rowAccounts: hold !== "" ? keptAccounts : accounts
    readonly property bool many: rowAccounts.length > 1
    readonly property string deniedKey: accounts.find(a => noticeFor(a.key).state === "consentFailed")?.key ?? ""
    // The one account of the page (no list), and how its connection stands.
    readonly property var account: many ? null : rowAccounts[0] ?? null
    readonly property string notice: account ? noticeFor(account.key).state ?? "" : ""
    readonly property bool caldav: !!account && !account.google && !!account.caldav
    // The provider by name ("Fastmail"), else the account's name.
    readonly property string provider: account ? account.service || account.name : ""
    readonly property string phase: hold !== "" ? hold
        : authorizing !== "" ? "waiting"
        : connecting !== "" ? "connecting"
        : notice === "password" ? "password"
        : notice === "noCalendar" ? "none"
        : notice === "connectFailed" ? "failed"
        : deniedKey !== "" ? "denied"
        : !online ? "offline"
        : "start"
    // No account to connect: offline or not, the page offers another account.
    readonly property bool empty: hold === "" && accounts.length === 0
    onPhaseChanged: if (phase === "password") Qt.callLater(() => password.input.forceActiveFocus())
    // A typed password belongs to one account and one try.
    readonly property string accountKey: account?.key ?? ""
    onAccountKeyChanged: password.text = ""
    onHoldChanged: if (hold !== "") password.text = ""

    // The page calls it when Google gave the calendar: hold until the first sync ends.
    function accountConnected(key) {
        if (!visible || hold !== "") return
        keptAccounts = accounts
        connected = accounts.find(a => a.key === key) ?? { key: key }
        keeping = key
        sawSync = false
        waitedEnough = false
        hold = "syncing"
        enough.restart()
        settle()
    }
    // Done when the calendars are in and the first sync ended (or took long enough). A sync that
    // failed, or no calendar after the wait while no sync runs, gives the page back: a sync that
    // never showed (it ended before the connection, or did not start) must not hold it forever.
    property bool sawSync: false
    property bool waitedEnough: false
    // The longest "Getting your events" waits for the first sync (as first-run mail setup).
    property int syncWaitMax: 15000
    readonly property var connectedSync: connected ? syncStates[connected.key] ?? {} : {}
    onConnectedSyncChanged: {
        if (connectedSync.syncing) sawSync = true
        settle()
    }
    onCalendarsAvailableChanged: settle()
    function settle() {
        if (hold !== "syncing") return
        const ended = sawSync && !connectedSync.syncing
        if (calendarsAvailable && (ended || waitedEnough)) {
            hold = "done"
            // Not inside the change of `connectedSync` that called this: `finish` clears it.
            if (Theme.motionScale === 0) Qt.callLater(finish)
        } else if (!calendarsAvailable && !connectedSync.syncing
                   && (ended && ["failed", "offline"].includes(connectedSync.state) || waitedEnough)) {
            hold = ""
            connected = null
            keeping = ""
        }
    }
    Timer {
        id: enough
        interval: setup.syncWaitMax
        onTriggered: { setup.waitedEnough = true; setup.settle() }
    }
    function finish() {
        hold = ""
        connected = null
        keeping = ""
        handOff()
    }

    // 0-1700 ms: the scene's done sequence (the text rises at 600 ms). 1900 ms: the column fades
    // out (ease-exit) while the week fades in.
    SequentialAnimation {
        id: done
        running: setup.hold === "done" && Theme.motionScale > 0
        PauseAnimation { duration: 1900 * Theme.motionScale }
        ScriptAction { script: { leave.start(); setup.keeping = ""; setup.handOff() } }
    }
    ParallelAnimation {
        id: leave
        NumberAnimation {
            target: column; property: "opacity"; from: 1; to: 0; duration: 200 * Theme.motionScale
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit
        }
        NumberAnimation {
            target: column; property: "scale"; from: 1; to: 0.98; duration: 200 * Theme.motionScale
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit
        }
        onFinished: {
            setup.hold = ""
            setup.connected = null
            column.opacity = 1
            column.scale = 1
        }
    }

    readonly property string startTitle: many ? qsTr("Add your calendars")
        : alone ? qsTr("Add your %1 calendar").arg(account?.name ?? "")
        : caldav ? qsTr("Add your %1 calendar").arg(provider)
        : qsTr("Add your Google calendar")
    readonly property string startBody: !alone
        ? qsTr("See and manage your events next to your mail, and let people book time with you.")
        : caldav ? qsTr("%1. Hyperbox signs in with your mail password.").arg(account.address)
        : qsTr("%1. Its events show next to your other calendars.").arg(account?.address ?? "")
    readonly property string calendarlessBody: {
        const names = calendarless.length > 1
            ? qsTr("%1 and %2").arg(calendarless.slice(0, -1).join(", ")).arg(calendarless[calendarless.length - 1])
            : calendarless[0] ?? ""
        const add = qsTr("Add an account that has one, such as Google, iCloud or Fastmail.")
        if (!names) return add
        return (calendarless.length > 1 ? qsTr("%1 do not share their calendars with mail apps.")
                                        : qsTr("%1 does not share its calendar with mail apps.")).arg(names)
            + " " + add
    }
    // The provider's line only when the provider is the reason (a Microsoft account from before
    // its calendar came with the sign-in has none to name).
    readonly property var scopedCopy: scopedAccount ? [qsTr("%1 has no calendar").arg(scopedAccount.name),
        scopedAccount.calendarless ? qsTr("%1 does not share its calendar with mail apps.").arg(scopedAccount.provider || scopedAccount.name) : ""] : []
    readonly property var copy: ({
        start: [startTitle, startBody],
        waiting: [qsTr("Continue in your browser"), qsTr("Allow Hyperbox to see your calendar, then come back.")],
        connecting: [qsTr("Getting your events"), qsTr("This takes a few seconds.")],
        syncing: [qsTr("Getting your events"), qsTr("This takes a few seconds.")],
        done: [qsTr("Your calendar is ready"),
               connected?.google === false ? qsTr("Your %1 events are here.").arg(connected.service || connected.name)
                                           : qsTr("Your Google events are here.")],
        password: [qsTr("%1 needs an app password").arg(provider),
                   qsTr("Your mail password does not open the calendar. Make an app password with calendar access in your %1 settings.").arg(provider)],
        none: [qsTr("No calendar found"), qsTr("Hyperbox did not find a calendar for %1.").arg(account?.address ?? "")],
        failed: [startTitle, account ? noticeFor(account.key).message ?? "" : ""],
        denied: [qsTr("Google did not allow access"),
                 many ? qsTr("Allow calendar access on the Google page, or connect another account.")
                      : qsTr("Allow calendar access on the Google page.")],
        offline: [startTitle, qsTr("Hyperbox is offline. Connect to the internet to continue.")]
    })

    // One row for each account. Google's Connect opens the browser; CalDAV's does not.
    function row(account) {
        const connect = account.google ? { label: qsTr("Connect"), variant: "secondary", icon: "external" }
                                       : { label: qsTr("Connect"), variant: "secondary" }
        const off = Object.assign({}, connect, { disabled: true })
        const base = { tone: account.tone ?? 1, name: account.name || account.address, detail: account.address, state: "off" }
        const notice = noticeFor(account.key)
        if (phase === "waiting")
            return Object.assign(base, account.key === authorizing
                ? { state: "run", detail: qsTr("finish in your browser"), action: { label: qsTr("Cancel") } }
                : { action: off })
        if (["connecting", "syncing", "done"].includes(phase))
            return Object.assign(base, account.key === connecting || account.key === connected?.key
                ? { state: "run", detail: qsTr("getting events…") } : { action: off })
        if (phase === "denied" && account.key === deniedKey)
            return Object.assign(base, { state: "paused", detail: qsTr("access not allowed"),
                action: { label: qsTr("Try again"), variant: "secondary", icon: "external" } })
        if (notice.state === "password")
            return Object.assign(base, { state: "paused", detail: qsTr("needs an app password"),
                action: { label: qsTr("Add password"), variant: "secondary", disabled: !online } })
        if (notice.state === "noCalendar")
            return Object.assign(base, { detail: qsTr("no calendar found") })
        if (notice.state === "connectFailed")
            return Object.assign(base, { state: "paused", detail: qsTr("could not connect"),
                action: { label: qsTr("Try again"), variant: "secondary", disabled: !online } })
        return Object.assign(base, { action: online ? connect : off })
    }

    clip: true
    contentWidth: width
    contentHeight: Math.max(height, page.implicitHeight)
    boundsBehavior: Flickable.StopAtBounds

    // The column sits a little above the middle of the free space: 2 parts above, 3 below, as
    // CSS flex shares it (Qt's stretch factors would share only what is left after each gap's
    // minimum).
    ColumnLayout {
        id: page
        width: setup.width
        height: setup.contentHeight
        spacing: 0
        Item { Layout.preferredHeight: Math.max(Theme.space6, 0.4 * (setup.height - column.implicitHeight)) }
        ColumnLayout {
            id: column
            Layout.alignment: Qt.AlignHCenter
            Layout.leftMargin: 32
            Layout.rightMargin: 32
            Layout.maximumWidth: 400
            spacing: 0

            Loader {
                Layout.alignment: Qt.AlignHCenter
                Layout.preferredWidth: 176
                Layout.preferredHeight: 200
                active: setup.visible
                sourceComponent: OnboardScene {
                    ground: setup.ground
                    mode: setup.phase === "waiting" || setup.phase === "password" ? "waiting"
                        : setup.phase === "syncing" || setup.phase === "connecting" ? "syncing"
                        : setup.phase === "done" ? "done"
                        : setup.empty ? "rest" : "idle"
                }
            }
            OnboardWords {
                titleItem.objectName: "calendarSetupTitle"
                title: setup.empty ? setup.scopedCopy[0] ?? qsTr("Your accounts have no calendar") : setup.copy[setup.phase][0]
                body: setup.empty ? setup.scopedCopy[1] ?? setup.calendarlessBody : setup.copy[setup.phase][1]
                rising: setup.phase === "done"
            }
            ServiceList {
                id: list
                objectName: "calendarSetupAccounts"
                visible: setup.many && setup.phase !== "done"
                Layout.alignment: Qt.AlignHCenter
                Layout.topMargin: 24
                Layout.preferredWidth: 400
                Layout.maximumWidth: 400
                label: qsTr("Accounts")
                services: setup.rowAccounts.map(account => setup.row(account))
                onActionClicked: index => {
                    const account = setup.rowAccounts[index]
                    if (setup.phase === "waiting") setup.cancelRequested()
                    else if (setup.noticeFor(account.key).state === "password") setup.scopeRequested(account.key)
                    else setup.connectRequested(account, "")
                }
            }
            Button {
                objectName: setup.caldav ? "connectCalendar" : "connectGoogleCalendar"
                visible: !setup.many && !setup.empty && ["start", "denied", "failed", "offline"].includes(setup.phase)
                Layout.alignment: Qt.AlignHCenter
                Layout.topMargin: 24
                variant: "primary"
                size: "lg"
                icon.name: setup.caldav ? "calendar" : "google"
                text: ["denied", "failed"].includes(setup.phase) ? qsTr("Try again")
                    : setup.caldav ? qsTr("Connect calendar") : qsTr("Connect Google Calendar")
                enabled: setup.online
                onClicked: setup.connectRequested(setup.account, "")
            }
            // The calendar's own app password (.ob__pw: 320 px, the buttons at its end).
            ColumnLayout {
                id: passwordForm
                visible: setup.phase === "password"
                Layout.alignment: Qt.AlignHCenter
                Layout.topMargin: 24
                Layout.preferredWidth: 320
                Layout.maximumWidth: 320
                spacing: 12
                function connect() {
                    if (password.text.trim() === "") password.input.forceActiveFocus()
                    else if (setup.online) setup.connectRequested(setup.account, password.text)
                }
                TextField {
                    id: password
                    objectName: "calendarAppPassword"
                    Layout.fillWidth: true
                    label: qsTr("App password")
                    icon: "lock"
                    echoMode: TextInput.Password
                    error: setup.phase === "password" ? setup.noticeFor(setup.account.key).message ?? "" : ""
                }
                Connections {
                    target: password.input
                    function onAccepted() { passwordForm.connect() }
                }
                RowLayout {
                    Layout.alignment: Qt.AlignRight
                    spacing: 8
                    Button {
                        visible: !!setup.account?.passwordHelp
                        size: "lg"
                        icon.name: "external"
                        text: qsTr("Open %1").arg(setup.provider)
                        onClicked: Qt.openUrlExternally(setup.account.passwordHelp)
                    }
                    Button {
                        objectName: "connectAppPassword"
                        variant: "primary"
                        size: "lg"
                        text: qsTr("Connect")
                        enabled: setup.online
                        onClicked: passwordForm.connect()
                    }
                }
            }
            Button {
                objectName: "addAnotherAccount"
                visible: setup.empty && !setup.scopedAccount
                Layout.alignment: Qt.AlignHCenter
                Layout.topMargin: 24
                variant: "primary"
                size: "lg"
                icon.name: "plus"
                text: qsTr("Add another account")
                onClicked: setup.addAccountRequested()
            }
            Button {
                objectName: "showAllCalendars"
                visible: setup.empty && !!setup.scopedAccount
                Layout.alignment: Qt.AlignHCenter
                Layout.topMargin: 24
                size: "lg"
                icon.name: "layers"
                text: qsTr("Show all calendars")
                onClicked: setup.showAllRequested()
            }
            Button {
                objectName: "cancelGoogleCalendar"
                visible: !setup.many && setup.phase === "waiting"
                Layout.alignment: Qt.AlignHCenter
                Layout.topMargin: 24
                size: "lg"
                text: qsTr("Cancel")
                onClicked: setup.cancelRequested()
            }
        }
        Item { Layout.fillHeight: true; Layout.minimumHeight: Theme.space6 }
    }
    WheelScroller { flickable: setup; enabled: setup.contentHeight > setup.height }
}
