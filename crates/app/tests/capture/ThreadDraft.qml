import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui

// Capture driver for a draft in a thread (artboard ThreadDraft), in the whole app on the demo's
// "Flight change for Friday" thread. The out file's name picks the step:
//   hyperbox-capture file://$PWD/crates/app/tests/capture/ThreadDraft.qml /tmp/td/<step>-dark.png 1280 800 dark
// Steps: line (Reply on the newest message, text, Esc: the draft line in its card), linehover,
// card (the newest message shown as a draft, as a server draft from another app shows) and
// cardcollapsed. The demo has no server draft, so `card` marks one of its messages as a draft.
Item {
    id: test
    property bool busy: true
    width: 1280
    height: 800
    TestEvent { id: input }

    readonly property string out: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))[2]
    readonly property string step: out.replace(/^.*\//, "").replace(/\.png$/, "").replace(/-(dark|light)$/, "")
    readonly property string subject: "Flight change for Friday"

    AppShell { id: shell; anchors.fill: parent }

    function find(item, match) {
        if (!item) return null
        if (match(item)) return item
        for (const child of item.children) {
            const found = find(child, match)
            if (found) return found
        }
        return null
    }
    function card(id) { return find(shell.messageStack, i => i.messageId === id && i.replying !== undefined && i.visible) }
    function row(subject) {
        for (let i = 0; i < shell.threads.threadCount; i++)
            if (shell.threads.data(shell.threads.index(i, 0), 0x0100 + 2) === subject) return i
        return -1
    }
    function click(item) { input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }
    readonly property real newest: shell.messages.length ? shell.messages[shell.messages.length - 1].id : -1

    property int index: 0
    property var steps: []
    Timer {
        interval: 16
        repeat: true
        running: true
        property real since: 0
        onTriggered: {
            const s = test.steps[test.index]
            if (!s) { running = false; return }
            if (s.ready && !s.ready()) { since = 0; return }
            if (since === 0) since = Date.now()
            if (Date.now() - since < (s.wait ?? 0)) return
            since = 0
            test.index++
            s.run?.()
        }
    }
    function save() {
        test.Window.window.contentItem.grabToImage(result => {
            result.saveToFile(test.out)
            test.busy = false
            Qt.exit(0)
        })
    }

    Component.onCompleted: {
        const open = [
            { ready: () => row(test.subject) >= 0, run: () => shell.listPane.listView.currentIndex = row(test.subject) },
            { ready: () => shell.thread?.subject === test.subject && card(test.newest) !== null && !card(test.newest).collapsed, wait: 500 },
        ]
        const reply = [
            { run: () => click(find(card(test.newest), i => i.objectName === "messageReplyButton")) },
            { ready: () => shell.compose.replying && shell.compose.replyEditor.editor.activeFocus, wait: 300,
              run: () => { for (const c of "Thursday works for me too. See you at the gate.") input.keyClickChar(c, Qt.NoModifier, -1) } },
            { wait: 300, run: () => input.keyClick(Qt.Key_Escape, Qt.NoModifier, -1) },
            { ready: () => shell.compose.replyLine !== null, wait: 1200 },
        ]
        const asDraft = (collapsed) => [{
            run: () => {
                const last = shell.messages[shell.messages.length - 1]
                const draft = Object.assign({}, last, { draft: true, from: "You" })
                shell.messageStack.messages = shell.messages.slice(0, -1).concat([draft])
                if (collapsed) shell.messageStack.collapseClicked(draft.id)
            } },
            { wait: 900 }]
        const scenarios = {
            line: reply,
            linehover: reply.concat([
                { run: () => {
                    const line = shell.messageStack.draftLine
                    input.mouseMove(line, line.width / 2, line.height / 2, -1, Qt.NoButton, Qt.NoModifier)
                } },
                { wait: 400 }]),
            card: asDraft(false),
            cardcollapsed: asDraft(true),
        }
        steps = open.concat(scenarios[step] ?? []).concat([{ run: () => save() }])
    }
}
