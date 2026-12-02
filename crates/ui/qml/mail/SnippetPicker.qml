import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// The person's snippets under the composer's caret (.hb-autocomplete): ";" typed at the start of
// a word, or Ctrl ;, opens the list; what is typed after it filters the names. The focus stays in
// the text: Up and Down move the current snippet, Enter or Tab picks it, Esc closes the list and
// leaves the text. A click picks one too. `chosen(index, from, to)`: the owner puts snippet
// `index` (of `snippets`) in place of the text from `from` to `to` (the ";" and the filter).
//     SnippetPicker {
//         editor: body
//         snippets: [{ name: "Thanks", hint: "Thank you for…" }]
//         onChosen: (index, from, to) => …
//     }
// The editor hands it the keys first (RichTextArea.keyHandler).
T.Popup {
    id: control

    required property RichTextArea editor
    property var snippets: []
    // Where the filter starts: just after the ";", or where Ctrl ; opened the list. -1: closed.
    property int start: -1
    // Opened by a typed ";" (it goes with the snippet), not by Ctrl ;.
    property bool typed: false
    readonly property string query: start >= 0 && editor.cursorPosition >= start ? editor.getText(start, editor.cursorPosition) : ""
    // The snippets whose name has the filter, those that start with it first: their indexes.
    readonly property var matches: {
        const q = query.trim().toLowerCase()
        const all = snippets.map((s, i) => ({ i, name: String(s.name ?? "").toLowerCase() })).filter(s => s.name.includes(q))
        return all.filter(s => s.name.startsWith(q)).concat(all.filter(s => !s.name.startsWith(q))).map(s => s.i)
    }
    property int currentIndex: 0
    onMatchesChanged: currentIndex = 0

    signal chosen(int index, int from, int to)

    // Ctrl ; at the caret.
    function openHere() {
        typed = false
        start = editor.cursorPosition
        open()
    }
    function choose(row) {
        if (row < 0 || row >= matches.length) return
        const from = typed ? start - 1 : start, to = editor.cursorPosition
        const index = matches[row]
        close()
        chosen(index, from, to)
    }
    // The editor's keys (RichTextArea.keyHandler): whether the list takes `event`, then the key.
    function takes(event) {
        if (event.key === Qt.Key_Semicolon && event.modifiers === Qt.ControlModifier) return true
        if (!opened || event.modifiers !== Qt.NoModifier) return false
        return [Qt.Key_Up, Qt.Key_Down, Qt.Key_Return, Qt.Key_Enter, Qt.Key_Tab, Qt.Key_Escape].includes(event.key)
    }
    function press(event) {
        if (event.key === Qt.Key_Semicolon) {
            if (opened) close()
            else openHere()
        } else if (event.key === Qt.Key_Up) {
            currentIndex = Math.max(0, currentIndex - 1)
        } else if (event.key === Qt.Key_Down) {
            currentIndex = Math.min(matches.length - 1, currentIndex + 1)
        } else if (event.key === Qt.Key_Escape) {
            close()
        } else if (matches.length) {
            choose(currentIndex)
        } else {
            close()
        }
    }

    // A ";" typed at the start of a word opens the list; the caret leaving the filter, a line
    // break in it, or a space with nothing that matches closes it.
    property int lastLength: 0
    Connections {
        target: control.editor
        function onTextChanged() {
            const editor = control.editor
            const grew = editor.length === control.lastLength + 1
            control.lastLength = editor.length
            const at = editor.cursorPosition
            if (!control.opened && grew && control.snippets.length > 0 && editor.activeFocus && at > 0
                    && editor.getText(at - 1, at) === ";" && (at === 1 || /\s/.test(editor.getText(at - 2, at - 1)))) {
                control.typed = true
                control.start = at
                control.open()
            }
            control.follow()
        }
        function onCursorPositionChanged() { control.follow() }
        function onActiveFocusChanged() { if (!control.editor.activeFocus) control.close() }
    }
    function follow() {
        if (!opened) return
        const at = editor.cursorPosition
        if (at < start || (typed && editor.getText(start - 1, start) !== ";") || /[\n\u2028\u2029]/.test(query)
                || (matches.length === 0 && /\s$/.test(query)))
            close()
    }
    onClosed: start = -1
    Component.onCompleted: lastLength = editor.length

    // Under the caret where the filter starts.
    parent: editor
    readonly property rect anchorRect: editor.positionToRectangle(Math.max(0, typed ? start - 1 : start))
    x: Math.round(anchorRect.x)
    y: Math.round(anchorRect.y + anchorRect.height + Theme.space1)
    implicitWidth: 280
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    padding: 4
    focus: false
    closePolicy: T.Popup.CloseOnPressOutsideParent

    contentItem: Item {
        implicitHeight: list.count ? list.implicitHeight : empty.implicitHeight
        ListView {
            id: list
            anchors.fill: parent
            implicitHeight: Math.min(contentHeight, 280 - control.topPadding - control.bottomPadding)
            model: control.matches.length
            currentIndex: control.currentIndex
            interactive: contentHeight > height
            clip: interactive
            boundsBehavior: Flickable.StopAtBounds
            reuseItems: true
            Accessible.role: Accessible.List
            Accessible.name: qsTr("Snippets")

            delegate: ListOption {
                required property int index
                readonly property var snippet: control.snippets[control.matches[index]] ?? {}
                width: ListView.view.width
                text: snippet.name ?? ""
                hint: snippet.hint ?? ""
                current: index === control.currentIndex
                onClicked: control.choose(index)
            }
        }
        // .hb-option's size and colors: no snippet yet, or none with that name.
        Label {
            id: empty
            objectName: "snippetsEmpty"
            visible: list.count === 0
            width: parent.width
            leftPadding: 8
            rightPadding: 8
            topPadding: 7
            bottomPadding: 7
            style: Theme.text.caption
            color: Theme.fgSubtle
            wrapMode: Text.WordWrap
            text: control.snippets.length ? qsTr("No snippet is named “%1”").arg(control.query.trim())
                : qsTr("No snippets yet. Add them in Settings › Compose.")
        }
    }

    background: Surface {
        level: Theme.shadow.popover
        radius: Theme.radiusLg
        color: Theme.surfaceRaised
        transformOrigin: Item.TopLeft
    }

    enter: Transition {
        PopIn { target: control.background }
        PopIn { target: control.contentItem; restY: control.topPadding }
    }
    exit: Transition {
        PopOut { target: control.background }
        PopOut { target: control.contentItem }
    }
}
