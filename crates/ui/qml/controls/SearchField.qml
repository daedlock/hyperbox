import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The search box of a list: SearchField { placeholderText: qsTr("Search mail"); chips: ["from:stripe"] }
// Parsed query operators show as chips before the free text, in plain words ("From Lina Haddad");
// the hover tooltip of a chip shows its query text. With a query, the clear button and Esc clear
// the text and emit cleared(); the owner clears its chips there. The app's `/` shortcut focuses
// `input`; the tooltip names it.
// Backspace in an empty field opens the last chip again as text. An owner that helps with the
// query (the mail search popover) sets `pendingLabel` (an open chip for a filter that waits for
// its value), `completion` (grey text that Tab takes, with `completionHint` before Tab), `problem`
// with the range of the clause it is about, and `keyFilter`, which sees each key first.
T.Control {
    id: root

    property alias text: input.text
    property string placeholderText: qsTr("Search mail")
    property var chips: []
    property bool clearable: false
    // The hint of the key that focuses the field (`Keymap.hint("workspace.search")`).
    property string kbd: ""
    // Draws a state without input, for the gallery and the state matrix: hover | focus.
    property string forceState: ""
    // Names for the addresses in from: and to: chips, by lowercase address.
    property var names: ({})
    property string pendingLabel
    property string completion
    property string completionHint
    // Why the query is not a query (the parser's message), and the clause in `text` it is about.
    property string problem
    property int problemStart: -1
    property int problemEnd: -1
    // Called with each key event before the field uses it; true when it used the key.
    property var keyFilter: null

    readonly property alias input: input
    readonly property bool hasQuery: input.text !== "" || chips.length > 0
    // CSS :focus-within: the clear button counts too.
    readonly property bool showFocus: input.activeFocus || clear.activeFocus || forceState === "focus"
    readonly property bool showHover: hovered || forceState === "hover"

    signal cleared()
    signal pendingCancelled()
    signal completionAccepted()

    function clearQuery() {
        input.clear()
        cleared()
    }

    // A chip's words: { kind: "From", value: "Lina Haddad" }.
    function chipWords(chip) {
        const m = String(chip).match(/^(-?)([a-z]+):"?(.*?)"?$/)
        if (!m) return { kind: chip, value: "" }
        const key = m[2], value = m[3], lower = value.toLowerCase()
        const flags = {
            "is:unread": qsTr("Unread"), "is:starred": qsTr("Starred"),
            "is:automated": qsTr("Automated"), "has:attachment": qsTr("Attachment")
        }
        const plain = flags[key + ":" + lower]
        const kinds = {
            from: qsTr("From"), to: qsTr("To"), subject: qsTr("Subject"), in: qsTr("Folder"),
            after: qsTr("After"), before: qsTr("Before")
        }
        let kind = plain ?? kinds[key] ?? key
        let shown = plain ? "" : value
        if (key === "from" || key === "to") shown = names[lower] ?? value
        else if (key === "in" && !chip.includes('"')) shown = lower.charAt(0).toUpperCase() + lower.slice(1)
        else if (key === "after" || key === "before") shown = shortDate(value)
        if (m[1] === "-") kind = qsTr("Not %1").arg(kind.toLowerCase())
        return { kind: kind, value: shown }
    }
    function shortDate(iso) {
        const d = iso.match(/^(\d{4})-(\d{2})-(\d{2})$/)
        if (!d) return iso
        const day = new Date(Number(d[1]), Number(d[2]) - 1, Number(d[3]))
        return day.toLocaleDateString(Format.locale, day.getFullYear() === new Date().getFullYear() ? "MMM d" : "MMM d, yyyy")
    }

    implicitWidth: 396
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    hoverEnabled: true
    // .hb-search: padding 0 6px 0 10px inside a 1 px border.
    leftPadding: 11
    rightPadding: 7
    topPadding: 1
    bottomPadding: 1

    background: Rectangle {
        implicitHeight: Theme.controlMd
        radius: Theme.radiusMd
        color: root.showFocus ? Theme.canvas : Theme.surfaceHover
        border.width: 1
        border.color: root.showFocus ? Theme.accentSolid : root.showHover ? Theme.controlOff : "transparent"
        StateFade on border.color { instant: () => root.showHover || root.showFocus }
    }

    // .hb-search: gap 8px between the icon, the chips, the input and the clear button.
    contentItem: RowLayout {
        spacing: 8

        Icon {
            name: "search"
            size: 15
            color: Theme.fgSubtle
        }
        RowLayout {
            visible: root.chips.length > 0 || root.pendingLabel !== ""
            // A nested layout fills by default: the chips take only their own width, and give
            // some up (their values elide) before the input gets less than 120 px.
            Layout.fillWidth: true
            Layout.maximumWidth: Math.min(implicitWidth, Math.max(0, root.availableWidth - 120))
            spacing: 4

            Repeater {
                model: root.chips
                delegate: T.Control {
                    id: chip
                    required property string modelData
                    required property int index
                    readonly property var words: root.chipWords(modelData)
                    Layout.minimumWidth: 0
                    Layout.fillWidth: true
                    Layout.maximumWidth: implicitWidth
                    implicitWidth: Math.round(implicitContentWidth + leftPadding + rightPadding)
                    implicitHeight: 22
                    // A chip: height 22px, padding 0 4px 0 7px, gap 4px.
                    leftPadding: 7
                    rightPadding: 3
                    hoverEnabled: true
                    onHoveredChanged: root.chipHovers += hovered ? 1 : -1
                    Component.onDestruction: if (hovered) root.chipHovers -= 1
                    background: Rectangle {
                        radius: Theme.radiusMd
                        color: Theme.accentSoft
                    }
                    contentItem: RowLayout {
                        spacing: 4
                        Label {
                            style: Theme.text.labelSm
                            color: Theme.accentOnSoft
                            text: chip.words.kind
                        }
                        Label {
                            visible: text !== ""
                            Layout.fillWidth: true
                            Layout.minimumWidth: 24
                            style: Theme.text.labelSm
                            color: Theme.fg
                            elide: Text.ElideRight
                            text: chip.words.value
                        }
                        T.AbstractButton {
                            id: remove
                            implicitWidth: 16
                            implicitHeight: 16
                            padding: 2
                            focusPolicy: Qt.NoFocus
                            hoverEnabled: true
                            Accessible.name: qsTr("Remove %1").arg(chip.words.kind)
                            background: Rectangle {
                                radius: Theme.radiusSm
                                color: remove.hovered ? Theme.accentSolid : "transparent"
                                opacity: 0.2
                            }
                            contentItem: Icon {
                                name: "x"
                                size: 12
                                color: Theme.accentOnSoft
                            }
                            onClicked: root.chips = root.chips.filter((_, i) => i !== chip.index)
                        }
                    }
                    Tooltip {
                        visible: chip.hovered && !remove.hovered
                        text: chip.modelData
                    }
                }
            }
            // A filter that waits for its value: an open chip with an accent line.
            Rectangle {
                visible: root.pendingLabel !== ""
                implicitWidth: pending.implicitWidth + 14
                implicitHeight: 22
                radius: Theme.radiusMd
                color: Theme.accentSoft
                border.width: 1
                border.color: Theme.accentSolid
                Label {
                    id: pending
                    anchors.centerIn: parent
                    style: Theme.text.labelSm
                    color: Theme.accentOnSoft
                    text: root.pendingLabel
                }
            }
        }

        T.TextField {
            id: input
            Layout.fillWidth: true
            Layout.fillHeight: true
            // Browsers give an <input> 2 px side padding; the approved design has it.
            Layout.leftMargin: 2
            Layout.rightMargin: 2
            padding: 0
            verticalAlignment: TextInput.AlignVCenter
            font.family: Theme.text.control.font.family
            font.pixelSize: Theme.text.control.font.pixelSize
            font.weight: Theme.text.control.font.weight
            color: Theme.fg
            selectionColor: Theme.accentSoft
            selectedTextColor: Theme.accentOnSoft
            renderType: Text.NativeRendering
            // Set here so the contract holds and is testable; Qt fills it only while a screen reader runs.
            Accessible.role: Accessible.EditableText
            Accessible.name: root.placeholderText
            Accessible.description: root.problem || KeyLabel.text(root.kbd)
            Keys.onPressed: event => {
                if (root.keyFilter && root.keyFilter(event)) {
                    event.accepted = true
                } else if (event.key === Qt.Key_Escape) {
                    // Esc clears a query; with none, it goes on to the window (it leaves the list there).
                    if (root.clearable && root.hasQuery) {
                        root.clearQuery()
                        event.accepted = true
                    }
                } else if (event.key === Qt.Key_Backspace && input.text === "" && !input.preeditText) {
                    if (root.pendingLabel !== "") {
                        root.pendingCancelled()
                        event.accepted = true
                    } else if (root.chips.length > 0) {
                        const last = root.chips[root.chips.length - 1]
                        root.chips = root.chips.slice(0, -1)
                        input.text = last
                        event.accepted = true
                    }
                } else if (event.key === Qt.Key_Tab && event.modifiers === Qt.NoModifier && root.completion !== "") {
                    root.completionAccepted()
                    event.accepted = true
                }
            }

            // Templates draw no placeholder: this is it.
            Label {
                visible: input.text === "" && !input.preeditText && root.pendingLabel === "" && root.chips.length === 0
                anchors.fill: parent
                verticalAlignment: Text.AlignVCenter
                style: Theme.text.control
                color: Theme.fgSubtle
                elide: Text.ElideRight
                text: root.placeholderText
            }
            // The completion, right after the caret at the end of the text.
            Label {
                visible: root.completion !== "" && input.cursorPosition === input.length
                x: input.cursorRectangle.x + 1
                anchors.verticalCenter: parent.verticalCenter
                style: Theme.text.control
                color: Theme.fgSubtle
                text: root.completion
            }
            // A wavy line under the clause that is not a query.
            Loader {
                active: root.problem !== "" && root.problemStart >= 0 && root.problemEnd > root.problemStart
                readonly property rect from: input.positionToRectangle(root.problemStart)
                readonly property rect to: input.positionToRectangle(root.problemEnd)
                x: from.x
                y: Math.round(parent.height / 2 + 6)
                width: Math.max(4, to.x - from.x)
                height: 4
                sourceComponent: Canvas {
                    onWidthChanged: requestPaint()
                    onPaint: {
                        const ctx = getContext("2d")
                        ctx.reset()
                        ctx.strokeStyle = Theme.danger
                        ctx.lineWidth = 1
                        ctx.beginPath()
                        for (let x = 0; x <= width; x += 1) {
                            const y = 2 + 1.5 * Math.sin(x / 2 * Math.PI / 2)
                            if (x === 0) ctx.moveTo(x, y)
                            else ctx.lineTo(x, y)
                        }
                        ctx.stroke()
                    }
                }
            }
        }

        // What Tab makes of the completion: "From  Tab".
        RowLayout {
            visible: root.completion !== "" && root.completionHint !== ""
            spacing: 6
            Label {
                style: Theme.text.caption
                color: Theme.fgSubtle
                text: root.completionHint
            }
            Kbd { keys: "Tab" }
        }

        // Out of focus, a query that is not one shows this alert; a click goes back to the clause.
        T.AbstractButton {
            id: alert
            visible: root.problem !== "" && !root.showFocus
            implicitWidth: 22
            implicitHeight: 22
            padding: 4
            focusPolicy: Qt.NoFocus
            hoverEnabled: true
            Accessible.name: root.problem
            background: Rectangle {
                radius: Theme.radiusMd
                color: Theme.dangerSoft
            }
            contentItem: Icon {
                name: "alert"
                size: 13
                color: Theme.danger
            }
            onClicked: {
                input.forceActiveFocus(Qt.MouseFocusReason)
                if (root.problemEnd >= 0) input.cursorPosition = root.problemEnd
            }
            Tooltip {
                visible: alert.hovered
                text: root.problem
            }
        }

        IconButton {
            id: clear
            visible: root.clearable && root.hasQuery
            size: "sm"
            icon.name: "x"
            text: qsTr("Clear search")
            kbd: "Esc"
            onClicked: {
                root.clearQuery()
                input.forceActiveFocus(Qt.OtherFocusReason)
            }
        }
    }

    // The design's title attribute: "Search mail  /".
    Tooltip {
        visible: root.hovered && !clear.hovered && !alert.hovered && root.chipHovers === 0
        text: root.placeholderText
        kbd: root.kbd
    }
    // Chips under the pointer: a chip shows its own tooltip.
    property int chipHovers: 0
}
