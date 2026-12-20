import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// Settings › Advanced › Text editor (artboard Settings2Editor): "Write in my own editor"; while on,
// the editor's command with its check and a Test, and "Write every message in <editor>". The
// status line under the command says what Hyperbox runs, or what is wrong with it.
SettingGroup {
    id: root
    objectName: "textEditorSettings"

    // Main's `advancedSettings`: textEditor, editorCommand, editorEveryMessage.
    required property QtObject advanced

    // The check of the command in the field (TextEditor.check).
    property var check: ({})
    property int request: 0
    // The last Test's result for this command: { tone: ok | danger, text }, or null.
    property var tested: null
    property bool testing: false
    readonly property string testDraft: "settings-test"

    readonly property string name: check.name ? check.name : qsTr("your editor")
    readonly property string command: field.text.trim()

    function refresh() {
        if (root.advanced.textEditor) request = TextEditor.check(command)
    }
    // "<Name>" or "<Name>, in <terminal>".
    function where(c) {
        if (!c.terminal) return c.name
        return c.terminal === "your terminal" ? qsTr("%1, in your terminal").arg(c.name) : qsTr("%1, in %2").arg(c.name).arg(c.terminal)
    }
    function problemText(c) {
        switch (c.problem) {
        case "notFound": return qsTr("Hyperbox could not find %1 on this computer. Type a command such as nvim or gedit.").arg(c.program)
        case "noWait": return qsTr("%1 closes at once, so Hyperbox cannot tell when you are done. Add its wait flag: %2.").arg(c.name).arg(c.fix)
        case "noTerminal": return qsTr("%1 runs in a terminal, and Hyperbox found none. Install one, or set $TERMINAL.").arg(c.name)
        case "unreadable": return qsTr("Hyperbox could not read this command. Check its quotes.")
        case "empty": return qsTr("Type the command of your editor, such as nvim or gedit.")
        default: return ""
        }
    }
    // The status line: { tone: ok | info | danger, text }.
    readonly property var status: {
        if (tested) return tested
        if (check.ok === undefined) return { tone: "", text: "" }
        if (!check.ok) return { tone: "danger", text: problemText(check) }
        if (check.fromEnv) return { tone: "info", text: qsTr("Empty: Hyperbox uses %1: %2.").arg(check.fromEnv).arg(where(check)) }
        if (!check.terminal) return { tone: "ok", text: check.name }
        if (check.terminal === "your terminal") return { tone: "ok", text: where(check) }
        return { tone: "ok", text: qsTr("%1 (your default terminal)").arg(where(check)) }
    }

    function test() {
        tested = null
        testing = true
        TextEditor.open(testDraft, command, qsTr("This is a test from Hyperbox. Close the editor to end it.\n"))
    }
    Component.onDestruction: if (testing) TextEditor.stop(testDraft)
    onVisibleChanged: if (visible) refresh()
    Component.onCompleted: refresh()

    Timer {
        id: debounce
        interval: 300
        onTriggered: {
            root.advanced.editorCommand = root.command
            root.refresh()
        }
    }
    Connections {
        target: TextEditor
        function onChecked(request, json) {
            if (request === root.request) root.check = JSON.parse(json)
        }
        function onHandedOff(draft) {
            if (draft !== root.testDraft) return
            TextEditor.stop(root.testDraft)
            root.testing = false
            root.tested = { tone: "danger", text: qsTr("%1 closed at once, so Hyperbox cannot tell when you are done. Add its wait flag.").arg(root.name) }
        }
        function onEnded(draft, outcome, detail) {
            if (draft !== root.testDraft) return
            root.testing = false
            if (outcome === "failed") {
                root.tested = { tone: "danger", text: qsTr("%1 closed with an error (status %2).").arg(root.name).arg(detail) }
            } else if (outcome === "notStarted") {
                let p = null
                try { p = JSON.parse(detail) } catch (e) { p = null }
                const words = p ? root.problemText(Object.assign({ name: root.name }, p)) : ""
                root.tested = { tone: "danger", text: words || qsTr("Hyperbox could not start %1.").arg(root.name) }
            } else {
                root.tested = { tone: "ok", text: root.check.terminal
                    ? qsTr("%1 opened in %2 and closed. It works.").arg(root.name).arg(root.check.terminal === "your terminal" ? qsTr("your terminal") : root.check.terminal)
                    : qsTr("%1 opened and closed. It works.").arg(root.name) }
            }
        }
    }

    title: qsTr("Text editor")
    SettingCard {
        SettingRow {
            title: qsTr("Write in my own editor")
            description: qsTr("Write the text of a message in your own editor, such as Vim, Emacs or gedit. Each save fills in the message here. You always send it yourself.")
            Switch {
                objectName: "textEditorSwitch"
                text: qsTr("Write in my own editor")
                hideLabel: true
                checked: root.advanced.textEditor
                onToggled: {
                    root.advanced.textEditor = checked
                    root.refresh()
                }
            }
        }
        SettingRow {
            visible: root.advanced.textEditor
            title: qsTr("Editor")
            description: qsTr("The command that opens a file, as git’s editor setting. Hyperbox adds the file at the end, and opens editors such as Vim and Nano in your terminal.")
            details: RowLayout {
                objectName: "editorStatus"
                visible: root.status.text !== ""
                Layout.fillWidth: true
                spacing: 6
                Icon {
                    Layout.alignment: Qt.AlignTop
                    Layout.topMargin: 1
                    name: root.status.tone === "danger" ? "alert" : root.status.tone === "info" ? "info" : "check"
                    size: 14
                    color: root.status.tone === "danger" ? Theme.danger : root.status.tone === "ok" ? Theme.success : Theme.fgMuted
                }
                Label {
                    objectName: "editorStatusText"
                    Layout.fillWidth: true
                    Layout.maximumWidth: 540
                    style: Theme.text.caption
                    color: root.status.tone === "danger" ? Theme.danger : Theme.fgMuted
                    wrapMode: Text.WordWrap
                    text: root.status.text
                    Accessible.role: root.status.tone === "danger" ? Accessible.AlertMessage : Accessible.StaticText
                    Accessible.name: text
                }
            }
            TextField {
                id: field
                objectName: "editorCommandField"
                Layout.preferredWidth: Theme.px(240)
                label: qsTr("Editor")
                hideLabel: true
                text: root.advanced.editorCommand
                placeholderText: root.check.envCommand ? qsTr("%1, from %2").arg(root.check.envCommand).arg(root.check.fromEnv || "$EDITOR") : qsTr("nvim")
                invalid: root.status.tone === "danger"
                Connections {
                    target: field.input
                    function onTextEdited() {
                        root.tested = null
                        debounce.restart()
                    }
                }
            }
            Button {
                objectName: "editorTestButton"
                size: "sm"
                variant: "secondary"
                text: qsTr("Test")
                enabled: root.check.ok === true && !debounce.running
                loading: root.testing
                loadingLabel: qsTr("Testing…")
                onClicked: root.test()
            }
        }
        SettingRow {
            visible: root.advanced.textEditor
            title: qsTr("Write every message in %1").arg(root.name)
            description: qsTr("New messages and replies open in %1 first. Ctrl Shift E opens one message in it.").arg(root.name)
            Switch {
                objectName: "editorEverySwitch"
                text: qsTr("Write every message in %1").arg(root.name)
                hideLabel: true
                checked: root.advanced.editorEveryMessage
                onToggled: root.advanced.editorEveryMessage = checked
            }
        }
    }
}
