import QtCore
import QtQuick
import QtQuick.Dialogs
import QtQuick.Layouts
import Hyperbox.Ui
import Hyperbox

// Import a theme (artboard ThemeImport). From a file (the system file dialog) or the clipboard;
// every format becomes a seed the engine makes the rest from. The dialog shows the source, both
// versions, the file's own colors, the name and the AAA result. A name in use gets " 2" and a
// Replace button; a file whose own single colors fail AAA offers Import and edit, or Only import.
// Text that is no theme gets an error that names the formats.
Item {
    id: root

    required property ThemeState themes
    // Asks Settings to show a result in the new card ("Imported", "Replaced").
    signal imported(string id, string text)
    // Opens the editor on the imported theme with its failing colors.
    signal editRequested(var entry)

    readonly property alias dialog: dialog
    property var preview: null
    property string error: ""
    property string source: "file"
    readonly property bool below: !!preview && ((preview.dark.fails?.length ?? 0) + (preview.light.fails?.length ?? 0) > 0)
    readonly property var existing: preview ? themes.list.find(e => e.kind === "custom" && e.name === preview.name) ?? null : null

    function start(source) {
        root.source = source
        error = ""
        preview = null
        if (source === "file") {
            fileDialog.open()
            return
        }
        clipboard.text = ""
        clipboard.paste()
        read({ text: clipboard.text })
        clipboard.text = ""
    }

    function read(args) {
        themes.call("import", args, answer => {
            if (answer.error) {
                root.error = answer.error
                errorDialog.open()
                return
            }
            root.preview = answer
            nameField.text = root.existing ? root.freeName(answer.name) : answer.name
            dialog.open()
        })
    }

    function freeName(name) {
        for (let n = 2; ; n++)
            if (!themes.list.some(e => e.kind === "custom" && e.name === name + " " + n))
                return name + " " + n
    }

    // The theme text with the name the person chose.
    function themeText() {
        const file = JSON.parse(preview.theme)
        file.name = nameField.text.trim().slice(0, 60) || preview.name
        return JSON.stringify(file)
    }

    function save(id, use, edit) {
        const text = themeText()
        themes.call("save", { id, theme: text }, answer => {
            if (answer.error) return
            if (use) themes.appearance.theme = answer.id
            root.imported(answer.id, id ? qsTr("Replaced") : qsTr("Imported"))
            if (edit) Qt.callLater(() => root.editRequested(themes.entry(answer.id)))
        })
    }

    FileDialog {
        id: fileDialog
        fileMode: FileDialog.OpenFile
        nameFilters: [qsTr("Theme files (*.hyperbox-theme *.colors *.conf *.yaml *.yml *.json *.css)"), qsTr("All files (*)")]
        currentFolder: StandardPaths.writableLocation(StandardPaths.DownloadLocation)
        onAccepted: root.read({ file: selectedFile.toString() })
    }

    Dialog {
        id: dialog
        cardWidth: 460
        title: root.preview ? qsTr("Import %1").arg(root.preview.name) : ""
        body: !root.preview ? ""
            : root.preview.darkOnly ? qsTr("%1 with dark colors only. Hyperbox takes its colors, makes the light version from them and keeps text at AAA contrast.").arg(root.preview.kind)
            : root.preview.lightOnly ? qsTr("%1 with light colors only. Hyperbox takes its colors, makes the dark version from them and keeps text at AAA contrast.").arg(root.preview.kind)
            : qsTr("%1. Hyperbox takes its colors and keeps text at AAA contrast.").arg(root.preview.kind)
        confirmText: root.below ? qsTr("Import and edit") : qsTr("Import and use")
        extraText: root.existing ? qsTr("Replace %1").arg(root.existing.name) : root.below ? qsTr("Only import") : ""
        onAccepted: root.save("", !root.below, root.below)
        onExtraClicked: root.existing ? root.save(root.existing.id, true, false) : root.save("", false, false)

        fields: [
            Attachment {
                visible: root.source === "file"
                name: root.preview?.file ?? ""
                size: root.preview?.size ? Format.size(root.preview.size) : ""
            },
            RowLayout {
                visible: root.source === "clipboard"
                spacing: 8
                Icon { name: "copy"; size: 14; color: Theme.fgMuted }
                Label { style: Theme.text.row; color: Theme.fgMuted; text: qsTr("From the clipboard") }
            },
            RowLayout {
                Layout.fillWidth: true
                spacing: 8
                Repeater {
                    model: [["dark", qsTr("Dark")], ["light", qsTr("Light")]]
                    ColumnLayout {
                        required property var modelData
                        Layout.fillWidth: true
                        Layout.preferredWidth: 1
                        spacing: 6
                        ThemeMini { Layout.fillWidth: true; colors: root.preview?.[modelData[0]]?.palette ?? {} }
                        Label { style: Theme.text.caption; color: Theme.fgMuted; text: modelData[1] }
                    }
                }
            },
            ColumnLayout {
                visible: (root.preview?.sourceColors?.length ?? 0) > 0
                spacing: 6
                Label { style: Theme.text.caption; color: Theme.fgMuted; text: qsTr("Colors in the file") }
                Row {
                    spacing: 2
                    Repeater {
                        model: root.preview?.sourceColors ?? []
                        Rectangle { required property string modelData; width: 16; height: 12; radius: 2; color: modelData; border.width: 1; border.color: Theme.line }
                    }
                }
            },
            TextField {
                id: nameField
                Layout.fillWidth: true
                label: qsTr("Name")
                hint: root.existing ? qsTr("A theme named %1 exists. Hyperbox adds this one as %2.").arg(root.existing.name).arg(nameField.text) : ""
            },
            RowLayout {
                spacing: 8
                Icon { name: root.below ? "alert" : "check"; size: 14; color: root.below ? Theme.warning : Theme.success }
                Label {
                    Layout.fillWidth: true
                    style: Theme.text.caption
                    color: Theme.fgMuted
                    wrapMode: Text.WordWrap
                    text: root.below ? qsTr("Some colors are below AAA (7:1). After the import, use Fix colors in the editor")
                                     : qsTr("Every text color meets AAA (7:1)")
                }
            }
        ]
    }

    Dialog {
        id: errorDialog
        title: root.source === "file" ? qsTr("Hyperbox could not import this file") : qsTr("Hyperbox could not import the clipboard text")
        body: root.error + " " + qsTr("Hyperbox can import its own themes and KDE, qt6ct, base16, base24, pywal, matugen and GTK 4 colors.")
        confirmText: root.source === "file" ? qsTr("Choose another file") : qsTr("Paste again")
        cancelText: qsTr("Close")
        onAccepted: root.start(root.source)
    }

    // QClipboard through a text edit's paste(): QML has no clipboard API.
    TextEdit { id: clipboard; visible: false }
}
