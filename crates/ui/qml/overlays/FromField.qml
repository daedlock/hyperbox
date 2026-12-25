import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The From line of a composition: the address it is from, and the list to choose another one, with
// each account's aliases under it. A real address has a small button that hides it behind an alias,
// shown while the pointer is on the line or the keyboard is on the button:
//     FromField { senders: …; address: …; offer: …; onChosen: a => …; onAliasAsked: what => … }
// `senders`: [{ account, accountName, name, address, tone, own, hosted }], an alias with
// `hosted` { id, note, enabled, used, pending }. `offer`: null where aliases are not possible, or
//     { step,       // the setup: "", check, slow, lost, offline, problem, yours, ready
//       busy,       // Hyperbox makes an alias for this composition
//       setupOpen }
// `aliasAsked(what)`: near (the person can press the button next), hide, retry or real (back to the
// real address).
ColumnLayout {
    id: root

    property var senders: []
    property string address
    property var offer: null
    property int labelWidth: 64
    property int leftPadding: 16
    property int rightPadding: 16
    readonly property alias select: select
    readonly property alias hideButton: hide
    readonly property alias arrives: arrives
    readonly property alias notice: notice

    signal chosen(string address)
    signal aliasAsked(string what)

    readonly property var current: senders.find(s => s.address === address) ?? null
    readonly property bool pending: current?.hosted?.pending ?? false
    readonly property string step: offer?.step ?? ""
    readonly property bool busy: offer?.busy ?? false
    // The setup stopped, or cannot go on: the line under From says so, and gives the ways out.
    readonly property bool stopped: pending && !offer?.setupOpen && ["lost", "offline", "problem"].includes(step)
    // The account's own address, where the mail of an alias arrives.
    readonly property var real: current?.hosted ? senders.find(s => s.account === current.account && s.own) ?? null : null
    readonly property bool manyAccounts: senders.filter(s => s.own).length > 1

    // The From key: the list, or the button where there is nothing to choose.
    function open() {
        if (!select.fixed) select.openList()
        else if (hide.visible) hide.forceActiveFocus(Qt.ShortcutFocusReason)
    }

    // What the list draws, as text: the accounts come again with each sync, and the rows must not
    // be made again for that.
    readonly property string drawn: JSON.stringify(root.senders.map(s => ({
        account: s.account, name: s.own && s.accountName ? s.accountName : s.name, address: s.address, tone: s.tone,
        hosted: s.hosted ? { note: s.hosted.note, enabled: s.hosted.enabled } : null
    })))
    readonly property var options: {
        const senders = JSON.parse(root.drawn).filter(s => !s.hosted || s.hosted.enabled || s.address === root.address)
        const grouped = senders.some(s => s.hosted)
        const rows = []
        for (const account of new Set(senders.map(s => s.account))) {
            const mine = senders.filter(s => s.account === account)
            if (grouped && rows.length) rows.push({ separator: true })
            for (const s of mine.filter(s => !s.hosted)) {
                const named = s.name && s.name !== s.address
                rows.push({ value: s.address, label: named ? s.name : s.address, hint: named ? s.address : "", shown: s.address, account: s.tone })
            }
            for (const s of mine.filter(s => s.hosted)) {
                rows.push({
                    value: s.address, label: s.hosted.note || s.address, hint: s.hosted.note ? s.address : "", shown: s.address, nested: true,
                    icon: s.hosted.enabled ? "alias" : "alias-off", disabled: !s.hosted.enabled, reason: qsTr("This alias is off")
                })
            }
        }
        return rows
    }

    spacing: 0

    ComposeField {
        id: line
        Layout.fillWidth: true
        label: qsTr("From")
        labelFor: select.trigger
        labelWidth: root.labelWidth
        leftPadding: root.leftPadding
        rightPadding: root.rightPadding

        RowLayout {
            id: value
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            spacing: 2

            HoverHandler { id: pointer; parent: line }
            // .hb-from: the inline Select (28px, its fill 8 px to the left of the text).
            Select {
                id: select
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.preferredWidth: trigger.implicitWidth
                Layout.maximumWidth: trigger.implicitWidth
                constrainInlineWidth: true
                enabled: root.senders.length > 0
                fixed: root.options.length === 1
                placeholder: qsTr("Choose an account")
                variant: "inline"
                label: qsTr("From")
                // Room for a name and its address.
                listWidth: root.options.some(o => o.nested) ? 460 : 360
                options: root.options
                value: root.address
                onActivated: v => { if (v !== root.address) root.chosen(v) }
            }
            IconButton {
                id: hide
                readonly property bool shown: pointer.hovered || visualFocus || root.busy
                visible: root.offer !== null && root.current !== null && !root.current.hosted
                opacity: shown ? 1 : 0
                size: "sm"
                onCard: true
                icon.name: root.busy ? "" : "alias"
                text: qsTr("Hide my address")
                tooltipAbove: true
                // A click keeps the keyboard in the text.
                focusPolicy: Qt.TabFocus
                onShownChanged: if (shown && visible) root.aliasAsked("near")
                onClicked: {
                    if (root.busy) return
                    // The button goes away with the real address.
                    if (activeFocus) select.trigger.forceActiveFocus(Qt.TabFocusReason)
                    root.aliasAsked("hide")
                }
                Spinner { anchors.centerIn: parent; size: 14; decorative: true; visible: root.busy }
            }
            Item { Layout.fillWidth: true }
            RowLayout {
                visible: root.pending && !root.stopped
                spacing: 6
                Spinner { size: 12; decorative: true; visible: root.pending && !root.stopped }
                Label {
                    style: Theme.text.caption
                    color: Theme.fgSubtle
                    text: qsTr("Making your alias")
                    Accessible.role: Accessible.StatusBar
                    Accessible.name: text
                }
            }
            // Which account gets the answers, where there is more than one and room for it.
            RowLayout {
                id: arrives
                visible: root.manyAccounts && root.real !== null && !root.pending && value.width >= Theme.px(430)
                Layout.leftMargin: 14
                spacing: 6
                Label {
                    style: Theme.text.caption
                    color: Theme.fgSubtle
                    text: qsTr("Mail arrives at")
                }
                AccountMark { tone: root.real?.tone ?? 1 }
                Label {
                    style: Theme.text.caption
                    color: Theme.fgSubtle
                    text: root.real?.address ?? ""
                }
            }
        }
    }

    Banner {
        id: notice
        objectName: "aliasNotice"
        visible: root.stopped
        Layout.fillWidth: true
        Layout.leftMargin: 8
        Layout.rightMargin: 8
        Layout.topMargin: 8
        tone: "warning"
        icon: root.step === "offline" ? "wifi-off" : "alert"
        text: root.step === "offline" ? qsTr("You are offline. Hyperbox makes the alias when you are online.")
            : root.step === "lost" ? qsTr("The code did not arrive, so the alias is not ready.")
            : qsTr("Hyperbox could not make the alias.")
        action: root.step === "offline" ? qsTr("Use my real address") : qsTr("Try again")
        secondaryAction: root.step === "offline" ? "" : qsTr("Use my real address")
        onActionClicked: root.aliasAsked(root.step === "offline" ? "real" : "retry")
        onSecondaryActionClicked: root.aliasAsked("real")
    }
}
