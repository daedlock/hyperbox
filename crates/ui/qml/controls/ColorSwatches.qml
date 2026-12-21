import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// The account colors to pick from (.hb-swatches, the account page's Color row): the twelve
// colors as 16 px dots in the order of their hues (AccountMark README); a color another account
// has shows that account's icon or letter (`usedMarks`). The chosen color has a 2 px fg ring
// around it, 2 px out; keyboard focus is an accent ring around that. With `colors`, each choice is
// a 28 px circle of that color, the chosen one ringed (.ed__swatch, an event type's color in the
// booking editor):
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
    // The account's tone, 1 … 12.
    property int value: 1
    // The other accounts' names by tone: { 2: "Fastmail" }.
    property var usedBy: ({})
    // Their marks by tone: { 2: { iconPath, letter } }.
    property var usedMarks: ({})
    // The circles' colors, in tone order; empty for the account marks.
    property list<color> colors
    readonly property bool circles: colors.length > 0
    // The account colors in the picker's order, by hue: Red, Orange, Amber, Yellow, Green, Teal,
    // Blue, Violet, Magenta, Pink, Brown, Graphite.
    readonly property var order: [5, 2, 6, 3, 7, 8, 1, 9, 4, 10, 11, 12]
    // How many choices: the colors, or one per circle color.
    readonly property int count: circles ? colors.length : order.length
    function toneAt(index) { return circles ? index + 1 : order[index] }
    function indexOf(tone) { return circles ? tone - 1 : Math.max(0, order.indexOf(tone)) }
    // The swatch with the keyboard.
    property int currentIndex: indexOf(value)
    // Draws a state without input, for the gallery: { index, state: hover | focus }.
    property var forceState: null

    signal chosen(int tone)

    // The names of the choices, in tone order (the names CalendarColorMenu gives the same hues).
    property var names: [qsTr("Blue"), qsTr("Orange"), qsTr("Yellow"), qsTr("Magenta"),
        qsTr("Red"), qsTr("Amber"), qsTr("Green"), qsTr("Teal"), qsTr("Violet"), qsTr("Pink"),
        qsTr("Brown"), qsTr("Graphite")]

    function nameOf(tone) {
        const user = usedBy[tone]
        return user ? qsTr("%1, used by %2").arg(names[tone - 1]).arg(user) : names[tone - 1]
    }
    function choose(index) {
        currentIndex = index
        chosen(toneAt(index))
    }

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    padding: 0
    focusPolicy: Qt.TabFocus
    Accessible.role: Accessible.Grouping
    Accessible.name: label
    // The keyboard starts on the chosen mark each time the group gets the focus.
    onActiveFocusChanged: if (activeFocus) currentIndex = indexOf(value)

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
                readonly property int tone: root.toneAt(index)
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
                    readonly property var used: root.usedMarks[swatch.tone] ?? null
                    // The dot; a color in use carries its account's icon or letter in the ground's color.
                    Rectangle {
                        id: dot
                        objectName: "dot"
                        visible: !root.circles
                        anchors.centerIn: parent
                        width: 16
                        height: 16
                        radius: 8
                        color: Theme.accountColor(swatch.tone)
                        Icon {
                            visible: parent.parent.used !== null && (parent.parent.used.iconPath ?? "") !== ""
                            anchors.centerIn: parent
                            path: parent.parent.used?.iconPath ?? ""
                            size: 10
                            stroke: 2.5
                            color: Theme.surfaceCard
                        }
                        DiscLetter {
                            objectName: "letter"
                            visible: parent.parent.used !== null && (parent.parent.used.iconPath ?? "") === ""
                            font.pixelSize: Theme.px(9)
                            color: Theme.surfaceCard
                            text: parent.parent.used?.letter ?? ""
                        }
                    }
                    // The rings take the dot's box with margins, so they share its center: a ring
                    // of an odd size, centered on its own, was rounded half a pixel to one side.
                    Rectangle {
                        objectName: "ring"
                        visible: !root.circles && swatch.isChecked
                        anchors { fill: dot; margins: -4 }
                        radius: width / 2
                        color: "transparent"
                        border.width: 1.5
                        border.color: Theme.fg
                    }
                    // Keyboard focus: an accent ring 2 px outside the dot, or outside the picked ring.
                    Rectangle {
                        visible: !root.circles && swatch.showFocus
                        anchors { fill: dot; margins: swatch.isChecked ? -8 : -4 }
                        radius: width / 2
                        color: "transparent"
                        border.width: 2
                        border.color: Theme.accentSolid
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
                }

                // "Green, used by Work. Picking it swaps the two." At once on keyboard focus.
                Tooltip {
                    readonly property bool focused: swatch.index === root.currentIndex && root.visualFocus
                    visible: focused || swatch.hovered
                    delay: focused || TooltipState.open > 0 ? 0 : Theme.timing.delayTooltip
                    text: root.usedBy[swatch.tone] ? qsTr("%1. Choosing it swaps the colors.").arg(root.nameOf(swatch.tone)) : root.nameOf(swatch.tone)
                }
            }
        }
    }
}
