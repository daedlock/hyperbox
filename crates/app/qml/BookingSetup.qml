import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// "Set up booking" in Settings › Booking (booking.md J1; artboards BookAppSetupLink, …Taken,
// …Offline, …Calendars, …Hours, …HoursPick, …HoursOffline, …Turning, …Error): three steps, each
// with one question and a live drawing on the right, and Back and Continue in the same place.
// Every choice is saved on this computer at once ("Finish later" keeps it). "Turn on booking" is
// the only moment calendar access leaves the computer; a stop shows which step did not finish,
// and "Try again" goes on from there.
FocusScope {
    id: root
    objectName: "bookingSetup"
    signal finishLater()
    // Booking is on: the setup's last step finished.
    signal turnedOn()

    // The setup as the host edits it; saved on each change.
    property var draft: JSON.parse(JSON.stringify(BookingKit.setup ?? {}))
    readonly property int step: Math.max(1, Math.min(3, draft.step ?? 1))
    readonly property bool turning: !!BookingKit.turning && BookingKit.turning.error === "" || turnCall.busy
    readonly property bool stopped: !!BookingKit.turning && BookingKit.turning.error !== "" && !turnCall.busy
    Component.onCompleted: {
        BookingKit.loadAccounts()
        if (step === 1) checkSlug(draft.slug ?? "")
        Qt.callLater(() => root.forceActiveFocus())
    }

    function edit(fields) {
        draft = Object.assign({}, draft, fields)
        saveLater.restart()
    }
    function save() {
        saveLater.stop()
        saveCall.run("saveSetup", draft)
    }
    Timer { id: saveLater; interval: 300; onTriggered: root.save() }
    BookingCall { id: saveCall }

    function go(step) {
        draft = Object.assign({}, draft, { step: step })
        save()
        rise.restart()
        if (step === 1) checkSlug(draft.slug ?? "")
    }
    function next() {
        if (nextButton.enabled === false || root.turning) return
        if (step < 3) return go(step + 1)
        save()
        turnCall.run("turnOn", {})
    }
    function back() {
        if (root.turning) return
        if (step === 1) { save(); return root.finishLater() }
        go(step - 1)
    }
    BookingCall {
        id: turnCall
        onDone: root.turnedOn()
    }
    Connections {
        target: Booking
        function onOpenConsent(account, url) { Qt.openUrlExternally(url) }
    }

    // The link: checked live as it is typed. "Checking" shows only after 400 ms.
    property string slugState: "free" // free | taken | pending | wait | offline | short | invalid
    property string slugText: ""
    property var suggestions: []
    function cleanSlug(text) {
        return String(text).toLowerCase().replace(/\s+/g, "-").replace(/[^a-z0-9-]/g, "").replace(/-{2,}/g, "-").slice(0, 40)
    }
    function checkSlug(slug) {
        if (BookingKit.offline) { slugState = "offline"; return }
        if (slug.length < 3) { slugState = "short"; return }
        slugState = "pending"
        waitLater.restart()
        checkLater.restart()
    }
    Timer { id: checkLater; interval: 250; onTriggered: slugCall.run("slugCheck", { slug: root.draft.slug, name: root.draft.name }) }
    Timer { id: waitLater; interval: 400; onTriggered: if (root.slugState === "pending") root.slugState = "wait" }
    BookingCall {
        id: slugCall
        onDone: answer => {
            waitLater.stop()
            root.slugState = answer.free ? "free" : "taken"
            root.suggestions = answer.suggestions ?? []
        }
        onFailed: (text, field) => {
            waitLater.stop()
            root.slugState = field === "slug" ? "invalid" : "offline"
            root.slugText = text
        }
    }
    readonly property string slugHint: ({
        taken: qsTr("Someone else has %1.").arg(BookingKit.base + draft.slug),
        short: qsTr("Use at least 3 letters or numbers."),
        offline: qsTr("You are offline. Hyperbox checks the link when you are back online, before booking turns on."),
        invalid: slugText
    })[slugState] ?? qsTr("Letters, numbers and dashes. Spaces become dashes as you type.")

    // The accounts with a chosen calendar, and the ones whose password goes to the service.
    readonly property var chosen: (draft.calendars ?? []).filter(c => c.checkBusy || c.target)
    readonly property var chosenAccounts: BookingKit.accounts.filter(a => chosen.some(c => c.connectionId === String(a.id)))
    readonly property var passwordAccounts: chosenAccounts.filter(a => a.kind === "caldav").map(a => a.name)
    function names(list) {
        return list.length < 2 ? list.join("") : list.slice(0, -1).join(", ") + qsTr(" and ") + list[list.length - 1]
    }

    Keys.onReturnPressed: event => {
        if (event.modifiers & Qt.ControlModifier) return
        event.accepted = true
        root.next()
    }
    Keys.onEnterPressed: event => Keys.returnPressed(event)

    Flickable {
        id: flick
        anchors { left: parent.left; right: parent.right; top: parent.top; bottom: footer.top }
        contentWidth: width
        contentHeight: page.implicitHeight + page.y + 56
        boundsBehavior: Flickable.StopAtBounds
        clip: true
        WheelScroller { flickable: flick }

        ColumnLayout {
            id: page
            // The Settings page column: centered, at most 880 px, 48 px sides (24 px when narrow).
            readonly property int side: flick.width < 640 ? 24 : 48
            x: Math.max(side, (flick.width - width) / 2)
            y: flick.width < 640 ? 28 : 40
            width: Math.min(880, flick.width - 2 * side)
            spacing: 0
            // .bk-setup__top: the title and the steps, 16 px apart, 28 px above the step.
            Label { style: Theme.text.title; font.pixelSize: 24; lineHeight: 32; text: qsTr("Set up booking"); Accessible.role: Accessible.Heading }
            Stepper {
                Layout.topMargin: 16
                Layout.bottomMargin: 28
                labels: [qsTr("Your link"), qsTr("Calendars"), qsTr("Hours")]
                current: root.step - 1
            }
            BookingGrid {
                id: grid
                Layout.fillWidth: true
                transform: rise.shift
                EnterRise { id: rise; target: grid }
                label: [qsTr("Your page"), qsTr("How Hyperbox finds your free times"), qsTr("Your week")][root.step - 1]
                labelExtras: [Label {
                    visible: root.step === 3
                    style: Theme.text.labelSm
                    lineHeight: 24
                    color: Theme.fgSubtle
                    text: BookingKit.zoneLabel(root.draft.schedule?.timezone ?? "")
                }]
                form: [Loader {
                    Layout.fillWidth: true
                    sourceComponent: root.step === 1 ? linkForm
                        : root.step === 2 ? calendarsForm
                        : root.turning || root.stopped ? turningForm : hoursForm
                }]
                drawing: [Loader {
                    Layout.fillWidth: true
                    sourceComponent: [pageAside, calendarsAside, weekAside][root.step - 1]
                }]
            }
        }
    }

    ActionFooter {
        id: footer
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        mark: root.stopped ? "warn" : root.turning ? "" : root.step < 3 ? "check" : BookingKit.offline ? "wifi-off" : "cloud-upload"
        note: root.stopped ? qsTr("Not on yet. Your choices are saved on this computer.")
            : root.turning ? ""
            : root.step < 3 ? qsTr("Saved on this computer as you go.")
            : BookingKit.offline ? qsTr("You are offline. You can turn on booking when you are back online.")
            : root.passwordAccounts.length ? qsTr("The booking service gets a copy of your calendar access. %1 passwords are encrypted.").arg(root.names(root.passwordAccounts))
            : qsTr("The booking service gets a copy of your calendar access.")
        Button {
            objectName: "bookingSetupBack"
            variant: "ghost"
            enabled: !root.turning
            text: root.step === 1 ? qsTr("Finish later") : qsTr("Back")
            tooltip: root.step === 1 ? qsTr("Your choices stay saved on this computer") : ""
            onClicked: root.back()
        }
        Button {
            id: nextButton
            objectName: "bookingSetupNext"
            variant: "primary"
            kbd: "Enter"
            loading: root.turning
            loadingLabel: qsTr("Turning on…")
            text: root.stopped ? qsTr("Try again") : root.step === 3 ? qsTr("Turn on booking") : qsTr("Continue")
            enabled: !(root.step === 1 && root.slugState !== "free" && root.slugState !== "offline")
                && !(root.step === 2 && (root.chosen.length === 0 || !root.chosen.some(c => c.target)))
                && !(root.step === 3 && BookingKit.offline)
            tooltip: enabled ? "" : root.step === 1 ? qsTr("Pick a free link first")
                : root.step === 3 ? qsTr("Connect to the internet to turn on booking")
                : qsTr("Turn on at least one calendar")
            onClicked: root.next()
        }
    }

    // Step 1: the name and the link.
    Component {
        id: linkForm
        ColumnLayout {
            spacing: 0
            Label { style: Theme.text.subtitle; text: qsTr("Choose your link"); Accessible.role: Accessible.Heading }
            BalancedLabel {
                Layout.topMargin: 4
                horizontalAlignment: Text.AlignLeft
                maximumWidth: 360
                style: Theme.text.row
                lineHeight: 20
                color: Theme.fgMuted
                text: qsTr("People open it to book a time with you. Hyperbox filled it in from your %1 account.").arg(BookingKit.accounts[0]?.name ?? "")
            }
            TextField {
                id: nameField
                objectName: "bookingSetupName"
                Layout.fillWidth: true
                Layout.topMargin: 24
                label: qsTr("Your name")
                hint: qsTr("Shown at the top of your page.")
                text: root.draft.name ?? ""
                onTextChanged: if (text !== (root.draft.name ?? "")) root.edit({ name: text })
            }
            TextField {
                id: slugField
                objectName: "bookingSetupSlug"
                Layout.fillWidth: true
                Layout.topMargin: 20
                label: qsTr("Link")
                prefix: BookingKit.base
                hint: root.slugState === "taken" || root.slugState === "invalid" ? "" : root.slugHint
                error: root.slugState === "taken" || root.slugState === "invalid" ? root.slugHint : ""
                text: root.draft.slug ?? ""
                input.inputMethodHints: Qt.ImhNoAutoUppercase | Qt.ImhNoPredictiveText | Qt.ImhPreferLowercase
                onTextChanged: {
                    const clean = root.cleanSlug(text)
                    if (clean !== text) { text = clean; return }
                    if (clean === (root.draft.slug ?? "")) return
                    root.edit({ slug: clean })
                    root.checkSlug(clean)
                }
                trailing: [
                    RowLayout {
                        visible: ["free", "taken", "wait", "offline"].includes(root.slugState)
                        height: 38
                        spacing: 5
                        Icon {
                            name: ({ free: "check", taken: "alert", offline: "wifi-off" })[root.slugState] ?? "clock"
                            size: 14
                            color: root.slugState === "free" ? Theme.success : root.slugState === "taken" ? Theme.danger : Theme.fgSubtle
                        }
                        Label {
                            objectName: "bookingSlugState"
                            style: Theme.text.labelSm
                            color: root.slugState === "free" ? Theme.success : root.slugState === "taken" ? Theme.danger : Theme.fgSubtle
                            text: ({ free: qsTr("Free"), taken: qsTr("Taken"), offline: qsTr("Not checked") })[root.slugState] ?? qsTr("Checking")
                        }
                    }
                ]
            }
            // .bk-suggest: free links, 10 px under the hint.
            RowLayout {
                visible: root.slugState === "taken" && root.suggestions.length > 0
                Layout.topMargin: 8
                spacing: 6
                Label { Layout.rightMargin: 2; style: Theme.text.caption; color: Theme.fgMuted; text: qsTr("Free links:") }
                Repeater {
                    model: root.suggestions
                    delegate: Button {
                        required property string modelData
                        objectName: "bookingSlugSuggestion"
                        size: "sm"
                        variant: "tonal"
                        text: modelData
                        onClicked: {
                            root.edit({ slug: modelData })
                            slugField.text = modelData
                            root.slugState = "free"
                        }
                    }
                }
            }
        }
    }

    // Step 2: the calendars.
    Component {
        id: calendarsForm
        BookingCalendarsStep {
            choices: root.draft.calendars ?? []
            onEdited: choices => root.edit({ calendars: choices })
        }
    }

    // Step 3: the hours.
    Component {
        id: hoursForm
        BookingHoursStep {
            schedule: root.draft.schedule ?? {}
            onEdited: schedule => root.edit({ schedule: schedule })
        }
    }

    // Turning on, or where it stopped.
    Component {
        id: turningForm
        ColumnLayout {
            spacing: 0
            Label {
                style: Theme.text.subtitle
                text: root.stopped ? qsTr("Booking is not on yet") : qsTr("Turning on booking")
                Accessible.role: Accessible.Heading
            }
            BalancedLabel {
                Layout.topMargin: 4
                horizontalAlignment: Text.AlignLeft
                maximumWidth: 300
                style: Theme.text.row
                lineHeight: 20
                color: Theme.fgMuted
                text: !root.stopped ? qsTr("This takes a few seconds.")
                    : BookingKit.turning.step > 1 ? qsTr("The booking service stopped answering. Your link is reserved. Nothing else changed.")
                    : qsTr("The booking service stopped answering. Nothing changed.")
            }
            // The steps of "Turn on" (kit SetupSteps): done, running, waiting; where it stopped.
            SetupSteps {
                objectName: "bookingTurnSteps"
                Layout.fillWidth: true
                Layout.topMargin: 20
                readonly property int at: BookingKit.turning?.step ?? 1
                function state(n) {
                    return n < at ? "done" : n > at ? "wait" : root.stopped ? "warn" : "run"
                }
                steps: [
                    { state: state(1), label: qsTr("Reserve %1").arg(BookingKit.base + (root.draft.slug ?? "")) },
                    { state: state(2), label: BookingKit.count(root.chosen.filter(c => c.checkBusy).length, qsTr("Copy the access to 1 calendar"), qsTr("Copy the access to %1 calendars"))
                        + BookingKit.count(root.chosenAccounts.length, qsTr(" in 1 account"), qsTr(" in %1 accounts")),
                      detail: root.stopped && at === 2 ? BookingKit.turning.error : "" },
                    { state: state(3), label: BookingKit.snapshot.kept > 0 ? BookingKit.count(BookingKit.snapshot.kept, qsTr("Bring back your event type with your hours"), qsTr("Bring back your %1 event types with your hours"))
                        : qsTr("Make “30 min meeting” with your hours"),
                      detail: root.stopped && at === 3 ? BookingKit.turning.error : "" }
                ].map((s, i) => i === 0 && root.stopped && at === 1 ? Object.assign(s, { detail: BookingKit.turning.error }) : s)
            }
        }
    }

    // The drawings.
    Component {
        id: pageAside
        ColumnLayout {
            spacing: 0
            BookingPageCard {
                Layout.fillWidth: true
                slug: root.draft.slug ?? ""
                name: root.draft.name ?? ""
                types: [{ title: qsTr("30 min meeting"), meta: qsTr("30 min · Google Meet"), color: 1 }]
            }
            BalancedLabel {
                Layout.topMargin: 12
                horizontalAlignment: Text.AlignLeft
                maximumWidth: 320
                style: Theme.text.caption
                color: Theme.fgMuted
                text: BookingKit.snapshot.kept > 0 ? qsTr("Hyperbox brings back your event types from last time. You can change them later.")
                    : qsTr("Hyperbox also makes your first event type, “30 min meeting”. You can change it or add more later.")
            }
        }
    }
    Component {
        id: calendarsAside
        BookingFreeTimes {
            choices: root.draft.calendars ?? []
            weekly: root.draft.schedule?.weekly ?? []
        }
    }
    Component {
        id: weekAside
        ColumnLayout {
            spacing: 0
            BookingWeek {
                Layout.fillWidth: true
                weekly: root.draft.schedule?.weekly ?? []
                locked: root.turning
                onEdited: week => root.edit({ schedule: Object.assign({}, root.draft.schedule, { weekly: week }) })
            }
            BalancedLabel {
                Layout.topMargin: 12
                horizontalAlignment: Text.AlignLeft
                maximumWidth: 260
                style: Theme.text.caption
                color: Theme.fgMuted
                text: qsTr("Drag the top or bottom of a block to change the hours. Click an empty day to add hours.")
            }
        }
    }
}
