import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// The page of one Settings section: the area
// right of the section list. Artboards Settings (Appearance), Accounts, Notifications, AccountPage and
// RemoveAccount. It fills its parent, so a sidebar that shows SettingsNav can place it next to
// the nav. Changes apply at once and show no toast; an error shows an error toast.
//
// Not shown until the app can honor them (spec rule 3, no dead controls): Accent and Quiet mode
// (Appearance), "Allowed senders" (no allow list yet), the account page's
// "Edit" server (no engine call to change an IMAP server) and "Change password" (no artboard for
// the triage.md H7 dialog).
Item {
    id: root

    // Islands: each page is an island (rounded corners).
    property bool island: false
    // { theme: system | dark | light, density: compact | comfortable,
    //   motion: system | full | reduced } (QtCore Settings in Main.qml).
    required property QtObject appearance
    // Sender lookups and remote content settings (QtCore Settings in Main.qml; the reader reads it).
    required property QtObject privacy
    required property QtObject notifications
    required property QtObject desktop
    // { preparedPages } (QtCore Settings in Main.qml; the reader reads it).
    required property QtObject advanced
    // UpdateFlow (Main.qml): Settings › About.
    required property QtObject updates
    // The section to show: one of `sections`.
    property string section: sections[0]
    // "Add account" runs in place of the section.
    property bool adding: false
    // The account whose page shows (S2); -1 for the account list.
    property real accountId: -1

    readonly property var sections: [qsTr("Appearance"), qsTr("Accounts"), qsTr("Notifications"), qsTr("Booking"), qsTr("Advanced"), qsTr("About")]
    readonly property var accounts: JSON.parse(MailService.accountsJson)
    readonly property var states: JSON.parse(MailService.accountStatesJson)
    readonly property var account: accounts.find(a => a.id === accountId) ?? null
    // Every account has the same sync window; the first one's shows.
    readonly property string syncWindow: accounts.length > 0 ? accounts[0].syncWindow : "14"
    // The window changed in this run: the running syncs keep the old one until a restart.
    property bool windowChanged: false
    // The account in the remove dialog: { id, name, tone, address }.
    property var removing: null
    // The account that signs in again with Google; -1 for none.
    property real signingIn: -1
    // That sign-in's page is open in the browser, at `signInUrl`.
    property bool signInWaiting: false
    property string signInUrl
    // Seams for tests (no browser opens, no sign-in starts): a page of a provider, and a
    // browser sign-in again.
    property var openUrl: url => Qt.openUrlExternally(url)
    property var reconnectAccount: id => MailService.reconnectAccount(id)
    property var cancelSignIn: () => MailService.cancelSignIn()
    property var openBridge: () => MailService.openBridge()
    // The card whose new password or "Try again" runs, for its toast: the account's state
    // may change before the answer comes.
    property string fixing
    // Something here wants the keyboard: Esc and the mail's keys stay here.
    readonly property bool busy: adding || removeDialog.visible || accountMenu.visible || section === qsTr("Booking") && bookingPage.busy

    // For tst_Settings.qml.
    readonly property alias themeControl: themeControl
    readonly property alias layoutControl: layoutControl
    readonly property alias densityControl: densityControl
    readonly property alias motionControl: motionControl
    readonly property alias windowControl: windowControl
    readonly property alias blockImages: blockImages
    readonly property alias accountList: accountList
    readonly property alias accountPage: accountPage
    readonly property alias accountMenu: accountMenu
    readonly property alias removeDialog: removeDialog
    readonly property alias toast: toast
    readonly property alias stack: stack

    // An account was added from Settings, with the calendars it connected.
    signal added(string name, var calendars)
    // "Open Outbox" in the remove dialog.
    signal openOutbox()
    // The bookings list in Calendar ("bookings").
    signal bookingRequested(string view)
    // Settings › Booking: back to the reply that started the setup; to the mail; a new message
    // with a text; Share times in a message.
    signal bookingBackToReply()
    signal bookingClosed()
    signal bookingCompose(string text)
    signal bookingShareTimes()

    function openSection(name) {
        sectionPages[sections.indexOf(name)].scrollTop()
        section = name
        adding = false
        accountId = -1
    }
    function openAccount(id) {
        if (accountId !== id) accountPage.fixStep = ""
        accountView.scrollTop()
        accountId = id
        MailService.requestServices(id)
        requestBridge()
    }
    // The stack follows `section` and `account`: a section replaces it, with the motion's
    // direction from the menu order; an account's page opens on top of Accounts.
    readonly property var sectionPages: [appearancePage, accountsPage, notificationsPage, bookingPage, advancedPage, aboutPage]
    readonly property alias aboutPage: aboutPage
    readonly property alias updateStatus: updateStatus

    // From the More menu, the palette and the toasts (updates.md, focus): "updateNow" starts the
    // download with the focus on the status; "check" starts a check; "restart" and "notes" put
    // the focus on "Restart to update" or "All release notes".
    function focusAbout(focus) {
        if (section !== qsTr("About")) openSection(qsTr("About"))
        if (focus === "updateNow") {
            updates.updateNow()
            updateStatus.statusItem.forceActiveFocus(Qt.TabFocusReason)
        } else if (focus === "check") {
            updates.check()
            updateStatus.checkButton.forceActiveFocus(Qt.TabFocusReason)
        } else if (focus === "restart") {
            updateStatus.primaryButton.forceActiveFocus(Qt.TabFocusReason)
        } else if (focus === "notes") {
            allNotes.forceActiveFocus(Qt.TabFocusReason)
        }
    }
    function syncStack() {
        const page = sectionPages[sections.indexOf(section)]
        const base = stack.pages[0] ?? null
        if (base !== page) stack.show(page, sectionPages.indexOf(page) > sectionPages.indexOf(base))
        const open = section === qsTr("Accounts") && account !== null
        if (open && stack.depth === 1) stack.open(accountView)
        else if (!open && stack.depth > 1) stack.back()
    }
    onSectionChanged: syncStack()
    onAccountChanged: syncStack()
    Component.onCompleted: syncStack()

    // FixBridgeCert: the certificates, whenever the card shows.
    function requestBridge() {
        accountPage.bridgeFacts = null
        if (states.find(a => a.id === accountId)?.fix === "bridgeCert") MailService.bridgeCertificates(accountId)
    }
    // After openAccount: the focus on the card's first action, once the page is laid out.
    function focusFix() {
        Qt.callLater(() => { if (accountPage.visible) accountPage.focusFix() })
    }

    // "Sign in again" for an account that signs in in the browser (Google or Microsoft).
    function reconnect() {
        if (!["google", "microsoft"].includes(account?.signIn) || signingIn >= 0) return
        signingIn = account.id
        root.reconnectAccount(account.id)
    }
    // A step of that sign-in: the browser opens; the end comes back as a toast.
    function signInStep(account, state, text, url) {
        if (signingIn < 0 || account !== signingIn) return
        if (state === "browser") {
            signInUrl = url
            root.openUrl(url)
            return
        }
        if (state === "waiting") {
            signInWaiting = true
            return
        }
        signingIn = -1
        signInWaiting = false
        if (state === "cancelled") return
        // The sign-in worked, but the account still cannot read mail: the card says why.
        if (state === "refused" || (state === "done" && accountPage.fix !== "")) {
            accountPage.fixAnswered(state === "done" ? "done" : "refused")
            if (state === "refused") return
        }
        showToast(text, state !== "done")
        if (accountPage.visible) accountPage.signInButton.forceActiveFocus(Qt.OtherFocusReason)
    }

    // An account's sync health in the words of triage.md: [status, detail].
    function health(id) {
        const s = states.find(a => a.id === id)
        // The short cause of a card.
        const fix = ({ outlookImap: qsTr("IMAP is off"), fastmailPlan: qsTr("Password not accepted"),
                       adminConsent: qsTr("Mail needs approval"), bridgeCert: qsTr("Bridge certificate changed") })[s?.fix ?? ""]
        if (fix) return ["error", fix]
        switch (s ? s.state : "syncing") {
        case "idle": return ["synced", qsTr("Synced just now")]
        case "offline": return ["error", qsTr("Offline")]
        case "busy": return ["error", qsTr("Server busy")]
        case "signIn": return ["error", qsTr("Sign-in expired")]
        case "failed": return ["error", qsTr("Could not sync")]
        default: return ["syncing", qsTr("Syncing…")]
        }
    }

    function askRemove(account) {
        removing = account
        MailService.countUnsent(account.id)
    }
    function showToast(message, error) {
        toast.tone = error ? "error" : ""
        toast.icon = error ? "alert" : "check"
        toast.message = message
        toast.show()
    }

    Connections {
        target: MailService
        function onUnsentCounted(account, count) {
            if (!root.removing || root.removing.id !== account) return
            removeDialog.unsent = count
            removeDialog.busy = false
            removeDialog.open()
        }
        function onAccountRemoved(account, error) {
            if (!root.removing || root.removing.id !== account) return
            const name = root.removing.name
            removeDialog.close()
            root.removing = null
            if (error === "" && root.accountId === account) root.accountId = -1
            root.showToast(error === "" ? qsTr("%1 removed.").arg(name) : error, error !== "")
            // The last account: first-run setup (Welcome) takes over in Main.qml.
            if (error === "") AccountSetup.refresh()
        }
        function onAccountUpdated(account, error) {
            if (error !== "") root.showToast(error, true)
        }
        function onSyncWindowSaved(error) {
            if (error !== "") root.showToast(error, true)
        }
        // A card's new app password or "Try again".
        function onFixFinished(account, state, text) {
            const name = root.accounts.find(a => a.id === account)?.name ?? ""
            if (account === root.accountId) {
                if (state === "changed") root.requestBridge()
                accountPage.fixAnswered(state)
            }
            if (state === "done")
                root.showToast((root.fixing === "adminConsent" ? qsTr("%1 mail is syncing again.") : qsTr("%1 is syncing again.")).arg(name), false)
            root.fixing = ""
        }
        function onBridgeCertificatesFound(account, json) {
            if (account === root.accountId) accountPage.bridgeFacts = JSON.parse(json)
        }
        function onServicesReady(account, json) {
            if (account === root.accountId) accountPage.calendars = JSON.parse(json).calendars
        }
        // "Sign in again" on an account's page.
        function onGoogleSignIn(account, state, text, url) {
            root.signInStep(account, state, text, url)
        }
        function onMicrosoftSignIn(account, state, json) {
            const step = JSON.parse(json)
            root.signInStep(account, state, step.text, step.url)
        }
    }

    // The account chooser inside Settings. Cancel returns to the account list. A new flow
    // each time.
    Loader {
        anchors.fill: parent
        active: root.adding
        sourceComponent: AddAccount {
            firstRun: false
            onClosed: root.adding = false
            onAdded: (name, calendars) => {
                root.adding = false
                root.added(name, calendars)
                root.showToast(qsTr("%1 added.").arg(name), false)
            }
        }
    }

    // The section pages and an account's page (S2) in one NavStack: a section from the
    // menu replaces the stack; an account opens on top of Accounts.
    NavStack {
        id: stack
        anchors.fill: parent
        visible: !root.adding
    }

    // .hb-settings: padding 28px 56px; the content is at most 880 px wide. Opaque, for the stack.
    component SettingsPage: Rectangle {
        default property alias content: column.data
        function scrollTop() { flick.contentY = 0 }
        visible: false
        color: Theme.pageGround
        radius: root.island ? Theme.radiusMd : 0
        Flickable {
            id: flick
            anchors.fill: parent
            contentWidth: width
            contentHeight: column.implicitHeight + column.anchors.topMargin * 2
            boundsBehavior: Flickable.StopAtBounds
            clip: true

            WheelScroller { flickable: flick }

            ColumnLayout {
                id: column
                anchors { left: parent.left; right: parent.right; top: parent.top; leftMargin: 56; rightMargin: 56; topMargin: 28 }
                spacing: 0
            }
        }
    }
    // A section's page: its name, the lede, then its rows.
    component SectionPage: SettingsPage {
        id: sectionPage
        required property string title
        required property string lede
        property bool canAdd: false
        signal addClicked()

        RowLayout {
            Layout.fillWidth: true
            Layout.maximumWidth: 880
            spacing: 12
            // .hb-settings__h: margin-bottom 4px.
            Label {
                Layout.fillWidth: true
                Layout.bottomMargin: 4
                style: Theme.text.title
                color: Theme.fg
                text: sectionPage.title
                Accessible.role: Accessible.Heading
            }
            Button {
                visible: sectionPage.canAdd
                icon.name: "plus"
                text: qsTr("Add account")
                onClicked: sectionPage.addClicked()
            }
        }
        // .hb-settings__lede: 400 14px/22px, fg-muted, margin-bottom 16px, at most 52ch.
        Label {
            Layout.fillWidth: true
            Layout.maximumWidth: 460
            Layout.bottomMargin: 16
            style: Theme.text.body
            color: Theme.fgMuted
            wrapMode: Text.WordWrap
            text: sectionPage.lede
        }
    }

    SectionPage {
        id: appearancePage
        title: qsTr("Appearance")
        lede: qsTr("How Hyperbox looks on this computer. Changes apply right away.")

        ColumnLayout {
            Layout.fillWidth: true
            spacing: 0

            SettingRow {
                title: qsTr("Theme")
                description: qsTr("System follows your desktop: light or dark, and its Material You colors.")
                Segmented {
                    id: themeControl
                    label: qsTr("Theme")
                    options: [
                        { value: "system", label: qsTr("System") },
                        { value: "dark", label: qsTr("Dark") },
                        { value: "light", label: qsTr("Light") }
                    ]
                    value: root.appearance.theme
                    onActivated: v => root.appearance.theme = v
                }
            }
            SettingRow {
                title: qsTr("Layout")
                description: qsTr("Islands sets the mail list and the reader apart on a quiet frame. Classic keeps one flat window.")
                Segmented {
                    id: layoutControl
                    label: qsTr("Layout")
                    options: [
                        { value: "classic", label: qsTr("Classic") },
                        { value: "islands", label: qsTr("Islands") }
                    ]
                    value: root.appearance.layout
                    onActivated: v => root.appearance.layout = v
                }
            }
            SettingRow {
                title: qsTr("Density")
                description: qsTr("Compact fits more threads. Comfortable shows the subject on a second line.")
                Segmented {
                    id: densityControl
                    label: qsTr("Density")
                    options: [
                        { value: "compact", label: qsTr("Compact") },
                        { value: "comfortable", label: qsTr("Comfortable") }
                    ]
                    value: root.appearance.density
                    onActivated: v => root.appearance.density = v
                }
            }
            SettingRow {
                title: qsTr("Relative timestamps")
                description: qsTr("Show how long ago mail arrived. Hover over a time for the exact date and time.")
                Switch {
                    text: qsTr("Relative timestamps")
                    hideLabel: true
                    checked: root.appearance.relativeTimestamps
                    onToggled: root.appearance.relativeTimestamps = checked
                }
            }
            SettingRow {
                title: qsTr("Dim read threads")
                description: qsTr("Dim text, avatars and icons in threads you have read.")
                Switch {
                    text: qsTr("Dim read threads")
                    hideLabel: true
                    checked: root.appearance.dimReadThreads
                    onToggled: root.appearance.dimReadThreads = checked
                }
            }
            SettingRow {
                title: qsTr("Match HTML mail to the theme")
                description: qsTr("Use theme colors for formatted mail. Photos and logos keep their colors.")
                Switch {
                    objectName: "matchHtmlMailSwitch"
                    text: qsTr("Match HTML mail to the theme")
                    hideLabel: true
                    checked: root.appearance.matchHtmlMail !== false
                    onToggled: root.appearance.matchHtmlMail = checked
                }
            }
            SettingRow {
                title: qsTr("Motion")
                description: qsTr("System follows your desktop’s animation setting. Reduced keeps fades and stops movement.")
                Segmented {
                    id: motionControl
                    label: qsTr("Motion")
                    options: [
                        { value: "system", label: qsTr("System") },
                        { value: "full", label: qsTr("Full") },
                        { value: "reduced", label: qsTr("Reduced") }
                    ]
                    value: root.appearance.motion
                    onActivated: v => root.appearance.motion = v
                }
            }
        }
    }

    SectionPage {
        id: accountsPage
        title: qsTr("Accounts")
        lede: qsTr("Mail for every account is stored on this computer. Sign-in details live in your system keyring.")
        canAdd: true
        onAddClicked: root.adding = true

        // One card per account, 8 px apart, then the rows for every account.
        ColumnLayout {
            id: accountList
            Layout.fillWidth: true
            Layout.bottomMargin: 20
            spacing: 8
            Repeater {
                model: root.accounts
                delegate: AccountRow {
                    id: row
                    required property var modelData
                    readonly property var health: root.health(modelData.id)
                    tone: modelData.tone
                    name: modelData.name
                    address: modelData.address
                    status: health[0]
                    detail: health[1]
                    readonly property string fix: root.states.find(a => a.id === modelData.id)?.fix ?? ""
                    action: fix === "bridgeCert" ? qsTr("Review") : fix ? qsTr("Fix") : ""
                    onClicked: root.openAccount(modelData.id)
                    onActionClicked: {
                        root.openAccount(modelData.id)
                        root.focusFix()
                    }
                    onOptionsClicked: {
                        accountMenu.account = modelData
                        accountMenu.popup(row.optionsButton, 0, row.optionsButton.height + 4)
                    }
                }
            }
        }
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 0

            SettingRow {
                title: qsTr("Sync window")
                description: qsTr("How far back Hyperbox downloads mail for every account. Older mail loads when you scroll to the end of a list.")
                Select {
                    id: windowControl
                    Layout.fillWidth: true
                    label: qsTr("Sync window")
                    hideLabel: true
                    options: [
                        { value: "14", label: qsTr("14 days") },
                        { value: "30", label: qsTr("30 days") },
                        { value: "90", label: qsTr("90 days") },
                        { value: "365", label: qsTr("1 year") },
                        { value: "all", label: qsTr("All mail") }
                    ]
                    value: root.syncWindow
                    // The engine keeps a running sync's window: say when the new one applies.
                    hint: root.windowChanged ? qsTr("Applies the next time Hyperbox starts.") : ""
                    onActivated: v => {
                        if (v === root.syncWindow) return
                        root.windowChanged = true
                        MailService.setSyncWindow(v)
                    }
                }
            }
            SettingRow {
                title: qsTr("Block remote images")
                description: qsTr("Images from the web can tell senders when you read their mail. When this is on, each message offers “Show images”.")
                Switch {
                    id: blockImages
                    text: qsTr("Block remote images")
                    hideLabel: true
                    checked: root.privacy.blockRemoteImages
                    onToggled: root.privacy.blockRemoteImages = checked
                }
            }
            SettingRow {
                title: qsTr("Gravatar photos")
                description: qsTr("Look up sender photos by sharing a hash of each email address with Gravatar.")
                Switch {
                    text: qsTr("Gravatar photos")
                    hideLabel: true
                    checked: root.privacy.gravatar
                    onToggled: root.privacy.gravatar = checked
                }
            }
            SettingRow {
                title: qsTr("Company logos")
                description: AppInfo.companyLogosAvailable
                    ? qsTr("Look up company logos by sharing sender domains with Logo.dev.")
                    : root.privacy.companyLogos
                        ? qsTr("Showing saved company logos. New logo lookups are unavailable in this build.")
                        : qsTr("Company logo lookups are unavailable in this build.")
                Switch {
                    text: qsTr("Company logos")
                    hideLabel: true
                    enabled: AppInfo.companyLogosAvailable || checked
                    checked: root.privacy.companyLogos
                    onToggled: root.privacy.companyLogos = checked
                }
            }
        }
    }

    SectionPage {
        id: notificationsPage
        title: qsTr("Notifications")
        lede: qsTr("Desktop notifications for new mail. Changes apply right away.")

        ColumnLayout {
            Layout.fillWidth: true
            Layout.maximumWidth: 880
            spacing: 0

            // Settings › Notifications artboard: one choice for all accounts, then
            // one for each account when there is more than one.
            SettingRow {
                id: scopeRow
                readonly property var names: ({
                    all: qsTr("All new mail"),
                    people: qsTr("Mail from people"),
                    nothing: qsTr("Nothing")
                })
                title: qsTr("Notify me about")
                description: ({
                    all: qsTr("Every new message in your inboxes. One notification per account, kept current."),
                    people: qsTr("Never for receipts, notifications or mailing lists."),
                    nothing: qsTr("No notifications for new mail. Problems that stop your mail still notify you.")
                })[root.notifications.scope]
                Segmented {
                    label: qsTr("Notify me about")
                    options: ["all", "people", "nothing"].map(v => ({ value: v, label: scopeRow.names[v] }))
                    value: root.notifications.scope
                    onActivated: v => root.notifications.scope = v
                }
            }
            // An in-page group: a line above, the label, a sub line.
            ColumnLayout {
                visible: root.accounts.length > 1
                Layout.fillWidth: true
                spacing: 0
                Separator { Layout.fillWidth: true }
                Label {
                    Layout.topMargin: 28
                    style: Theme.text.label
                    color: Theme.fg
                    text: qsTr("Accounts")
                    Accessible.role: Accessible.Heading
                }
                Label {
                    Layout.topMargin: 2
                    Layout.bottomMargin: 12
                    style: Theme.text.caption
                    color: Theme.fgMuted
                    text: qsTr("Change it for one account.")
                }
                Repeater {
                    model: root.accounts
                    delegate: ColumnLayout {
                        id: accountScope
                        required property var modelData
                        Layout.fillWidth: true
                        spacing: 0
                        Separator { Layout.fillWidth: true }
                        // .hb-setting with padding 12px 0, its parts centered.
                        RowLayout {
                            Layout.fillWidth: true
                            Layout.topMargin: 12
                            Layout.bottomMargin: 12
                            spacing: 32
                            AccountName {
                                Layout.preferredWidth: 300
                                Layout.maximumWidth: 300
                                tone: accountScope.modelData.tone
                                name: accountScope.modelData.name
                                address: accountScope.modelData.address
                            }
                            Select {
                                Layout.fillWidth: true
                                variant: "inline"
                                label: qsTr("Notify me about, %1").arg(accountScope.modelData.name)
                                listWidth: 300
                                options: [{ value: "same", label: qsTr("Same as all accounts"), hint: scopeRow.names[root.notifications.scope] }]
                                    .concat(["all", "people", "nothing"].map(v => ({ value: v, label: scopeRow.names[v] })))
                                value: root.notifications.scopeFor(accountScope.modelData)
                                onActivated: v => root.notifications.setScope(accountScope.modelData, v)
                            }
                        }
                    }
                }
            }
            SettingRow {
                title: qsTr("Start Hyperbox when I log in")
                Switch {
                    id: loginSwitch
                    text: qsTr("Start Hyperbox when I log in")
                    hideLabel: true
                    property bool requested: false
                    enabled: !root.desktop.liveProfile || root.desktop.backgroundReady
                    checked: enabled ? root.notifications.login : requested
                    onToggled: {
                        if (root.desktop.liveProfile) {
                            requested = checked
                            root.desktop.requestBackground(checked)
                        } else {
                            root.notifications.login = checked
                        }
                    }
                }
            }
        }
    }

    // S2: one account.
    SettingsPage {
        id: accountView
        AccountPage {
            id: accountPage
            account: root.account ?? { id: -1, tone: 1, name: "", address: "", provider: "", signIn: "", server: "" }
            accounts: root.accounts
            signingIn: root.signingIn >= 0 && root.signingIn === root.accountId
            onBack: root.accountId = -1
            onRenamed: name => MailService.updateAccount(root.account.id, name, root.account.tone)
            onColorChosen: tone => MailService.updateAccount(root.account.id, root.account.name, tone)
            signInExpired: root.states.some(a => a.id === root.accountId && a.state === "signIn")
            syncState: root.states.find(a => a.id === root.accountId) ?? null
            signInWaiting: root.signInWaiting && root.signingIn === root.accountId
            signInUrl: root.signInUrl
            onSignInAgain: root.reconnect()
            onOpenUrl: url => root.openUrl(url)
            onCancelSignIn: root.cancelSignIn()
            onChangePassword: password => {
                root.fixing = fix
                MailService.changePassword(root.account.id, password)
            }
            onRetryBlocked: {
                root.fixing = fix
                MailService.retryBlocked(root.account.id)
            }
            onTrustCertificate: fingerprint => {
                root.fixing = fix
                MailService.trustCertificate(root.account.id, fingerprint)
            }
            onDeclineCertificate: MailService.declineCertificate(root.account.id)
            onOpenBridge: root.openBridge()
            onFixChanged: if (fix === "bridgeCert" && root.accountId >= 0) MailService.bridgeCertificates(root.accountId)
            onRemoveClicked: root.askRemove(root.account)
        }
    }

    SectionPage {
        id: advancedPage
        title: qsTr("Advanced")
        lede: qsTr("How Hyperbox uses the memory of this computer. Changes apply right away.")

        ColumnLayout {
            Layout.fillWidth: true
            spacing: 0

            SettingRow {
                title: qsTr("Prepare messages")
                description: qsTr("Hyperbox prepares the messages you are likely to open next, so they open at once. Each prepared message uses about 40 MB of memory.")
                Segmented {
                    objectName: "preparedPagesControl"
                    label: qsTr("Prepare messages")
                    options: [
                        { value: 0, label: qsTr("Off") },
                        { value: 2, label: qsTr("2 messages") },
                        { value: 4, label: qsTr("4 messages") }
                    ]
                    value: root.advanced.preparedPages
                    onActivated: v => root.advanced.preparedPages = v
                }
            }
        }
    }

    // Settings › About (artboard Updates): the update status with its
    // control, the two switches (only where they can act), what is new in this version, the
    // version and the source code.
    SectionPage {
        id: aboutPage
        title: qsTr("About")
        lede: qsTr("The version of Hyperbox on this computer, and how it stays up to date.")

        readonly property QtObject flow: root.updates
        readonly property string kind: flow.kind
        readonly property string tag: kind === "appimage" ? qsTr("stable")
            : kind === "package" ? (flow.source.packageLabel !== "" ? flow.source.packageLabel : qsTr("distribution package"))
            : qsTr("source build")
        readonly property var notes: flow.installedNotes

        ColumnLayout {
            Layout.fillWidth: true
            spacing: 0

            SettingRow {
                title: qsTr("Updates")
                description: aboutPage.kind === "appimage" ? qsTr("Installed as an AppImage. Updates come from GitHub releases.")
                    : aboutPage.kind === "package" ? (aboutPage.flow.source.packageSource !== ""
                        ? qsTr("Installed from %1. Your package manager updates Hyperbox.").arg(aboutPage.flow.source.packageSource)
                        : qsTr("Packaged by your distribution. Your package manager updates Hyperbox."))
                    : qsTr("Hyperbox cannot update this copy itself.")
                UpdateStatus {
                    id: updateStatus
                    flow: aboutPage.flow
                    openUrl: root.openUrl
                }
            }
            SettingRow {
                visible: aboutPage.kind !== "source"
                title: qsTr("Check for new versions")
                description: qsTr("Asks GitHub every few hours. When this is off, Hyperbox checks only when you press “Check\u00a0for\u00a0updates”.")
                Switch {
                    objectName: "checkAutomaticallySwitch"
                    text: qsTr("Check for new versions")
                    hideLabel: true
                    checked: aboutPage.flow.prefs.checkAutomatically
                    enabled: aboutPage.flow.status !== "checking" && aboutPage.flow.status !== "restarting"
                    onToggled: aboutPage.flow.prefs.checkAutomatically = checked
                }
            }
            SettingRow {
                visible: aboutPage.kind === "appimage"
                title: qsTr("Install updates automatically")
                description: qsTr("Downloads new versions in the background. They install when you quit. When this is off, Hyperbox shows the new version and waits for you.")
                Switch {
                    objectName: "installAutomaticallySwitch"
                    text: qsTr("Install updates automatically")
                    hideLabel: true
                    checked: aboutPage.flow.prefs.installAutomatically
                    enabled: aboutPage.flow.status !== "checking" && aboutPage.flow.status !== "restarting"
                    onToggled: aboutPage.flow.prefs.installAutomatically = checked
                }
            }
            SettingRow {
                title: qsTr("What is new")
                description: qsTr("Hyperbox %1").arg(aboutPage.flow.version)
                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.maximumWidth: 480
                    spacing: 6
                    Repeater {
                        model: aboutPage.notes.length
                        RowLayout {
                            required property int index
                            Layout.fillWidth: true
                            spacing: 0
                            Item {
                                Layout.alignment: Qt.AlignTop
                                implicitWidth: 26
                                implicitHeight: 18
                                Rectangle { x: 6; y: 7; width: 4; height: 4; radius: 2; color: Theme.fgSubtle }
                            }
                            Label {
                                Layout.fillWidth: true
                                style: Theme.text.row
                                color: Theme.fgMuted
                                wrapMode: Text.WordWrap
                                text: aboutPage.notes[index]
                            }
                        }
                    }
                    RowLayout {
                        Layout.topMargin: aboutPage.notes.length > 0 ? 6 : 0
                        spacing: 4
                        TextLink {
                            id: allNotes
                            text: qsTr("All release notes")
                            onClicked: root.openUrl(updateStatus.releasesUrl)
                        }
                        Icon { name: "external"; size: 12; color: Theme.accent }
                    }
                }
            }
            SettingRow {
                title: qsTr("Version")
                description: qsTr("Give this number when you report a problem.")
                RowLayout {
                    spacing: 12
                    RowLayout {
                        spacing: 4
                        Label {
                            style: Theme.text.label
                            color: Theme.fg
                            font.features: { "tnum": 1 }
                            text: aboutPage.flow.version
                        }
                        Label {
                            style: Theme.text.control
                            color: Theme.fgMuted
                            text: "· " + aboutPage.tag
                        }
                    }
                    // The kit CopyField swap: "Copied" with a check for duration-copied, at the
                    // same width, the focus kept; no toast.
                    Button {
                        id: copyVersion
                        objectName: "copyVersion"
                        variant: "ghost"
                        size: "sm"
                        Layout.minimumWidth: 118
                        readonly property bool copied: copiedTimer.running
                        icon.name: copied ? "check" : "copy"
                        text: copied ? qsTr("Copied") : qsTr("Copy version")
                        Accessible.description: copied ? qsTr("Copied") : ""
                        onClicked: {
                            versionClipboard.text = qsTr("Hyperbox %1 (%2)").arg(aboutPage.flow.version)
                                .arg(aboutPage.kind === "appimage" ? "AppImage" : aboutPage.kind === "package" ? aboutPage.tag : qsTr("source build"))
                            versionClipboard.selectAll()
                            versionClipboard.copy()
                            versionClipboard.clear()
                            copiedTimer.restart()
                        }
                        Timer { id: copiedTimer; interval: Theme.timing.durationCopied }
                        TextEdit { id: versionClipboard; visible: false }
                    }
                }
            }
            SettingRow {
                title: qsTr("Source code")
                description: qsTr("Free software under the GNU General Public License, version 3 or later.")
                RowLayout {
                    spacing: 16
                    RowLayout {
                        spacing: 4
                        TextLink { text: "github.com/daedlock/hyperbox"; onClicked: root.openUrl("https://github.com/daedlock/hyperbox") }
                        Icon { name: "external"; size: 12; color: Theme.accent }
                    }
                    RowLayout {
                        spacing: 4
                        TextLink { text: qsTr("Report a problem"); onClicked: root.openUrl("https://github.com/daedlock/hyperbox/issues/new") }
                        Icon { name: "external"; size: 12; color: Theme.accent }
                    }
                }
            }
        }
    }

    // Settings › Booking (owner, 2026-11-28): off, the setup, the booking settings and their
    // pages (BookingSettingsPage). The page is made only while it shows; what must stay (the
    // setup's choices, the copy) is in the booking service. `open()` before it shows names the
    // page it starts on.
    Rectangle {
        id: bookingPage
        visible: false
        color: Theme.pageGround
        radius: root.island ? Theme.radiusMd : 0
        property string page: "auto"
        property string itemId: ""
        property string reply: ""
        readonly property bool busy: bookingLoader.item?.busy ?? false
        function scrollTop() { bookingLoader.item?.scrollTop() }
        function open(page, id = "") {
            bookingPage.page = page
            bookingPage.itemId = id
            bookingLoader.item?.open(page, id)
        }
        Loader {
            id: bookingLoader
            anchors.fill: parent
            active: bookingPage.visible
            focus: true
            onActiveChanged: if (!active) {
                bookingPage.page = "auto"
                bookingPage.itemId = ""
                bookingPage.reply = ""
            }
            sourceComponent: BookingSettingsPage {
                page: bookingPage.page
                itemId: bookingPage.itemId
                reply: bookingPage.reply
                radius: bookingPage.radius
                onBackToReply: root.bookingBackToReply()
                onClosed: root.bookingClosed()
                onCompose: text => root.bookingCompose(text)
                onOpenBookings: root.bookingRequested("bookings")
                onShareTimes: root.bookingShareTimes()
            }
        }
    }
    readonly property alias bookingPage: bookingPage

    Toast {
        id: toast
    }

    Menu {
        id: accountMenu
        property var account: null
        MenuItem {
            text: qsTr("Remove account")
            icon.name: "trash"
            danger: true
            onTriggered: root.askRemove(accountMenu.account)
        }
    }

    // S3 of the spec: says what is lost; Cancel has the focus, Ctrl Enter removes. "Open Outbox"
    // closes the dialog with no change.
    Dialog {
        id: removeDialog
        property int unsent: 0
        // Drafts only on this computer: none until drafts are saved.
        property int localDrafts: 0
        readonly property string name: root.removing ? root.removing.name : ""
        title: qsTr("Remove %1?").arg(name)
        body: qsTr("Hyperbox deletes %1’s mail from this computer and its sign-in details from the keyring. Mail on the server stays.").arg(name)
        details: [
            ...(unsent === 1 ? [qsTr("1 unsent message in the Outbox will be deleted.")]
                : unsent > 1 ? [qsTr("%1 unsent messages in the Outbox will be deleted.").arg(unsent)] : []),
            ...(localDrafts === 1 ? [qsTr("One draft that is only on this computer will be deleted.")]
                : localDrafts > 1 ? [qsTr("%1 drafts that are only on this computer will be deleted.").arg(localDrafts)] : [])
        ]
        extraText: unsent > 0 ? qsTr("Open Outbox") : ""
        confirmText: qsTr("Remove account")
        danger: true
        closeOnConfirm: false
        busyText: qsTr("Removing…")
        onAccepted: {
            busy = true
            MailService.removeAccount(root.removing.id)
        }
        onRejected: root.removing = null
        onExtraClicked: {
            root.removing = null
            root.openOutbox()
        }
    }
}
