import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The search box of a list: SearchField { placeholderText: qsTr("Search mail"); chips: ["from:stripe"] }
// Parsed query operators show as chips before the free text. With a query, the clear button and Esc
// clear the text and emit cleared(); the owner clears its chips there. The app's `/` shortcut focuses
// `input`; the tooltip names it.
T.Control {
    id: root

    property alias text: input.text
    property string placeholderText: qsTr("Search mail")
    property var chips: []
    property bool clearable: false
    property string kbd: "/"
    // Draws a state without input, for the gallery and the state matrix: hover | focus.
    property string forceState: ""

    readonly property alias input: input
    readonly property bool hasQuery: input.text !== "" || chips.length > 0
    // CSS :focus-within: the clear button counts too.
    readonly property bool showFocus: input.activeFocus || clear.activeFocus || forceState === "focus"
    readonly property bool showHover: hovered || forceState === "hover"

    signal cleared()

    function clearQuery() {
        input.clear()
        cleared()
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
        Repeater {
            model: root.chips
            delegate: T.Control {
                id: chip
                required property string modelData
                implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
                implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
                // .hb-chip: height 20px, padding 0 6px.
                leftPadding: 6
                rightPadding: 6
                topPadding: 0
                bottomPadding: 0
                background: Rectangle {
                    implicitHeight: 20
                    radius: Theme.radiusSm
                    color: Theme.accentSoft
                }
                contentItem: Label {
                    verticalAlignment: Text.AlignVCenter
                    style: Theme.text.monoQuery
                    color: Theme.accentOnSoft
                    text: chip.modelData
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
            Accessible.description: root.kbd
            // Esc clears a query; with none, it goes on to the window (it leaves the list there).
            Keys.onEscapePressed: event => {
                if (root.clearable && root.hasQuery) root.clearQuery()
                else event.accepted = false
            }

            // Templates draw no placeholder: this is it.
            Label {
                visible: input.text === "" && !input.preeditText
                anchors.fill: parent
                verticalAlignment: Text.AlignVCenter
                style: Theme.text.control
                color: Theme.fgSubtle
                elide: Text.ElideRight
                text: root.placeholderText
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
        visible: root.hovered && !clear.hovered
        text: root.placeholderText
        kbd: root.kbd
    }
}
