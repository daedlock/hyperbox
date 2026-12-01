import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// The account marks to pick from (.hb-swatches, the account page's Color row): the four dots, or
// with `marks: 8` the four dots and four rings. The chosen mark has a 2 px fg ring around it, 2 px
// out. With `colors`, each choice is a 28 px circle of that color, the chosen one ringed
// (.ed__swatch, an event type's color in the booking editor):
//     ColorSwatches { label: qsTr("Color"); colors: [Theme.cal1Bar, Theme.cal2Bar]; value: 1 }
//     ColorSwatches {
//         label: qsTr("Color for %1").arg(account.name)
//         value: account.tone
//         usedBy: ({ 1: "Gmail", 2: "Fastmail" })
//         onChosen: tone => …   // swaps with the account in usedBy[tone], if any
//     }
// One tab stop (a radio group): Left, Right, Home and End move the focus without choosing; Space or
// Enter chooses; a click chooses. A mark in use names its account in the tooltip, which shows at
// once on keyboard focus. `chosen(tone)` fires on a choice; the owner sets `value` and does the swap.
T.Control {
    id: root

    property string label
    // The account's tone, 1 … 8.
    property int value: 1
    // The other accounts' names by tone: { 2: "Fastmail" }.
    property var usedBy: ({})
    // The circles' colors, in tone order; empty for the account marks.
    property list<color> colors
    readonly property bool circles: colors.length > 0
    // How many marks: 4 or 8.
    property int marks: 8
    // How many choices: the marks, or one per color.
    readonly property int count: circles ? colors.length : marks
    // The swatch with the keyboard, 0 … 7.
    property int currentIndex: value - 1
    // Draws a state without input, for the gallery: { index, state: hover | focus }.
    property var forceState: null

    signal chosen(int tone)

    // The names of the choices, in tone order.
    property var names: [qsTr("Blue"), qsTr("Orange"), qsTr("Green"), qsTr("Violet"),
        qsTr("Blue ring"), qsTr("Orange ring"), qsTr("Green ring"), qsTr("Violet ring")]

    function nameOf(tone) {
        const user = usedBy[tone]
        return user ? qsTr("%1, used by %2").arg(names[tone - 1]).arg(user) : names[tone - 1]
    }
    function choose(index) {
        currentIndex = index
        chosen(index + 1)
    }

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    padding: 0
    focusPolicy: Qt.TabFocus
    Accessible.role: Accessible.Grouping
    Accessible.name: label
    // The keyboard starts on the chosen mark each time the group gets the focus.
    onActiveFocusChanged: if (activeFocus) currentIndex = value - 1

    Keys.onPressed: event => {
        switch (event.key) {
        case Qt.Key_Left: currentIndex = Math.max(0, currentIndex - 1); break
        case Qt.Key_Right: currentIndex = Math.min(count - 1, currentIndex + 1); break
        case Qt.Key_Home: currentIndex = 0; break
        case Qt.Key_End: currentIndex = count - 1; break
        case Qt.Key_Space:
        case Qt.Key_Return:
        case Qt.Key_Enter: choose(currentIndex); break
        default: return
        }
        event.accepted = true
    }

    // .hb-swatches: wrap, gap 4px; .ed__sw: gap 8px.
    contentItem: Flow {
        spacing: root.circles ? Theme.space2 : Theme.space1

        Repeater {
            model: root.count
            // .hb-swatch: 32 px, radius-md, the 14 px mark centered.
            delegate: T.AbstractButton {
                id: swatch
                required property int index
                readonly property int tone: index + 1
                readonly property bool isChecked: root.value === tone
                readonly property bool showHover: hovered || (root.forceState?.index === index && root.forceState.state === "hover")
                readonly property bool showFocus: index === root.currentIndex
                    && (root.visualFocus || (root.forceState?.index === index && root.forceState.state === "focus"))

                implicitWidth: root.circles ? 28 : 32
                implicitHeight: root.circles ? 28 : 32
                hoverEnabled: true
                focusPolicy: Qt.NoFocus
                Accessible.role: Accessible.RadioButton
                Accessible.name: root.nameOf(tone)
                Accessible.checked: isChecked

                onClicked: {
                    root.forceActiveFocus(Qt.MouseFocusReason)
                    root.choose(index)
                }

                contentItem: Item {
                    AccountMark {
                        visible: !root.circles
                        anchors.centerIn: parent
                        tone: swatch.tone
                        dotSize: 14
                    }
                    Rectangle {
                        visible: !root.circles && swatch.isChecked
                        anchors.centerIn: parent
                        width: 22
                        height: 22
                        radius: 11
                        color: "transparent"
                        border.width: 2
                        border.color: Theme.fg
                    }
                }

                // .ed__swatch: the color as a circle; chosen, a 2 px gap and a 2 px fg ring.
                Rectangle {
                    visible: root.circles
                    anchors { fill: parent; margins: -4 }
                    radius: width / 2
                    color: "transparent"
                    border.width: swatch.isChecked ? 2 : 0
                    border.color: Theme.fg
                }
                Rectangle {
                    visible: root.circles
                    anchors.fill: parent
                    radius: width / 2
                    color: root.circles ? root.colors[swatch.index] : "transparent"
                    border.width: 0
                    opacity: swatch.showHover && !swatch.isChecked ? 0.85 : 1
                    FocusRing {
                        visible: swatch.showFocus
                        radius: width / 2
                    }
                }

                background: Rectangle {
                    visible: !root.circles
                    radius: Theme.radiusMd
                    color: swatch.showHover && !swatch.isChecked ? Theme.surfaceCardHover : "transparent"
                    StateFade on color { instant: () => swatch.showHover }

                    FocusRing {
                        visible: swatch.showFocus
                        radius: Theme.radiusMd
                    }
                }

                // "Green, used by Work. Picking it swaps the two." At once on keyboard focus.
                Tooltip {
                    readonly property bool focused: swatch.index === root.currentIndex && root.visualFocus
                    visible: focused || swatch.hovered
                    delay: focused || TooltipState.open > 0 ? 0 : Theme.timing.delayTooltip
                    text: root.usedBy[swatch.tone] ? qsTr("%1. Picking it swaps the two.").arg(root.nameOf(swatch.tone)) : root.nameOf(swatch.tone)
                }
            }
        }
    }
}
