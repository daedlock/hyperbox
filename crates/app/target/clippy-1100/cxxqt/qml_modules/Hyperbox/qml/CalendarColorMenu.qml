import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The color of one calendar (HB-201, design-system page CalendarColorMenu). It opens from "Color"
// in the calendar menu, in the place of that menu: the server's color, the account color, or one
// of twelve hues. The choice is kept on this computer only; Hyperbox does not send it.
// Up and Down move between the two rows and the hue grid; in the grid Left and Right move by cell.
// Enter, Space or a click chooses and closes; Esc closes. The opener gives the focus back.
T.Popup {
    id: menu

    property string calendarName
    // "Google"; empty when the app does not know the provider's name.
    property string provider
    // The swatch of the server's color; empty when the server sends none (no row then).
    property string server
    // The bar color of the calendar's account shade.
    property color accountColor
    // The bar colors of the twelve hues, in the order of `names`.
    property var picks: []
    // The stored choice: null (none), "account", or the index of a hue (-1: a color not listed).
    property var pick: null
    signal colorChosen(string choice)

    readonly property var names: [qsTr("Red"), qsTr("Orange"), qsTr("Amber"), qsTr("Yellow"), qsTr("Lime"), qsTr("Green"),
        qsTr("Teal"), qsTr("Cyan"), qsTr("Blue"), qsTr("Indigo"), qsTr("Violet"), qsTr("Pink")]
    // The checked place: "server", "account" or a hue index as a string.
    readonly property string checked: pick === null || pick === undefined ? (server ? "server" : "account") : String(pick)
    // The keyboard's place, the same forms as `checked`.
    property string current: checked
    property bool keyboard: false

    function choose(choice) {
        colorChosen(choice)
        close()
    }
    function move(key) {
        const rows = server ? ["server", "account"] : ["account"]
        const at = rows.indexOf(current)
        const hue = at < 0 ? Number(current) : -1
        switch (key) {
        case Qt.Key_Down:
            if (at >= 0) current = at + 1 < rows.length ? rows[at + 1] : "0"
            else if (hue < 6) current = String(hue + 6)
            break
        case Qt.Key_Up:
            if (at > 0) current = rows[at - 1]
            else if (hue >= 6) current = String(hue - 6)
            else if (hue >= 0) current = rows[rows.length - 1]
            break
        case Qt.Key_Left:
            if (hue > 0) current = String(hue - 1)
            break
        case Qt.Key_Right:
            if (hue >= 0 && hue < 11) current = String(hue + 1)
            break
        default:
            return false
        }
        keyboard = true
        return true
    }

    // .hb-calcolor: the menu surface, 200 px wide, padding 4px.
    implicitWidth: 200
    implicitHeight: contentItem.implicitHeight + topPadding + bottomPadding
    padding: 4
    margins: Theme.space1
    focus: true
    closePolicy: T.Popup.CloseOnEscape | T.Popup.CloseOnPressOutside
    onAboutToShow: {
        keyboard = false
        current = checked
    }

    component Row: T.AbstractButton {
        id: row
        required property string choice
        property color swatch
        readonly property bool isCurrent: menu.keyboard && menu.current === choice
        Layout.fillWidth: true
        implicitHeight: 30
        leftPadding: 8; rightPadding: 8
        hoverEnabled: true
        focusPolicy: Qt.NoFocus
        Accessible.role: Accessible.RadioButton
        Accessible.name: text
        Accessible.checked: menu.checked === choice
        onHoveredChanged: if (hovered) { menu.keyboard = false; menu.current = choice }
        onClicked: menu.choose(choice)
        contentItem: RowLayout {
            spacing: 10
            Item {
                implicitWidth: 15; implicitHeight: 15
                Rectangle { anchors.centerIn: parent; width: 12; height: 12; radius: Theme.radiusXs; color: row.swatch }
            }
            Label { Layout.fillWidth: true; text: row.text; style: Theme.text.control; color: Theme.fg; elide: Text.ElideRight }
            Icon { name: "check"; size: 15; color: Theme.fg; opacity: menu.checked === row.choice ? 1 : 0 }
        }
        background: Rectangle {
            radius: Theme.radiusMd
            color: row.down || row.isCurrent ? Theme.surfaceRaisedSelected : row.hovered ? Theme.surfaceRaisedHover : "transparent"
        }
    }

    contentItem: ColumnLayout {
        spacing: 0
        focus: true
        Keys.onPressed: event => {
            if (menu.move(event.key)) event.accepted = true
            else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                menu.choose(menu.current)
                event.accepted = true
            }
        }
        MenuText { Layout.fillWidth: true; text: qsTr("Color of %1").arg(menu.calendarName) }
        Row {
            visible: menu.server !== ""
            objectName: "calendarColorServer"
            choice: "server"; swatch: menu.server || "transparent"
            text: menu.provider ? qsTr("%1’s color").arg(menu.provider) : qsTr("Server’s color")
        }
        Row {
            objectName: "calendarColorAccount"
            choice: "account"; swatch: menu.accountColor
            text: qsTr("Account color")
        }
        MenuSeparator { Layout.fillWidth: true }
        // .hb-calcolor__grid: six columns, gap 2px, padding 4px.
        GridLayout {
            Layout.fillWidth: true
            Layout.margins: 4
            columns: 6; rowSpacing: 2; columnSpacing: 2
            Accessible.role: Accessible.Grouping
            Accessible.name: qsTr("Pick a color")
            Repeater {
                model: menu.picks
                delegate: T.AbstractButton {
                    id: cell
                    required property int index
                    required property var modelData
                    readonly property string choice: String(index)
                    readonly property bool picked: menu.checked === choice
                    readonly property bool isCurrent: menu.keyboard && menu.current === choice
                    objectName: "calendarColorPick" + index
                    Layout.fillWidth: true
                    implicitHeight: 28
                    hoverEnabled: true
                    focusPolicy: Qt.NoFocus
                    text: menu.names[index]
                    Accessible.role: Accessible.RadioButton
                    Accessible.name: text
                    Accessible.checked: picked
                    onHoveredChanged: if (hovered) { menu.keyboard = false; menu.current = choice }
                    onClicked: menu.choose(choice)
                    contentItem: Item {
                        // The picked hue: a 2px surface-raised gap and a 1.5px fg ring.
                        Rectangle {
                            visible: cell.picked
                            anchors.centerIn: parent
                            width: 23; height: 23; radius: Theme.radiusXs + 3.5
                            color: Theme.surfaceRaised
                            border.width: 1.5; border.color: Theme.fg
                        }
                        Rectangle { anchors.centerIn: parent; width: 16; height: 16; radius: Theme.radiusXs; color: cell.modelData }
                    }
                    background: Rectangle {
                        radius: Theme.radiusMd
                        color: cell.hovered || cell.isCurrent ? Theme.surfaceRaisedHover : "transparent"
                    }
                    Tooltip { text: cell.text; visible: cell.hovered || cell.isCurrent; delay: cell.isCurrent ? 0 : Theme.timing.delayTooltip }
                }
            }
        }
        MenuText { Layout.fillWidth: true; note: true; text: qsTr("Saved on this computer only.") }
    }

    background: Surface {
        level: Theme.shadow.popover
        radius: Theme.radiusLg
        color: Theme.surfaceRaised
        transformOrigin: Item.TopLeft
    }
    enter: Transition {
        PopIn { target: menu.background }
        PopIn { target: menu.contentItem; restY: menu.topPadding }
    }
    exit: Transition {
        PopOut { target: menu.background }
        PopOut { target: menu.contentItem }
    }
}
