import QtCore
import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// Settings › Compose › Snippets: text the person puts in a message with ";" or Ctrl ; in the
// composer. Each has a name, a formatted text and a subject for a message that has none. The
// text and the subject can hold variables, which the composer fills from the message:
// {first_name}, {name} and {email} of the first To recipient, {my_name} and {date}. A row opens
// its editor; Add a snippet makes one. The list is the settings file's "compose/snippets", which
// the composer reads when a message opens: each change is written at once.
SettingGroup {
    id: root

    property var snippets: []
    // Read once the settings file is set up: before that, Settings reads the default file. Read
    // again when an agent changes the list.
    Component.onCompleted: reload()
    function reload() {
        try { snippets = JSON.parse(String(prefs.value("snippets", "[]"))) }
        catch (e) { snippets = [] }
    }
    // The editor, made on first use: a dialog makes its content when it is made.
    readonly property var editor: editorLoader.item
    function edit(at) {
        editorLoader.active = true
        editorLoader.item.edit(at)
    }
    readonly property alias list: rows

    title: qsTr("Snippets")
    subtitle: qsTr("Type ; or press %1 in a message to add one. Variables such as {first_name} take the values of the message.").arg(KeyLabel.text(Keymap.hint("editor.snippets")))

    function save(list) {
        snippets = list
        prefs.setValue("snippets", JSON.stringify(list))
    }
    function remove(index) { save(snippets.filter((_, i) => i !== index)) }

    Settings {
        id: prefs
        location: AppInfo.settingsFile
        category: "compose"
    }

    SettingCard {
        Repeater {
            id: rows
            model: root.snippets
            delegate: SettingRow {
                required property var modelData
                required property int index
                objectName: "snippetRow"
                title: modelData.name
                description: modelData.subject || String(modelData.text ?? "").split("\n").find(line => line.trim()) || qsTr("No text")
                IconButton {
                    objectName: "editSnippet"
                    onCard: true
                    icon.name: "pencil"
                    text: qsTr("Edit snippet")
                    onClicked: root.edit(index)
                }
                IconButton {
                    objectName: "removeSnippet"
                    onCard: true
                    icon.name: "trash"
                    text: qsTr("Delete snippet")
                    onClicked: root.remove(index)
                }
            }
        }
        SettingAddRow {
            objectName: "addSnippet"
            text: qsTr("Add a snippet")
            onClicked: root.edit(-1)
        }
    }

    // A snippet's name, text and subject. Ctrl Enter saves; Enter is a new line in the text.
    Loader {
        id: editorLoader
        active: false
        sourceComponent: Dialog {
            id: editor
            objectName: "snippetEditor"
            // The snippet it edits, or -1 for a new one.
            property int index: -1
            readonly property alias nameField: nameField
            readonly property alias subjectField: subjectField
            readonly property alias body: body
            function edit(at) {
                index = at
                nameField.error = ""
                const snippet = at >= 0 ? root.snippets[at] : null
                nameField.text = snippet?.name ?? ""
                subjectField.text = snippet?.subject ?? ""
                body.load(snippet?.html ?? "", snippet?.text ?? "")
                open()
            }
            // A snippet needs a name: the composer finds it by its name.
            function save() {
                const name = nameField.text.trim()
                if (!name) {
                    nameField.error = qsTr("Add a name to find this snippet.")
                    nameField.input.forceActiveFocus(Qt.OtherFocusReason)
                    return
                }
                const content = body.content()
                const snippet = { name, subject: subjectField.text.trim(), html: content.html, text: content.text.trim() }
                root.save(index >= 0 ? root.snippets.map((s, i) => i === index ? snippet : s) : root.snippets.concat([snippet]))
                close()
            }
            title: index >= 0 ? qsTr("Edit snippet") : qsTr("Add a snippet")
            confirmText: qsTr("Save")
            enterConfirms: false
            closeOnConfirm: false
            cardWidth: 520
            fields: [
                TextField {
                    id: nameField
                    Layout.fillWidth: true
                    label: qsTr("Name")
                    hint: qsTr("Type ; and the name in a message to find it.")
                },
                // The text: a field box with the composer's formats, its bar under it.
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 6
                    Label {
                        style: Theme.text.label
                        text: qsTr("Text")
                    }
                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: Math.min(240, Math.max(120, body.implicitHeight))
                        radius: Theme.radiusMd
                        color: "transparent"
                        border.width: 1
                        border.color: body.activeFocus ? Theme.accentSolid : Theme.lineStrong
                        clip: true
                        TapHandler {
                            enabled: !body.activeFocus
                            onTapped: body.forceActiveFocus(Qt.MouseFocusReason)
                        }
                        RichTextArea {
                            id: body
                            anchors { left: parent.left; right: parent.right; top: parent.top }
                            implicitHeight: contentHeight + topPadding + bottomPadding
                            padding: 12
                            cleanHtml: html => Composer.cleanHtml(html)
                            wrapMode: TextEdit.Wrap
                            font.family: Theme.text.body.font.family
                            font.pixelSize: Theme.text.body.font.pixelSize
                            font.weight: Theme.text.body.font.weight
                            color: Theme.fg
                            selectionColor: Theme.accentSoft
                            selectedTextColor: Theme.accentOnSoft
                            renderType: Text.NativeRendering
                            cursorDelegate: ComposeCaret {
                                input: body
                                height: 18
                            }
                            Accessible.name: qsTr("Text")
                            Label {
                                anchors { left: parent.left; top: parent.top; margins: 12 }
                                visible: body.length === 0 && body.preeditText === ""
                                style: Theme.text.body
                                color: Theme.fgSubtle
                                text: qsTr("Hi {first_name},")
                                Accessible.ignored: true
                            }
                        }
                    }
                    FormatBar {
                        editor: body
                        Layout.leftMargin: -4
                    }
                },
                TextField {
                    id: subjectField
                    Layout.fillWidth: true
                    label: qsTr("Subject")
                    hint: qsTr("Optional. Used when the message has no subject.")
                }
            ]
            onOpened: nameField.input.forceActiveFocus(Qt.OtherFocusReason)
            onAccepted: save()
        }
    }
}
