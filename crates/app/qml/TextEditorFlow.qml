import QtQuick
import Hyperbox
import Hyperbox.Ui

// The text of a message in the person's own editor (Settings › Advanced › Text editor; artboard
// ExternalEditorStates). "Write in <editor>" (the More menu, Ctrl Shift E) opens the composer's
// text there; each save fills in the text, which is read only until the editor quits. The editor
// never sends: the person presses Send. A formatted text asks first, as plain text loses its
// formats. One draft has one editor; a composer that closes, sends or is discarded stops
// following it, and a pop out keeps following it in its window.
Item {
    id: root

    required property Item compose
    // Main's `advancedSettings`: textEditor, editorCommand, editorEveryMessage. Null: off.
    property QtObject settings: null
    readonly property bool on: settings?.textEditor === true
    readonly property string command: settings?.editorCommand ?? ""
    readonly property bool every: on && settings?.editorEveryMessage === true

    // The command's check (TextEditor.check): its name, or why it cannot run.
    property var check: ({})
    property int request: 0
    function refresh() { if (on) request = TextEditor.check(command) }
    onCommandChanged: refresh()
    onOnChanged: refresh()
    Component.onCompleted: refresh()
    // The editor's name in a sentence, and at its start.
    readonly property string name: check.name ? check.name : qsTr("your editor")
    readonly property string subject: check.name ? check.name : qsTr("Your editor")

    // The open editors by draft id: { status: writing | handedOff | notStarted, before, name,
    // subject, problem }. A new object at each change, so the composers' bindings follow it.
    property var sessions: ({})
    function sessionOf(draftId) { return draftId ? sessions[draftId] ?? null : null }
    function setSession(draftId, session) {
        const next = Object.assign({}, sessions)
        if (session) next[draftId] = session
        else delete next[draftId]
        sessions = next
    }
    // A plain-text question waiting for its answer: { host, words }.
    property var asking: null

    // What a composer shows for its draft.
    function locked(state) {
        const s = sessionOf(state?.draftId)
        return !!s && s.status !== "notStarted"
    }
    function sendReason(state) {
        const s = sessionOf(state?.draftId)
        return !s || s.status === "notStarted" ? ""
            : s.status === "handedOff" ? qsTr("Press Done first") : qsTr("Quit %1 first").arg(s.name)
    }
    function notice(state) {
        const s = sessionOf(state?.draftId)
        if (!s) return ""
        if (s.status === "notStarted") return s.problem
        if (s.status === "handedOff")
            return qsTr("%1 runs in its own window. Each save fills in this message. Press Done when you finish.").arg(s.subject)
        return qsTr("Writing in %1. Each save fills in this message. Nothing is sent until you press Send.").arg(s.name)
    }
    function noticeTone(state) { return sessionOf(state?.draftId)?.status === "notStarted" ? "danger" : "" }
    function noticeIcon(state) { return sessionOf(state?.draftId)?.status === "notStarted" ? "alert" : "square-code" }
    function noticeAction(state) {
        const status = sessionOf(state?.draftId)?.status ?? ""
        return status === "notStarted" ? qsTr("Open settings") : status === "handedOff" ? qsTr("Done")
            : status === "writing" ? qsTr("Edit here instead") : ""
    }
    // Opens Settings › Advanced (the banner of an editor that did not start).
    signal settingsRequested()

    // The banner's action in composer `x`.
    function act(x) {
        const host = compose.hostOf(x)
        const state = compose.stateOf(host)
        const s = sessionOf(state?.draftId)
        if (!s) return
        setSession(state.draftId, null)
        if (s.status === "notStarted") {
            settingsRequested()
            return
        }
        TextEditor.stop(state.draftId)
        if (s.status === "handedOff") focusSend(host)
        else compose.editorOf(host).forceActiveFocus()
    }

    // "Write in <editor>" in composer `x`: a formatted text asks first.
    function requestIn(x) {
        if (!on) return
        const host = compose.hostOf(x)
        const state = compose.stateOf(host)
        if (!state) return
        if (locked(state)) return
        // A command that cannot run says so at once: the text keeps its formats.
        if (check.ok === false) {
            const s = { status: "notStarted", before: "", name, subject, problem: "" }
            s.problem = problemText(s, JSON.stringify(check))
            setSession(state.draftId, s)
            return
        }
        const editor = compose.editorOf(host)
        if (!editor.plainText) {
            const words = lossOf(editor, state)
            if (words !== "") {
                asking = { host, words }
                compose.popupsOf(host).askPlain(compose.formOf(host).moreButton)
                return
            }
            compose.setPlainText(host, true)
        }
        start(host)
    }
    // The plain-text question's answer.
    function answer(proceed) {
        const ask = asking
        asking = null
        if (!proceed || !ask || !compose.stateOf(ask.host)) return
        compose.setPlainText(ask.host, true)
        start(ask.host)
    }
    // What plain text takes from the editor's text, in words ("bold text, 1 link and 1 image"),
    // or "" when nothing.
    function lossOf(editor, state) {
        const loss = JSON.parse(Composer.plainLoss(editor.format.html()))
        const shown = editor.format.imageIds()
        const images = (state.inlineFiles ?? []).filter(f => !f.original && shown.includes(f.contentId))
        const adjectives = { bold: qsTr("bold"), italic: qsTr("italic"), underline: qsTr("underlined"),
                             strike: qsTr("struck-out"), code: qsTr("code") }
        const parts = []
        if (loss.marks.length) parts.push(qsTr("%1 text").arg(list(loss.marks.map(m => adjectives[m]))))
        if (loss.links === 1) parts.push(qsTr("1 link"))
        else if (loss.links > 1) parts.push(qsTr("%1 links").arg(loss.links))
        if (images.length === 1) parts.push(images[0].name ? qsTr("the image %1").arg(images[0].name) : qsTr("1 image"))
        else if (images.length > 1) parts.push(qsTr("%1 images").arg(images.length))
        return list(parts)
    }
    function list(words) {
        return words.length < 2 ? words.join("") : qsTr("%1 and %2").arg(words.slice(0, -1).join(", ")).arg(words[words.length - 1])
    }

    function start(host) {
        const state = compose.stateOf(host)
        if (!state) return
        const text = compose.editorOf(host).content().text
        setSession(state.draftId, { status: "writing", before: text, name, subject, problem: "" })
        TextEditor.open(state.draftId, command, text)
    }
    // "Write every message in <editor>": a new composition opens there once it shows.
    function openNew(draftId) {
        if (!every) return
        const host = compose.hostWhere(s => s.draftId === draftId)
        if (host) requestIn(host)
    }

    function focusSend(host) {
        const button = compose.formOf(host)?.sendButton?.sendButton
        // A keyboard reason: Send shows its focus ring, so the person sees where to press.
        if (button) button.forceActiveFocus(Qt.TabFocusReason)
    }
    // Why the editor did not start, from `ended`'s detail (a check's problem, or a reason).
    function problemText(s, detail) {
        let p = null
        try { p = JSON.parse(detail) } catch (e) { p = null }
        const kind = p?.problem ?? ""
        if (kind === "notFound")
            return qsTr("Hyperbox could not start “%1”: it is not on this computer. Check the editor in Settings › Advanced.").arg(p.program)
        if (kind === "noWait")
            return qsTr("%1 closes at once, so Hyperbox cannot tell when you are done. Check the editor in Settings › Advanced.").arg(s.subject)
        if (kind === "noTerminal")
            return qsTr("%1 runs in a terminal, and Hyperbox found none. Check the editor in Settings › Advanced.").arg(s.subject)
        if (kind === "empty")
            return qsTr("Hyperbox has no editor to open. Choose one in Settings › Advanced.")
        if (kind === "unreadable")
            return qsTr("Hyperbox could not read the editor command. Check its quotes in Settings › Advanced.")
        return qsTr("Hyperbox could not start %1. Check the editor in Settings › Advanced.").arg(s.name)
    }

    // A composer that holds no draft any more stops following its editor.
    function sweep() {
        for (const id of Object.keys(sessions)) {
            if (compose.hostWhere(s => s.draftId === id)) continue
            if (sessions[id].status !== "notStarted") TextEditor.stop(id)
            setSession(id, null)
        }
    }
    Connections {
        target: root.compose
        function onSheetStateChanged() { Qt.callLater(root.sweep) }
        function onReplyStateChanged() { Qt.callLater(root.sweep) }
        function onWindowsChanged() { Qt.callLater(root.sweep) }
    }

    Connections {
        target: TextEditor
        function onChecked(request, json) {
            if (request === root.request) root.check = JSON.parse(json)
        }
        function onSaved(draft, text) {
            const host = root.compose.hostWhere(s => s.draftId === draft)
            if (!host || !root.sessionOf(draft)) return
            const editor = root.compose.editorOf(host)
            if (editor.content().text === text) return
            editor.load("", text)
            editor.cursorPosition = editor.length
        }
        function onHandedOff(draft) {
            const s = root.sessionOf(draft)
            if (s) root.setSession(draft, Object.assign({}, s, { status: "handedOff" }))
        }
        function onEnded(draft, outcome, detail) {
            const s = root.sessionOf(draft)
            if (!s) return
            const host = root.compose.hostWhere(st => st.draftId === draft)
            if (outcome === "notStarted") {
                root.setSession(draft, Object.assign({}, s, { status: "notStarted", problem: root.problemText(s, detail) }))
                return
            }
            root.setSession(draft, null)
            if (!host) return
            if (outcome === "done") {
                root.focusSend(host)
            } else if (outcome === "failed") {
                const editor = root.compose.editorOf(host)
                editor.load("", s.before)
                editor.cursorPosition = editor.length
                root.compose.showToast({ message: qsTr("%1 quit with an error, so Hyperbox kept the message as it was").arg(s.subject), icon: "undo" },
                                    null, root.compose.slotOf(host))
            } else if (outcome === "tooLarge") {
                root.compose.notify(qsTr("The file is too large for a message, so Hyperbox kept the last text that fit"), root.compose.slotOf(host))
            }
        }
    }
}
