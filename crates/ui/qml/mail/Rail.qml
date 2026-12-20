import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The left rail, the collapsed Sidebar (Hyperbox UI Sidebar, Rail): Expand, Compose,
// the all-account mailboxes, one mark per account, and Settings and More at the bottom.
// Rail { current: "inbox"; unified: 3; onOpened: name => … }
T.Pane {
    id: root

    // inbox | star | send | file | outbox | settings, or "acct-<index>" for an account's mark.
    property string current: "inbox"
    // The Unified Inbox's new mail, in a count box on its icon.
    property int unified: 0
    // { count, failed }: the Outbox item shows while it has mail, its count in danger when one failed.
    property var outbox: ({ count: 0, failed: false })
    // The Sidebar's expand button at the top; off where there is no sidebar to expand.
    property bool expandable: false
    // The More menu at the bottom; off where the screen has no menu to open.
    property bool more: false
    // One mark per account: [{ tone, name, new, health, healthText }].
    property var accounts: []

    property bool showModeSwitch: false
    property bool calendar: false
    property bool contextEnabled: true
    signal mailRequested(int reason)
    signal calendarRequested(int reason)

    function focusSettings(reason = Qt.TabFocusReason) {
        if (workspace.item) workspace.item.focusSettings(reason)
        else legacySettings.forceActiveFocus(reason)
    }
    function focusDestination(reason = Qt.TabFocusReason) { if (workspace.item) workspace.item.focusDestination(reason) }
    // The current mailbox or account mark takes the focus (F6), else Compose.
    function focusCurrent(reason = Qt.TabFocusReason) {
        const item = rows.children.find(c => c instanceof RailItem && c.visible && c.current)
        if (item) item.forceActiveFocus(reason)
        else compose.forceActiveFocus(reason)
    }
    function focusToggle(reason = Qt.TabFocusReason) {
        if (workspace.item) workspace.item.focusToggle(reason)
        else if (expand.visible) expand.forceActiveFocus(reason)
    }
    signal compose()
    signal opened(string name, int reason)
    signal expandClicked(int reason)
    signal accountClicked(int index)
    signal moreClicked(Item button)

    readonly property var mailboxes: [
        { name: "inbox", label: qsTr("Unified Inbox"), kbd: Keymap.hint("mail.goInbox") },
        { name: "star", label: qsTr("Starred"), kbd: Keymap.hint("mail.goStarred") },
        { name: "send", label: qsTr("Sent"), kbd: Keymap.hint("mail.goSent") },
        { name: "file", label: qsTr("Drafts"), kbd: Keymap.hint("mail.goDrafts") }
    ].concat(outbox.count > 0 ? [{ name: "outbox", icon: "clock", label: qsTr("Outbox"), kbd: "" }] : [])

    implicitWidth: Theme.railWidth
    // In a screen's AppFrame: rail-width wide, full height.
    Layout.preferredWidth: Theme.railWidth
    Layout.fillHeight: true
    // .hb-railbar: padding 12px 0, gap 4px, border-right 1px (none on islands).
    topPadding: 12
    bottomPadding: showModeSwitch ? 0 : 12
    leftPadding: 0
    rightPadding: Theme.islands ? 0 : 1
    Accessible.role: Accessible.ToolBar
    Accessible.name: qsTr("Mailboxes")

    background: Rectangle {
        color: Theme.navGround
        Separator {
            visible: !Theme.islands
            vertical: true
            anchors { top: parent.top; bottom: parent.bottom; right: parent.right }
        }
    }

    contentItem: ColumnLayout {
        opacity: Theme.navOpacity
        spacing: 4

        IconButton {
            onNav: true
            id: expand
            visible: root.expandable && !root.showModeSwitch
            Layout.alignment: Qt.AlignHCenter
            icon.name: "sidebar"
            text: qsTr("Expand sidebar")
            kbd: Keymap.hint("workspace.toggleSidebar")
            onClicked: root.expandClicked(visualFocus ? Qt.TabFocusReason : Qt.MouseFocusReason)
        }
        IconButton {
            onNav: true
            id: compose
            Layout.alignment: Qt.AlignHCenter
            enabled: root.contextEnabled
            icon.name: "pencil"
            text: qsTr("Compose")
            kbd: Keymap.hint("mail.compose")
            onClicked: root.compose()
        }
        // Keep the primary action and footer pinned when the account list exceeds the viewport.
        Flickable {
            id: scroll
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.minimumHeight: 0
            // 3 px of the 14 px gap go inside, so the clip keeps the Unified Inbox's count box.
            Layout.topMargin: 11
            contentWidth: width
            contentHeight: rows.implicitHeight + 3
            boundsBehavior: Flickable.StopAtBounds
            clip: true
            ColumnLayout {
                id: rows
                y: 3
                width: scroll.width
                spacing: Theme.space1
                Repeater {
                    model: root.mailboxes
                    delegate: RailItem {
                        required property var modelData
                        enabled: root.contextEnabled
                        Layout.alignment: Qt.AlignHCenter
                        icon.name: modelData.icon ?? modelData.name
                        text: modelData.label
                        kbd: modelData.kbd
                        current: root.current === modelData.name
                        count: modelData.name === "inbox" ? root.unified : modelData.name === "outbox" ? root.outbox.count : 0
                        countDanger: modelData.name === "outbox" && root.outbox.failed
                        onClicked: root.opened(modelData.name, visualFocus ? Qt.TabFocusReason : Qt.MouseFocusReason)
                    }
                }
                // .hb-railbar__sep: 20 × 1 px, 6 px above and below.
                Rectangle {
                    visible: root.accounts.length > 0
                    Layout.alignment: Qt.AlignHCenter
                    Layout.topMargin: 6
                    Layout.bottomMargin: 6
                    implicitWidth: 20
                    implicitHeight: 1
                    color: Theme.islands ? Theme.navSelected : Theme.line
                }
                Repeater {
                    model: root.accounts
                    delegate: RailItem {
                        required property var modelData
                        required property int index
                        Layout.alignment: Qt.AlignHCenter
                        enabled: root.contextEnabled
                        tone: modelData.tone
                        health: modelData.health ?? ""
                        unread: (modelData.new ?? 0) > 0
                        current: root.current === "acct-" + index
                        // "Work · 3 new", or "Work · Sign-in expired": a problem replaces the count. Then "G 2".
                        text: modelData.health ? modelData.name + " · " + modelData.healthText
                            : modelData.new > 0 ? qsTr("%1 · %2 new").arg(modelData.name).arg(modelData.new)
                            : modelData.name
                        kbd: index < 9 ? Keymap.hint("workspace.account" + (index + 1)) : ""
                        onClicked: root.accountClicked(index)
                    }
                }
            }
            WheelScroller { flickable: scroll }
        }
        Loader {
            id: workspace
            active: root.showModeSwitch
            visible: active
            Layout.fillWidth: true
            sourceComponent: WorkspaceFooter {
                calendar: root.calendar
                compact: true
                showToggle: root.expandable
                showMore: root.more
                utilitiesEnabled: root.contextEnabled
                settingsCurrent: root.current === "settings"
                onMailRequested: reason => root.mailRequested(reason)
                onCalendarRequested: reason => root.calendarRequested(reason)
                onMoreRequested: button => root.moreClicked(button)
                onSettingsRequested: reason => root.opened("settings", reason)
                onToggleRequested: reason => root.expandClicked(reason)
            }
        }
        RailItem {
            id: legacySettings
            visible: !root.showModeSwitch
            Layout.alignment: Qt.AlignHCenter
            icon.name: "settings"
            text: qsTr("Settings")
            kbd: Keymap.hint("app.settings")
            current: root.current === "settings"
            onClicked: root.opened("settings", visualFocus ? Qt.TabFocusReason : Qt.MouseFocusReason)
        }
        RailItem {
            id: moreItem
            visible: root.more && !root.showModeSwitch
            Layout.alignment: Qt.AlignHCenter
            icon.name: "more"
            text: qsTr("More")
            onClicked: root.moreClicked(moreItem)
        }
    }
}
