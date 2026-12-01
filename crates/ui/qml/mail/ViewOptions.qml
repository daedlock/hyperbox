import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The list's view options (Hyperbox UI ViewOptions README): how the mail list
// looks (Density and Previews, for all mailboxes, the Settings values) and what it shows (Group
// by and Show only, for this mailbox). Each change applies at once; there is no Apply.
//     ViewOptions {
//         anchor: listPane.viewButton
//         value: ({ density: "compact", previews: true, group: "none", only: [] })
//         scopeName: qsTr("Unified Inbox")
//         onGroupChanged: v => …
//     }
Popover {
    id: root

    // { density: compact | comfortable, previews, group: none | date | sender | account, only: [unread, starred, files, people] }
    property var value: ({ density: "compact", previews: true, group: "none", only: [] })
    // The mailbox the second section belongs to ("Unified Inbox", "Inbox · Gmail").
    property string scopeName
    // A list of one account: Group by has no Account.
    property bool oneAccount: false
    // Sent, Drafts and Outbox rows show recipients: "Sender" reads "Recipient".
    property bool recipients: false
    // This mailbox's view is not its default (Group by none, no filter).
    property bool modified: false

    signal densityChanged(string value)
    signal previewsChanged(bool on)
    signal groupChanged(string value)
    signal filterToggled(string name, bool on)
    signal viewReset()

    label: qsTr("View options")
    alignRight: true
    cardWidth: 300
    // .hb-viewopt .hb-popover__body: padding 6px 0 0, no gap.
    bodyPadding: [6, 0, 0, 0]
    bodySpacing: 0
    // Enter runs the focused control (the card presses a focused button); it never closes.
    submit: () => {}
    // Opened with the keyboard (Shift V): Density shows its focus ring at once.
    property bool keyboard: false
    onOpened: if (keyboard) Qt.callLater(() => {
        // The popover gave it focus without a ring: focus again, as Tab does.
        const first = contentItem.nextItemInFocusChain(true)
        contentItem.forceActiveFocus()
        first.forceActiveFocus(Qt.TabFocusReason)
    })

    readonly property var only: value.only ?? []
    readonly property var groupOptions: [
        { value: "none", label: qsTr("None") },
        { value: "date", label: qsTr("Date") },
        { value: "sender", label: recipients ? qsTr("Recipient") : qsTr("Sender") }
    ].concat(oneAccount ? [] : [{ value: "account", label: qsTr("Account") }])

    component Head: Label {
        // .hb-viewopt__head: padding 2px 0 6px.
        Layout.topMargin: 2
        Layout.bottomMargin: 6
        Layout.fillWidth: true
        style: Theme.text.labelSm
        color: Theme.fgSubtle
        elide: Text.ElideRight
    }
    component OptionLabel: Label {
        style: Theme.text.row
        color: Theme.fg
    }
    // .hb-togglechip: 28 px, an outline at rest, a fill and a stronger outline when on.
    component ToggleChip: T.Button {
        id: chip
        required property string name
        property string iconName
        readonly property bool on: root.only.includes(name)
        implicitWidth: Math.round(implicitContentWidth + leftPadding + rightPadding)
        implicitHeight: 28
        leftPadding: 10
        rightPadding: 10
        hoverEnabled: true
        Accessible.role: Accessible.Button
        Accessible.checkable: true
        Accessible.checked: on
        Accessible.name: text
        onClicked: root.filterToggled(name, !on)
        contentItem: RowLayout {
            spacing: 6
            Icon {
                name: chip.iconName
                size: 13
                color: chip.on || chip.hovered ? Theme.fg : Theme.fgMuted
            }
            Label {
                style: Theme.text.labelSm
                color: chip.on || chip.hovered ? Theme.fg : Theme.fgMuted
                text: chip.text
            }
        }
        background: Rectangle {
            radius: Theme.radiusMd
            color: chip.on ? Theme.surfaceRaisedSelected : chip.hovered ? Theme.surfaceRaisedHover : "transparent"
            border.width: 1
            border.color: chip.on ? Theme.fgSubtle : Theme.lineStrong
            StateFade on color { instant: () => chip.hovered || chip.down }
            FocusRing {
                visible: chip.visualFocus
                radius: parent.radius
            }
        }
    }

    // All mailboxes: the Appearance settings.
    ColumnLayout {
        Layout.fillWidth: true
        Layout.leftMargin: 14
        Layout.rightMargin: 14
        Layout.topMargin: 8
        Layout.bottomMargin: 10
        spacing: 2
        Head { text: qsTr("All mailboxes") }
        RowLayout {
            Layout.fillWidth: true
            Layout.minimumHeight: 36
            spacing: 12
            OptionLabel { Layout.fillWidth: true; text: qsTr("Density") }
            Segmented {
                id: density
                objectName: "viewDensity"
                label: qsTr("Density")
                options: [
                    { value: "compact", label: qsTr("Compact") },
                    { value: "comfortable", label: qsTr("Comfortable") }
                ]
                value: root.value.density
                onActivated: v => root.densityChanged(v)
            }
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.minimumHeight: 36
            spacing: 12
            OptionLabel { Layout.fillWidth: true; text: qsTr("Previews") }
            Switch {
                objectName: "viewPreviews"
                text: qsTr("Show previews")
                hideLabel: true
                checked: root.value.previews !== false
                onToggled: root.previewsChanged(checked)
            }
        }
    }
    Separator {}
    // This mailbox: remembered for it alone.
    ColumnLayout {
        Layout.fillWidth: true
        Layout.leftMargin: 14
        Layout.rightMargin: 14
        Layout.topMargin: 8
        Layout.bottomMargin: 10
        spacing: 2
        Head { text: root.scopeName }
        RowLayout {
            Layout.fillWidth: true
            Layout.minimumHeight: 36
            spacing: 12
            OptionLabel { Layout.fillWidth: true; text: qsTr("Group by") }
            Select {
                objectName: "viewGroup"
                variant: "inline"
                label: qsTr("Group by")
                listWidth: 160
                options: root.groupOptions
                value: root.value.group
                onActivated: v => root.groupChanged(v)
            }
        }
        // .hb-viewopt__only: padding 8px 0 2px, gap 8px.
        ColumnLayout {
            Layout.fillWidth: true
            Layout.topMargin: 8
            Layout.bottomMargin: 2
            spacing: 8
            Accessible.role: Accessible.Grouping
            Accessible.name: qsTr("Show only")
            OptionLabel { text: qsTr("Show only") }
            Flow {
                Layout.fillWidth: true
                spacing: 6
                ToggleChip { objectName: "onlyUnread"; name: "unread"; iconName: "mark-unread"; text: qsTr("Unread") }
                ToggleChip { objectName: "onlyStarred"; name: "starred"; iconName: "star"; text: qsTr("Starred") }
                ToggleChip { objectName: "onlyFiles"; name: "files"; iconName: "paperclip"; text: qsTr("Files") }
                ToggleChip { objectName: "onlyPeople"; name: "people"; iconName: "people"; text: qsTr("People") }
            }
        }
    }
    Separator {}
    // .hb-viewopt__foot: padding 8px 8px 8px 14px.
    RowLayout {
        Layout.fillWidth: true
        Layout.leftMargin: 14
        Layout.rightMargin: 8
        Layout.topMargin: 8
        Layout.bottomMargin: 8
        spacing: 8
        Label {
            Layout.fillWidth: true
            style: Theme.text.caption
            color: Theme.fgSubtle
            elide: Text.ElideRight
            text: root.modified ? qsTr("Changed for %1").arg(root.scopeName) : qsTr("Default view")
        }
        Button {
            objectName: "viewReset"
            variant: "ghost"
            size: "sm"
            onCard: true
            enabled: root.modified
            tooltip: root.modified ? "" : qsTr("This is the default view")
            text: qsTr("Reset")
            onClicked: root.viewReset()
        }
    }
}
