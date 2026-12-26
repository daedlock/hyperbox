import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// The account page's Aliases group (docs/adr/0031): the second addresses that hide the account's
// own. "Make an alias" makes one and copies it; the first one opens the setup (AliasSetup). Each
// row copies its alias and turns it off; its menu has the note, the name (before anybody used it)
// and Delete:
//     AccountAliases { account: …; onToasted: (message, undo) => …; onFailed: message => … }
// Each change runs at once at the alias service, and the account's `addresses` follow.
SettingGroup {
    id: root

    required property var account

    // A change is done: `undo` takes it back, or is null.
    signal toasted(string message, var undo)
    signal failed(string message)
    // A new alias has its row: the page keeps it clear of the toast.
    signal added(Item row)

    readonly property var aliases: (account?.addresses ?? []).filter(a => a.hosted)
    readonly property var view: calls.view(account?.id ?? -1)
    readonly property bool offline: calls.offline && aliases.length > 0
    // The new alias, which asks for a note.
    property string noting: ""
    // The alias whose name changes, and how that goes.
    property string naming: ""
    property bool saving: false
    property string nameError: ""
    property bool renamed: false
    property bool making: false
    // The alias that comes in now.
    property string fresh: ""

    // For the tests and captures.
    readonly property alias setup: setupLoader
    readonly property alias rows: rows
    readonly property alias makeRow: makeRow
    readonly property alias firstButton: firstButton
    readonly property alias menu: menuLoader.item
    readonly property alias deleteDialog: deleteLoader.item

    title: qsTr("Aliases")
    subtitle: qsTr("Second addresses that hide %1.").arg(account?.address ?? "")

    AliasCalls { id: calls }
    // Another computer can have changed them, and the next name is ready before the click.
    function refresh() {
        if (!visible || (account?.id ?? -1) < 0) return
        calls.run("suggest", { account: account.id })
        calls.run("refresh", { account: account.id })
        if (!view.ready) setupLoader.wanted = true
    }
    readonly property int accountId: account?.id ?? -1
    onAccountIdChanged: {
        noting = naming = fresh = ""
        refresh()
    }
    onVisibleChanged: refresh()
    Timer {
        interval: 15000
        repeat: true
        running: root.visible && root.offline
        onTriggered: root.refresh()
    }

    TextEdit { id: clipboard; visible: false }
    function copy(address) {
        clipboard.text = address
        clipboard.selectAll()
        clipboard.copy()
        clipboard.clear()
    }
    function nameOf(address) { return address.split("@")[0] }
    function fail(error) {
        failed(error === "offline" ? qsTr("You are offline. Try again later")
            : error === "full" ? qsTr("You have as many aliases as an inbox can have")
            : error === "many" ? qsTr("You made many aliases today. Make more tomorrow")
            : qsTr("Hyperbox could not change your aliases. Try again"))
    }

    function make() {
        if (making) return
        // The first one, or one that Hyperbox still makes: the setup.
        if (!view.ready) return setUp()
        making = true
        const id = account.id
        calls.run("make", { account: id, name: view.next?.name ?? "" }, (error, alias) => {
            making = false
            if (error !== "") return fail(error)
            copy(alias.address)
            fresh = noting = alias.address
            toasted(qsTr("Made and copied %1").arg(nameOf(alias.address)), () => {
                noting = ""
                calls.run("remove", { account: id, id: alias.id }, e => { if (e !== "") fail(e) })
            })
        })
    }
    function focusMake() { (aliases.length ? makeRow : firstButton).forceActiveFocus(Qt.TabFocusReason) }
    function setUp() {
        setupLoader.asynchronous = false
        setupLoader.wanted = true
        setupLoader.item.start({ account: account, origin: "settings", resume: aliases.some(a => a.hosted.pending) })
    }
    function turn(alias, on) {
        const id = account.id
        const name = nameOf(alias.address)
        const change = to => calls.run("switch", { account: id, id: alias.aliasId, on: to }, error => {
            if (error !== "") return fail(error)
            toasted((to ? qsTr("Mail to %1 reaches you again") : qsTr("Mail to %1 no longer reaches you")).arg(name), to === on ? () => change(!to) : null)
        })
        change(on)
    }
    function openMenu(button, alias) {
        menuLoader.active = true
        menuLoader.item.alias = alias
        menuLoader.item.popup(button, button.width - menuLoader.item.width, button.height + 4)
    }
    // One that nobody knows goes at once; one that somebody can write to asks first.
    function askRemove(alias) {
        if (!alias.used) return remove(alias)
        deleteLoader.active = true
        deleteLoader.item.alias = alias
        deleteLoader.item.open()
    }
    function remove(alias) {
        const id = account.id
        // The row goes, and the focus with it.
        makeRow.forceActiveFocus(Qt.OtherFocusReason)
        calls.run("remove", { account: id, id: alias.aliasId }, error => {
            if (error !== "") return fail(error)
            toasted(qsTr("Deleted %1").arg(nameOf(alias.address)),
                () => calls.run("restore", { account: id, id: alias.aliasId }, e => { if (e !== "") fail(e) }))
        })
    }
    function saveNote(alias, note) {
        if (noting !== alias.address) return
        noting = ""
        if (note.trim() !== alias.note) calls.run("note", { account: account.id, id: alias.aliasId, note: note.trim() }, e => { if (e !== "") fail(e) })
    }
    function rename(alias, name) {
        if (name === nameOf(alias.address)) return naming = ""
        saving = true
        nameError = ""
        calls.run("rename", { account: account.id, id: alias.aliasId, name: name }, (error, made) => {
            saving = false
            nameError = error
            if (error !== "") return
            naming = ""
            copy(made.address)
            toasted(qsTr("Saved and copied %1").arg(nameOf(made.address)), null)
        })
    }
    function edit(address) {
        noting = ""
        nameError = ""
        renamed = false
        naming = address
        calls.run("suggest", { account: account.id })
    }

    KeyedListModel {
        id: list
        entries: root.aliases.map(a => ({
            entryKey: a.hosted.pending ? "pending" : String(a.hosted.id), aliasId: a.hosted.id, address: a.address, note: a.hosted.note,
            on: a.hosted.enabled, used: a.hosted.used, lastUsed: a.hosted.lastUsed, pending: a.hosted.pending
        }))
    }

    SettingCard {
        SettingRow {
            visible: root.offline
            leadingSize: 32
            leading: Icon { anchors.centerIn: parent; name: "wifi-off"; size: 16; color: Theme.warning }
            title: qsTr("You are offline")
            description: qsTr("Your aliases still work. You can change them when you are online.")
        }
        SettingRow {
            visible: root.aliases.length === 0
            leading: Icon { anchors.centerIn: parent; name: "alias"; size: 18; color: Theme.fgMuted }
            title: qsTr("No aliases yet")
            description: qsTr("Give a shop its own address. Too much mail? Turn it off.")
            Button {
                id: firstButton
                icon.name: "plus"
                text: qsTr("Make an alias")
                loading: root.making
                onClicked: root.make()
            }
        }
        SettingAddRow {
            id: makeRow
            visible: root.aliases.length > 0
            enabled: !root.offline
            text: qsTr("Make an alias")
            onClicked: root.make()
        }
        Repeater {
            id: rows
            model: list
            delegate: Item {
                id: entry
                required property var model
                readonly property var alias: ({ aliasId: model.aliasId, address: model.address, note: model.note, used: model.used, on: model.on })
                readonly property bool noted: root.noting === model.address
                readonly property bool named: root.naming === model.address
                readonly property alias row: row
                readonly property alias noteField: noteField
                readonly property alias copyButton: copyButton
                readonly property alias moreButton: moreButton
                readonly property alias onSwitch: onSwitch
                readonly property alias editor: editorLoader
                Layout.fillWidth: true
                implicitHeight: named ? editorLoader.implicitHeight + 24 : row.implicitHeight
                transform: rise.shift
                EnterRise { id: rise; target: entry }
                Component.onCompleted: {
                    if (root.fresh !== model.address) return
                    root.fresh = ""
                    rise.start()
                    Qt.callLater(root.added, entry)
                }

                SettingRow {
                    id: row
                    visible: !entry.named
                    anchors { left: parent.left; right: parent.right }
                    divider: true
                    paused: !entry.model.on
                    leading: Icon {
                        anchors.centerIn: parent
                        name: entry.model.on ? "alias" : "alias-off"
                        size: 18
                        color: entry.model.on ? Theme.fgMuted : Theme.fgSubtle
                    }
                    title: entry.model.address
                    description: entry.model.note ? qsTr("For %1").arg(entry.model.note) : ""

                    TextField {
                        id: noteField
                        visible: entry.noted
                        Layout.preferredWidth: Theme.px(240)
                        label: qsTr("Note for %1").arg(root.nameOf(entry.model.address))
                        hideLabel: true
                        placeholderText: qsTr("Add a note, for example a shop")
                        onVisibleChanged: if (visible) {
                            text = entry.model.note
                            Qt.callLater(() => noteField.input.forceActiveFocus(Qt.OtherFocusReason))
                        }
                        Component.onCompleted: if (visible) Qt.callLater(() => noteField.input.forceActiveFocus(Qt.OtherFocusReason))
                        Keys.onShortcutOverride: event => event.accepted = event.key === Qt.Key_Escape
                        Keys.onEscapePressed: root.saveNote(entry.alias, text)
                        Connections {
                            target: noteField.input
                            function onAccepted() { root.saveNote(entry.alias, noteField.text) }
                            function onActiveFocusChanged() { if (!noteField.input.activeFocus) root.saveNote(entry.alias, noteField.text) }
                        }
                    }
                    Spinner {
                        visible: entry.model.pending && !["lost", "offline", "problem"].includes(root.view.step)
                        size: 14
                        decorative: true
                    }
                    Label {
                        visible: !entry.noted
                        style: Theme.text.caption
                        color: Theme.fgSubtle
                        text: entry.model.pending ? (root.view.step === "lost" ? qsTr("The code did not arrive")
                                : root.view.step === "offline" ? qsTr("Waits until you are online")
                                : root.view.step === "problem" ? qsTr("Not made yet") : qsTr("Checking your inbox"))
                            : !entry.model.on ? qsTr("Off, mail does not reach you")
                            : entry.model.lastUsed > 0 ? qsTr("Used %1").arg(Format.displayTime(entry.model.lastUsed))
                            : entry.model.used ? "" : qsTr("Not used yet")
                    }
                    Button {
                        visible: entry.model.pending
                        text: ["lost", "problem"].includes(root.view.step) ? qsTr("Try again") : qsTr("Show")
                        onClicked: ["lost", "problem"].includes(root.view.step) ? calls.run("retry", { account: root.account.id }) : root.setUp()
                    }
                    // Its buttons as one group, 4 px apart.
                    RowLayout {
                        visible: !entry.model.pending
                        spacing: 4
                        IconButton {
                            id: copyButton
                            onCard: true
                            icon.name: "copy"
                            text: qsTr("Copy the address")
                            onClicked: {
                                root.copy(entry.model.address)
                                root.toasted(qsTr("Copied %1").arg(entry.model.address), null)
                            }
                        }
                        IconButton {
                            id: moreButton
                            onCard: true
                            icon.name: "more"
                            text: qsTr("More for %1").arg(root.nameOf(entry.model.address))
                            active: (menuLoader.item?.visible ?? false) && menuLoader.item.alias?.address === entry.model.address
                            onClicked: root.openMenu(moreButton, entry.alias)
                        }
                    }
                    Switch {
                        id: onSwitch
                        visible: !entry.model.pending
                        enabled: !root.offline
                        text: qsTr("Get mail from %1").arg(root.nameOf(entry.model.address))
                        hideLabel: true
                        checked: entry.model.on
                        // The switch answers at once; a change that fails puts it back.
                        onToggled: root.turn(entry.alias, checked)
                        Connections {
                            target: root
                            function onFailed() { onSwitch.checked = entry.model.on }
                        }
                        Connections {
                            target: entry
                            function onModelChanged() { onSwitch.checked = entry.model.on }
                        }
                    }
                }
                Rectangle {
                    visible: entry.named
                    anchors { top: parent.top; left: parent.left; right: parent.right; leftMargin: 16; rightMargin: 16 }
                    height: 1
                    color: Theme.lineStrong
                }
                Loader {
                    id: editorLoader
                    active: entry.named
                    visible: active
                    anchors { left: parent.left; right: parent.right; top: parent.top; leftMargin: 60; rightMargin: 16; topMargin: 12 }
                    sourceComponent: AliasNameEditor {
                        name: root.renamed ? root.view.next?.name ?? "" : root.nameOf(entry.model.address)
                        domain: entry.model.address.split("@")[1]
                        confirmText: qsTr("Save")
                        busy: root.saving
                        error: root.nameError
                        onConfirmed: name => root.rename(entry.alias, name)
                        onAnotherAsked: calls.run("suggest", { account: root.account.id, another: true }, error => {
                            root.nameError = error
                            if (error === "") root.renamed = true
                        })
                        onEdited: root.nameError = ""
                        onDismissed: root.naming = ""
                    }
                }
                Icon {
                    visible: entry.named
                    anchors { left: parent.left; leftMargin: 23; top: parent.top; topMargin: 19 }
                    name: "alias"
                    size: 18
                    color: Theme.fgMuted
                }
            }
        }
    }

    // Made while they show: a popup makes its content when it is made.
    Loader {
        id: menuLoader
        active: false
        sourceComponent: Menu {
            property var alias: null
            MenuItem {
                visible: !(alias?.used ?? true)
                height: visible ? implicitHeight : 0
                enabled: !root.offline
                icon.name: "pencil"
                text: qsTr("Change the name")
                onTriggered: root.edit(alias.address)
            }
            MenuItem {
                enabled: !root.offline
                icon.name: "notebook"
                text: alias?.note ? qsTr("Change the note") : qsTr("Add a note")
                onTriggered: { root.naming = ""; root.noting = alias.address }
            }
            MenuSeparator {}
            MenuItem {
                enabled: !root.offline
                icon.name: "trash"
                danger: true
                text: qsTr("Delete")
                onTriggered: root.askRemove(alias)
            }
        }
    }
    Loader {
        id: deleteLoader
        active: false
        sourceComponent: Dialog {
            property var alias: null
            title: qsTr("Delete %1?").arg(root.nameOf(alias?.address ?? ""))
            body: qsTr("Mail to this address will no longer reach you, and you cannot make the same address again.")
            details: [qsTr("Replies to its old mail will come from %1.").arg(root.account?.address ?? "")]
            confirmText: qsTr("Delete")
            danger: true
            extraText: alias?.on ? qsTr("Turn off instead") : ""
            onExtraClicked: root.turn(alias, false)
            onAccepted: root.remove(alias)
        }
    }
    Loader {
        id: setupLoader
        // Made between the frames once the page shows an account with no alias, so the first click
        // does not wait for it.
        property bool wanted: false
        active: wanted
        asynchronous: true
        sourceComponent: AliasSetup {
            // The alias is ready while the person looks: it is theirs to paste.
            onPageChanged: if (page === "ready" && visible) root.copy(view.address)
            onDone: address => root.noting = address
        }
    }
}
