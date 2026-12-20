import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The AI bar under the preview (artboard Signatures): "Describe a change" with the AI backend's name, the
// Ideas list while the field has focus and is empty (Up, Down, Enter; no row active when it opens),
// the request with a spinner and Stop while AI works, and an error with Try again. With AI off, a
// quiet tip in its place says what AI can do, with "Turn on AI" and a close for good. In a small
// window (`footer`) it is a strip across the window. The middle (icon, words, right slot)
// crossfades as one row inside the fixed height; Ideas and the tip leave 4 px down.
Item {
    id: root

    required property QtObject editor
    property bool aiOn: true
    property bool tipHidden: false
    property bool footer: false
    property bool compact: false
    // The words in the field; Stop puts the request back here.
    property string prompt: ""
    // The Ideas row the arrows reached, -1 for none.
    property int idea: -1
    // A first signature loads (the sent-mail search before AI): the bar shows it as AI's work.
    property bool loading: false
    // What the AI run does now, in words: a dim end of the busy line.
    property string stepText: ""
    readonly property bool busy: editor.aiPhase === "suggesting" || editor.aiPhase === "changing" || loading
    readonly property bool fieldFocus: middle.shown?.field?.activeFocus ?? false
    readonly property bool ideasOpen: aiOn && fieldFocus && !busy && editor.aiPhase !== "error" && prompt === ""
    readonly property var ideas: [qsTr("Make it more minimal"), qsTr("Use a softer colour"), qsTr("Put the logo above my name"), qsTr("Make my name stand out")]

    signal asked(string words)
    signal stopRequested()
    signal retryRequested()
    signal turnOnAi()
    signal tipClosed()

    function focusField() { middle.shown?.field?.forceActiveFocus(Qt.ShortcutFocusReason) }

    implicitHeight: footer ? 40 : 44
    onIdeasOpenChanged: idea = -1

    // Ideas, above the bar.
    SignatureSwap {
        id: ideasSlot
        x: 0
        width: 300
        height: implicitHeight
        y: -implicitHeight - 8
        leave: "down"
        enterDuration: Theme.duration.pop
        view: root.ideasOpen ? { key: "open" } : { key: "closed" }
        delegate: Surface {
            id: list
            property var view: ({ key: "closed" })
            visible: view.key === "open"
            level: Theme.shadow.popover
            radius: Theme.radiusMd
            color: Theme.surfaceRaised
            implicitWidth: 300
            implicitHeight: view.key === "open" ? ideasColumn.implicitHeight + 8 : 0
            ColumnLayout {
                id: ideasColumn
                x: 4; y: 4
                width: parent.width - 8
                spacing: 0
                Label {
                    Layout.leftMargin: 8; Layout.topMargin: 6; Layout.bottomMargin: 4
                    style: Theme.text.labelSm; color: Theme.fgMuted; text: qsTr("Ideas")
                }
                Repeater {
                    model: root.ideas.length
                    Rectangle {
                        id: option
                        required property int index
                        objectName: "signatureIdea-" + index
                        Layout.fillWidth: true
                        implicitHeight: 32
                        radius: Theme.radiusSm
                        readonly property bool current: root.idea === index
                        color: current ? Theme.surfaceRaisedSelected : hover.hovered ? Theme.surfaceRaisedHover : "transparent"
                        Accessible.role: Accessible.ListItem
                        Accessible.name: root.ideas[index]
                        Accessible.selected: current
                        HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
                        TapHandler { onTapped: root.asked(root.ideas[option.index]) }
                        RowLayout {
                            anchors { fill: parent; leftMargin: 8; rightMargin: 8 }
                            Label { Layout.fillWidth: true; style: Theme.text.row; lineHeight: Theme.px(16); text: root.ideas[option.index]; elide: Text.ElideRight }
                            Kbd { visible: option.current; keys: "Enter"; shown: true }
                        }
                    }
                }
            }
        }
    }

    // The bar (or the tip).
    Surface {
        id: bar
        anchors.fill: parent
        visible: root.aiOn
        level: root.footer ? null : Theme.shadow.popover
        radius: root.footer ? Theme.radiusMd : Theme.radiusLg
        color: root.footer ? Theme.canvas : Theme.surfaceRaised
        Rectangle {
            visible: root.footer
            anchors.fill: parent
            radius: bar.radius
            color: "transparent"
            border.width: 1
            border.color: Theme.line
        }
        FocusRing { visible: root.fieldFocus; radius: bar.radius }

        SignatureSwap {
            id: middle
            anchors.fill: parent
            enter: "fade"
            enterDuration: Theme.duration.base
            view: root.busy ? { key: root.editor.aiPhase === "changing" ? "changing" : "suggesting", now: root.loading ? "" : root.stepText, asked: root.editor.aiAsked, backend: root.editor.backendName }
                : root.editor.aiPhase === "error" ? { key: "error", message: root.editor.aiError }
                : { key: "input", backend: root.editor.backendName }
            delegate: RowLayout {
                id: row
                property var view: ({ key: "input" })
                readonly property alias field: input
                spacing: 10
                Item { implicitWidth: 15; implicitHeight: 15; Layout.leftMargin: 14
                    readonly property bool working: row.view.key === "suggesting" || row.view.key === "changing"
                    // Reduced motion: the sparkle stays in place of the ring.
                    Spinner { anchors.centerIn: parent; visible: parent.working && Theme.motionScale > 0; size: 14; decorative: true }
                    Icon {
                        anchors.centerIn: parent
                        visible: !parent.working || Theme.motionScale === 0
                        name: row.view.key === "error" ? "alert" : "sparkle"; size: 15
                        color: row.view.key === "error" ? Theme.danger : Theme.accent
                    }
                }
                TextInput {
                    id: input
                    objectName: "signatureAiInput"
                    visible: row.view.key === "input"
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    verticalAlignment: TextInput.AlignVCenter
                    font.family: Theme.fontSans
                    font.pixelSize: Theme.px(13)
                    color: Theme.fg
                    selectionColor: Theme.accentSoft
                    selectedTextColor: Theme.accentOnSoft
                    selectByMouse: true
                    clip: true
                    renderType: Text.NativeRendering
                    text: root.prompt
                    onTextEdited: root.prompt = text
                    Accessible.role: Accessible.ComboBox
                    Accessible.name: qsTr("Describe a change")
                    Label {
                        anchors.verticalCenter: parent.verticalCenter
                        visible: input.text === "" && input.preeditText === ""
                        style: Theme.text.control
                        color: Theme.fgSubtle
                        text: qsTr("Describe a change")
                    }
                    Keys.onPressed: event => {
                        if (root.ideasOpen && event.key === Qt.Key_Down) {
                            root.idea = Math.min(root.ideas.length - 1, root.idea + 1)
                            event.accepted = true
                        } else if (root.ideasOpen && event.key === Qt.Key_Up) {
                            root.idea = Math.max(-1, root.idea - 1)
                            event.accepted = true
                        } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                            if (root.ideasOpen && root.idea >= 0) root.asked(root.ideas[root.idea])
                            else if (root.prompt.trim() !== "") root.asked(root.prompt)
                            event.accepted = true
                        } else if (event.key === Qt.Key_Escape && input.activeFocus) {
                            input.focus = false
                            root.forceActiveFocus()
                            event.accepted = true
                        }
                    }
                }
                Label {
                    objectName: "signatureAiStatus"
                    visible: row.view.key !== "input"
                    Layout.fillWidth: true
                    Layout.preferredWidth: 0
                    style: Theme.text.control
                    lineHeight: row.view.key === "error" ? 18 : 16
                    color: row.view.key === "error" ? Theme.fg : Theme.fgMuted
                    wrapMode: row.view.key === "error" ? Text.WordWrap : Text.NoWrap
                    maximumLineCount: 2
                    elide: Text.ElideRight
                    textFormat: Text.StyledText
                    // While a first signature loads, the line above the paper names the step.
                    text: row.view.key === "suggesting" && root.loading ? qsTr("You can edit it when the design is ready")
                        : row.view.key === "suggesting" ? (row.view.now || qsTr("%1 is writing a signature…").arg(row.view.backend))
                        : row.view.key === "changing" ? qsTr("Changing: ") + "<font color=\"" + Theme.fg + "\">“" + (row.view.asked ?? "").replace(/</g, "&lt;") + "”</font>"
                            + (row.view.now ? " · " + row.view.now : "")
                        : row.view.key === "error" ? (row.view.message ?? "").replace(/</g, "&lt;") : ""
                    Accessible.role: row.view.key === "error" ? Accessible.AlertMessage : Accessible.StaticText
                }
                Button {
                    objectName: "signatureAiStop"
                    visible: row.view.key === "suggesting" || row.view.key === "changing"
                    Layout.rightMargin: 6
                    size: "sm"; variant: "ghost"; text: qsTr("Stop"); kbd: "Esc"
                    onClicked: root.stopRequested()
                }
                Button {
                    objectName: "signatureAiRetry"
                    visible: row.view.key === "error"
                    Layout.rightMargin: 6
                    size: "sm"; text: qsTr("Try again")
                    onClicked: root.retryRequested()
                }
                Button {
                    objectName: "signatureAiChange"
                    visible: row.view.key === "input" && root.prompt.trim() !== ""
                    Layout.rightMargin: 6
                    size: "sm"; variant: "primary"; text: qsTr("Change"); kbd: "Enter"
                    onClicked: root.asked(root.prompt)
                }
                Label {
                    visible: row.view.key === "input" && root.prompt.trim() === ""
                    Layout.rightMargin: 14
                    style: Theme.text.caption
                    color: Theme.fgSubtle
                    text: row.view.backend ?? ""
                }
            }
        }
    }

    // AI is off: the tip, in the bar's place. It leaves from where it stood.
    SignatureSwap {
        anchors.fill: parent
        visible: !root.aiOn
        leave: "down"
        view: root.tipHidden ? { key: "gone" } : { key: "tip" }
        delegate: Surface {
            id: tip
            property var view: ({ key: "tip" })
            visible: view.key === "tip"
            level: root.footer ? null : Theme.shadow.popover
            radius: Theme.radiusLg
            color: root.footer ? "transparent" : Theme.surfaceRaised
            Accessible.role: Accessible.Note
            RowLayout {
                anchors { fill: parent; leftMargin: root.footer ? 4 : 14; rightMargin: 6 }
                spacing: 10
                Icon { name: "sparkle"; size: 14; color: Theme.accent }
                Label {
                    Layout.fillWidth: true
                    style: Theme.text.row
                    color: Theme.fgMuted
                    elide: Text.ElideRight
                    text: root.compact ? qsTr("AI can write it for you. AI is off.")
                        : qsTr("AI can suggest a signature and change it from a few words. AI is off.")
                }
                // "Turn on AI": a word with a quiet underline that darkens on hover; it never wraps.
                Item {
                    id: turnOn
                    objectName: "signatureTurnOnAi"
                    implicitWidth: turnOnText.implicitWidth + 12
                    implicitHeight: 26
                    activeFocusOnTab: true
                    Accessible.role: Accessible.Button
                    Accessible.name: turnOnText.text
                    function click() { root.turnOnAi() }
                    Keys.onPressed: event => {
                        if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                            turnOn.click()
                            event.accepted = true
                        }
                    }
                    HoverHandler { id: turnOnHover; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: turnOn.click() }
                    FocusRing { visible: turnOn.activeFocus; radius: Theme.radiusSm }
                    Label {
                        id: turnOnText
                        anchors.centerIn: parent
                        style: Theme.text.label
                        lineHeight: Theme.px(18)
                        text: qsTr("Turn on AI")
                    }
                    Rectangle {
                        x: turnOnText.x
                        y: turnOnText.y + turnOnText.height - 1
                        width: turnOnText.width
                        height: 1
                        color: turnOnHover.hovered ? Theme.fg : Theme.lineStrong
                    }
                }
                IconButton {
                    objectName: "signatureHideTip"
                    size: "sm"; icon.name: "x"; text: qsTr("Hide this tip")
                    onClicked: root.tipClosed()
                }
            }
        }
    }
}
