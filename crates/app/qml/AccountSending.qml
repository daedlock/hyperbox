import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The account page's sending groups: "Sending" (the name people see, the other addresses the
// account sends from, Gmail's list for a Google account) and "Signatures" (one per address, with
// where it goes). The owner saves each change:
//     AccountSending {
//         account: …   // accountsJson: its `addresses` [{ address, name, own, signature }]
//         onSenderNameSaved: name => …; onIdentitySaved: (address, name) => …
//         onIdentityRemoved: address => …; onSignatureSaved: (address, signature) => …
//         onImportClicked: …
//     }
// Your name: Enter or leaving the field saves (empty: no name); Esc puts the saved one back. A
// signature saves 750 ms after the last edit, when the editor loses the focus, and on each switch.
ColumnLayout {
    id: root

    required property var account
    // "Google", "Fastmail", "IMAP": who must allow an alias.
    property string providerName
    // Gmail's list is read (the Import button's loading state).
    property bool importing: false
    // Clipboard HTML → the editor's HTML (Composer.cleanHtml); none: a paste is plain text.
    property var cleanHtml: null

    readonly property var addresses: account.addresses ?? []
    readonly property var own: addresses.find(a => a.own) ?? { address: account.address, name: "", own: true, signature: null }
    readonly property var aliases: addresses.filter(a => !a.own)
    readonly property bool google: account.signIn === "google"

    // The address whose signature shows.
    property string chosen: own.address
    readonly property var current: addresses.find(a => a.address.toLowerCase() === chosen.toLowerCase()) ?? own
    property bool forNew: true
    property bool forReplies: true
    property bool aboveQuote: true

    // For the tests and captures.
    readonly property alias nameField: nameField
    readonly property alias addressDialog: addressDialog
    readonly property alias addRow: addRow
    readonly property alias aliasRows: aliasRows
    readonly property alias signatureEditor: signatureEditor
    readonly property alias addressSelect: addressSelect
    readonly property alias newSwitch: newSwitch
    readonly property alias repliesSwitch: repliesSwitch
    readonly property alias aboveSwitch: aboveSwitch
    readonly property alias importButton: importButton
    readonly property alias designButton: designButton

    signal senderNameSaved(string name)
    signal identitySaved(string address, string name)
    signal identityRemoved(string address)
    signal signatureSaved(string address, var signature)
    // Opens the signature window for `address` (logo, colour, links, AI), starting from `name`.
    signal signatureWindowRequested(string address, string name)
    signal importClicked()

    Layout.fillWidth: true
    spacing: 48

    function commitName() {
        const name = nameField.text.trim()
        if (name !== (own.name ?? "")) senderNameSaved(name)
    }
    function restoreName() { nameField.text = own.name ?? "" }

    // The editor shows the chosen address's signature: again when another address (or account)
    // is chosen, never while the person types in it.
    readonly property string loadedKey: account.id + ":" + current.address
    onLoadedKeyChanged: loadSignature()
    // An agent changed the shown signature: show it, unless the person is typing in it.
    readonly property string savedSignature: JSON.stringify(current.signature ?? null)
    onSavedSignatureChanged: if (!signatureEditor.activeFocus && !saveTimer.running) loadSignature()
    Component.onCompleted: loadSignature()
    function loadSignature() {
        saveTimer.stop()
        const sig = current.signature
        forNew = sig?.forNew ?? true
        forReplies = sig?.forReplies ?? true
        aboveQuote = sig?.aboveQuote ?? true
        signatureEditor.load(sig?.html ?? "", "")
    }
    function saveSignature() {
        saveTimer.stop()
        const html = signatureEditor.length > 0 ? signatureEditor.content().html : ""
        const saved = current.signature
        if ((saved?.html ?? "") === html && (saved === null || (saved.forNew === forNew
                && saved.forReplies === forReplies && saved.aboveQuote === aboveQuote)))
            return
        if (html === "" && !saved) return
        signatureSaved(current.address, { html, forNew, forReplies, aboveQuote })
    }
    Timer { id: saveTimer; interval: 750; onTriggered: root.saveSignature() }

    SettingGroup {
        title: qsTr("Sending")
        subtitle: qsTr("Other addresses work only when %1 lets this account send from them.").arg(root.account.provider === "generic" || !root.providerName ? qsTr("your mail provider") : root.providerName)
        SettingCard {
            SettingRow {
                title: qsTr("Your name")
                description: qsTr("Shown to the people you write to.")
                TextField {
                    id: nameField
                    Layout.preferredWidth: 240
                    label: qsTr("Your name")
                    hideLabel: true
                    placeholderText: qsTr("Not set")
                    text: root.own.name ?? ""
                    Keys.onShortcutOverride: event => event.accepted = event.key === Qt.Key_Escape
                        && nameField.text !== (root.own.name ?? "")
                    Keys.onEscapePressed: root.restoreName()
                    Connections {
                        target: nameField.input
                        function onAccepted() { root.commitName() }
                        function onActiveFocusChanged() { if (!nameField.input.activeFocus) root.commitName() }
                    }
                }
            }
            SettingRow {
                title: root.own.address
                description: qsTr("The account’s address")
            }
            Repeater {
                id: aliasRows
                model: root.aliases
                delegate: SettingRow {
                    required property var modelData
                    title: modelData.address
                    description: modelData.name || qsTr("No name")
                    IconButton {
                        objectName: "editAlias"
                        onCard: true
                        icon.name: "pencil"
                        text: qsTr("Edit name")
                        onClicked: addressDialog.edit(modelData)
                    }
                    IconButton {
                        objectName: "removeAlias"
                        onCard: true
                        icon.name: "trash"
                        text: qsTr("Remove address")
                        onClicked: root.identityRemoved(modelData.address)
                    }
                }
            }
            SettingRow {
                visible: root.google
                title: qsTr("Addresses in Gmail")
                description: qsTr("Hyperbox reads your name, addresses and signatures from Gmail. What you set here stays.")
                Button {
                    id: importButton
                    icon.name: "download"
                    text: qsTr("Import from Gmail")
                    loading: root.importing
                    loadingLabel: qsTr("Importing…")
                    onClicked: root.importClicked()
                }
            }
            SettingAddRow {
                id: addRow
                text: qsTr("Add an address")
                onClicked: addressDialog.edit(null)
            }
        }
    }

    SettingGroup {
        title: qsTr("Signatures")
        subtitle: qsTr("Hyperbox adds the signature of the address a message is from, and changes it when you change From.")
        SettingCard {
            SettingRow {
                visible: root.addresses.length > 1
                title: qsTr("Address")
                Select {
                    id: addressSelect
                    Layout.preferredWidth: 280
                    label: qsTr("Signature for")
                    hideLabel: true
                    options: root.addresses.map(a => ({ value: a.address, label: a.address, account: root.account.tone }))
                    value: root.current.address
                    onActivated: address => {
                        root.saveSignature()
                        root.chosen = address
                    }
                }
            }
            // The editor: a field box with the composer's formats, its bar under it.
            ColumnLayout {
                Layout.fillWidth: true
                Layout.margins: 16
                spacing: 8
                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: Math.max(96, signatureEditor.implicitHeight)
                    radius: Theme.radiusMd
                    color: "transparent"
                    border.width: 1
                    border.color: signatureEditor.activeFocus ? Theme.accentSolid : Theme.lineStrong
                    TapHandler {
                        enabled: !signatureEditor.activeFocus
                        onTapped: signatureEditor.forceActiveFocus(Qt.MouseFocusReason)
                    }
                    RichTextArea {
                        id: signatureEditor
                        anchors { left: parent.left; right: parent.right; top: parent.top }
                        implicitHeight: contentHeight + topPadding + bottomPadding
                        padding: 12
                        cleanHtml: root.cleanHtml
                        wrapMode: TextEdit.Wrap
                        font.family: Theme.text.body.font.family
                        font.pixelSize: Theme.text.body.font.pixelSize
                        font.weight: Theme.text.body.font.weight
                        color: Theme.fg
                        selectionColor: Theme.accentSoft
                        selectedTextColor: Theme.accentOnSoft
                        renderType: Text.NativeRendering
                        cursorDelegate: ComposeCaret {
                            input: signatureEditor
                            height: 18
                        }
                        Accessible.name: qsTr("Signature for %1").arg(root.current.address)
                        onTextChanged: if (activeFocus) saveTimer.restart()
                        onActiveFocusChanged: if (!activeFocus) root.saveSignature()
                        Label {
                            anchors { left: parent.left; top: parent.top; margins: 12 }
                            visible: signatureEditor.length === 0 && signatureEditor.preeditText === ""
                            style: Theme.text.body
                            color: Theme.fgSubtle
                            text: qsTr("No signature")
                            Accessible.ignored: true
                        }
                    }
                }
                FormatBar {
                    editor: signatureEditor
                    Layout.leftMargin: -4
                }
            }
            SettingRow {
                title: qsTr("Designed signature")
                description: qsTr("A logo, a colour and links, made in its own window.")
                Button {
                    id: designButton
                    objectName: "signatureDesignButton"
                    icon.name: "pencil"
                    text: qsTr("Edit")
                    onClicked: root.signatureWindowRequested(root.current.address, root.current.name || root.own.name || root.account.name || "")
                }
            }
            SettingRow {
                title: qsTr("Use for new messages")
                Switch {
                    id: newSwitch
                    text: qsTr("Use for new messages")
                    hideLabel: true
                    enabled: signatureEditor.length > 0
                    checked: root.forNew
                    onToggled: {
                        root.forNew = checked
                        root.saveSignature()
                    }
                }
            }
            SettingRow {
                title: qsTr("Use for replies and forwards")
                Switch {
                    id: repliesSwitch
                    text: qsTr("Use for replies and forwards")
                    hideLabel: true
                    enabled: signatureEditor.length > 0
                    checked: root.forReplies
                    onToggled: {
                        root.forReplies = checked
                        root.saveSignature()
                    }
                }
            }
            SettingRow {
                title: qsTr("Place above the quoted text")
                description: qsTr("Off: the signature goes after the quoted text of a reply or a forward.")
                Switch {
                    id: aboveSwitch
                    text: qsTr("Place above the quoted text")
                    hideLabel: true
                    enabled: signatureEditor.length > 0 && root.forReplies
                    checked: root.aboveQuote
                    onToggled: {
                        root.aboveQuote = checked
                        root.saveSignature()
                    }
                }
            }
        }
    }

    // Add an address, or edit the name of one (`editing`).
    Dialog {
        id: addressDialog
        property var editing: null
        readonly property alias addressField: addressField
        readonly property alias aliasNameField: aliasNameField
        function edit(alias) {
            editing = alias
            addressField.text = alias?.address ?? ""
            aliasNameField.text = alias?.name ?? ""
            open()
        }
        title: editing ? qsTr("Edit %1").arg(editing.address) : qsTr("Add an address")
        body: editing ? "" : qsTr("Mail from this address goes through %1. Your provider must allow it.").arg(root.account.address)
        confirmText: editing ? qsTr("Save") : qsTr("Add address")
        fields: [
            TextField {
                id: addressField
                visible: !addressDialog.editing
                Layout.fillWidth: true
                label: qsTr("Address")
                placeholderText: "name@example.com"
            },
            TextField {
                id: aliasNameField
                Layout.fillWidth: true
                label: qsTr("Name")
                hint: qsTr("Shown to the people you write to.")
            }
        ]
        onOpened: (editing ? aliasNameField : addressField).input.forceActiveFocus(Qt.OtherFocusReason)
        onAccepted: {
            const address = editing ? editing.address : addressField.text.trim()
            if (address !== "") root.identitySaved(address, aliasNameField.text.trim())
        }
    }
}
