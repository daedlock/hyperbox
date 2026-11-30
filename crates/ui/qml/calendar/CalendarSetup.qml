import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The calendar page with no calendar yet (artboard CalendarOnboard): the onboarding scene, a
// title, one line and one centered action. One Google account: Connect Google Calendar. More: a
// row for each account. The phase follows Google's consent: start, waiting (the browser is
// open), denied, offline. After the first account connects it holds the page through syncing and
// done, then `handOff` shows the week while the column fades out.
Flickable {
    id: setup

    property bool online: true
    // Google accounts whose calendar is not connected: { key, name, address, tone }.
    property var accounts: []
    // The account whose Google consent is open, or "".
    property string authorizing: ""
    // An account's consent notice: { state, message }; "consentFailed" when Google did not allow it.
    property var noticeFor: key => ({})
    // Each account's sync: { syncing, state } (CalendarSync.states).
    property var syncStates: ({})
    property bool calendarsAvailable: false
    // The color behind the page: the scene's opening has it.
    property color ground: Theme.pageGround
    signal connectRequested(var account)
    signal cancelRequested()
    // The week takes the page: done has played, or there was nothing to play.
    signal handOff()

    // The account that connected from this page, and the hold it keeps: "", syncing or done.
    property var connected: null
    property string hold: ""
    // True from the hand-off until the column has faded out.
    readonly property bool leaving: leave.running
    readonly property bool holding: hold !== "" && !leaving
    // The list keeps its form and order while the page holds: the connected account stays in it.
    property var keptAccounts: []
    readonly property var rowAccounts: hold !== "" ? keptAccounts : accounts
    readonly property bool many: rowAccounts.length > 1
    readonly property string deniedKey: accounts.find(a => noticeFor(a.key).state === "consentFailed")?.key ?? ""
    readonly property string phase: hold !== "" ? hold
        : authorizing !== "" ? "waiting"
        : deniedKey !== "" ? "denied"
        : !online ? "offline"
        : "start"
    readonly property bool empty: phase === "start" && accounts.length === 0

    // The page calls it when Google gave the calendar: hold until the first sync ends.
    function accountConnected(key) {
        if (!visible || hold !== "") return
        keptAccounts = accounts
        connected = accounts.find(a => a.key === key) ?? { key: key }
        sawSync = false
        waitedEnough = false
        hold = "syncing"
        enough.restart()
        settle()
    }
    // Done when the calendars are in and the first sync ended (or took long enough). A sync that
    // failed, or that ended long ago with no calendar, gives the page back.
    property bool sawSync: false
    property bool waitedEnough: false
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
            if (Theme.motionScale === 0) finish()
        } else if (!calendarsAvailable && ended && (["failed", "offline"].includes(connectedSync.state) || waitedEnough)) {
            hold = ""
            connected = null
        }
    }
    Timer {
        id: enough
        interval: 15000
        onTriggered: { setup.waitedEnough = true; setup.settle() }
    }
    function finish() {
        hold = ""
        connected = null
        handOff()
    }

    // 0-1700 ms: the scene's done sequence (the text rises at 600 ms). 1900 ms: the column fades
    // out (ease-exit) while the week fades in.
    SequentialAnimation {
        id: done
        running: setup.hold === "done" && Theme.motionScale > 0
        PauseAnimation { duration: 1900 * Theme.motionScale }
        ScriptAction { script: { leave.start(); setup.handOff() } }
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
            words.shown = 1
        }
    }

    readonly property var copy: ({
        start: [many ? qsTr("Add your calendars") : qsTr("Add your Google calendar"),
                qsTr("See and manage your events next to your mail, and let people book time with you.")],
        waiting: [qsTr("Continue in your browser"), qsTr("Allow Hyperbox to see your calendar, then come back.")],
        syncing: [qsTr("Getting your events"), qsTr("This takes a few seconds.")],
        done: [qsTr("Your calendar is ready"), qsTr("Your Google events are here.")],
        denied: [qsTr("Google did not allow access"),
                 many ? qsTr("Allow calendar access on the Google page, or connect another account.")
                      : qsTr("Allow calendar access on the Google page.")],
        offline: [many ? qsTr("Add your calendars") : qsTr("Add your Google calendar"),
                  qsTr("Hyperbox is offline. Connect to the internet to continue.")]
    })

    // One row for each account.
    function row(account) {
        const external = { label: qsTr("Connect"), variant: "secondary", icon: "external" }
        const off = Object.assign({}, external, { disabled: true })
        const base = { tone: account.tone ?? 1, name: account.name || account.address, detail: account.address, state: "off" }
        if (phase === "waiting")
            return Object.assign(base, account.key === authorizing
                ? { state: "run", detail: qsTr("finish in your browser"), action: { label: qsTr("Cancel") } }
                : { action: off })
        if (phase === "syncing" || phase === "done")
            return Object.assign(base, account.key === connected?.key
                ? { state: "run", detail: qsTr("getting events…") } : { action: off })
        if (phase === "denied" && account.key === deniedKey)
            return Object.assign(base, { state: "paused", detail: qsTr("access not allowed"),
                action: { label: qsTr("Try again"), variant: "secondary", icon: "external" } })
        return Object.assign(base, { action: online ? external : off })
    }

    clip: true
    contentWidth: width
    contentHeight: Math.max(height, page.implicitHeight)
    boundsBehavior: Flickable.StopAtBounds

    // The column sits a little above the middle of the free space: 2 parts above, 3 below.
    ColumnLayout {
        id: page
        width: setup.width
        height: setup.contentHeight
        spacing: 0
        Item { Layout.fillHeight: true; Layout.verticalStretchFactor: 2; Layout.minimumHeight: Theme.space6 }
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
                    mode: setup.phase === "waiting" ? "waiting"
                        : setup.phase === "syncing" ? "syncing"
                        : setup.phase === "done" ? "done" : "idle"
                }
            }
            ColumnLayout {
                id: words
                Layout.alignment: Qt.AlignHCenter
                Layout.maximumWidth: 380
                Layout.topMargin: 16
                spacing: 6
                // The done text rises 4 px as it fades in, from 600 ms.
                property real shown: 1
                opacity: shown
                transform: Translate { y: 4 * (1 - words.shown) }
                SequentialAnimation {
                    running: setup.phase === "done" && Theme.motionScale > 0
                    PropertyAction { target: words; property: "shown"; value: 0 }
                    PauseAnimation { duration: 600 * Theme.motionScale }
                    NumberAnimation {
                        target: words; property: "shown"; to: 1; duration: 400 * Theme.motionScale
                        easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
                    }
                }
                Label {
                    objectName: "calendarSetupTitle"
                    Layout.fillWidth: true
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.WordWrap
                    style: Theme.text.title
                    color: Theme.fg
                    text: setup.empty ? qsTr("No calendars available") : setup.copy[setup.phase][0]
                }
                Label {
                    Layout.fillWidth: true
                    visible: !setup.empty
                    horizontalAlignment: Text.AlignHCenter
                    wrapMode: Text.WordWrap
                    style: Theme.text.body
                    color: Theme.fgMuted
                    text: setup.copy[setup.phase][1]
                }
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
                    else setup.connectRequested(account)
                }
            }
            Button {
                objectName: "connectGoogleCalendar"
                visible: !setup.many && !setup.empty && ["start", "denied", "offline"].includes(setup.phase)
                Layout.alignment: Qt.AlignHCenter
                Layout.topMargin: 24
                variant: "primary"
                size: "lg"
                icon.name: "google"
                text: setup.phase === "denied" ? qsTr("Try again") : qsTr("Connect Google Calendar")
                enabled: setup.online
                onClicked: setup.connectRequested(setup.accounts[0])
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
        Item { Layout.fillHeight: true; Layout.verticalStretchFactor: 3; Layout.minimumHeight: Theme.space6 }
    }
    WheelScroller { flickable: setup; enabled: setup.contentHeight > setup.height }
}
