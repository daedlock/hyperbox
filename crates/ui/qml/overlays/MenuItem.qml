import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// One action in a Menu, with its key: MenuItem { text: qsTr("Archive"); icon.name: "archive"; kbd: "E" }
// `danger` for a destructive action (last, after a separator). A person (the composer's recipient
// suggestions) sets `person` and shows their avatar instead of an icon, with the address as `hint`.
// A disabled item (`enabled: false`) stays reachable by the arrow keys; `reason` says why, in a
// tooltip 12 px to its right: at once when the keyboard reaches it, after delay-tooltip on hover.
// `checkable` items are choices: a check on the right in place of the key. `meta` is a value on
// the right ("Thu 08:00"), `account` a tone 1 … 8 that leads the row instead of an icon.
T.MenuItem {
    id: control

    // Space-separated keys, shown at the end of the row. In an open Menu, the key runs the item.
    property string kbd
    // Shown after the label in fg-subtle: an address, a folder's account.
    property string hint
    property string meta
    // A folder path keeps its leaf visible and reveals the full name when truncated.
    property bool pathLabel: false
    // A folder with unread mail (.hb-menu__item--unread): the label in weight 600.
    property bool unread: false
    property string reason
    property int account: 0
    property bool danger: false
    property bool person: false
    // The current item of a list whose focus stays in a field (the composer's suggestions).
    property bool active: false
    // Draws a state without input, for the gallery: hover | active | current.
    property string forceState: ""

    // The Menu's pointer is on this item (a disabled item gets no hover of its own).
    readonly property bool pointerOver: menu ? menu.pointerItem === control : hovered
    // The keyboard's current item: the palette's look, with the accent tick.
    readonly property bool keyCurrent: active || forceState === "current"
        || (highlighted && menu !== null && menu.keyboardCurrent)
    readonly property bool showHover: enabled && (hovered && !(menu?.pointerRests ?? false) || forceState === "hover")
    readonly property bool showActive: enabled && (down || forceState === "active")
    readonly property color foreground: !enabled ? Theme.fgDisabled : danger ? Theme.danger : Theme.fg

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    // .hb-menu__item: height 30px, padding 0 8px, gap 10px.
    leftPadding: 8
    rightPadding: 8
    topPadding: 0
    bottomPadding: 0
    spacing: 10
    hoverEnabled: true
    icon.width: 15
    icon.height: 15
    // Set here so the contract holds and is testable; Qt fills these only while a screen reader runs.
    Accessible.role: checkable ? Accessible.RadioButton : Accessible.MenuItem
    Accessible.name: text
    Accessible.description: [hint, !enabled ? reason : "", KeyLabel.text(kbd)].filter(s => s !== "").join(", ")

    // A pointer move makes this the current item, with the hover look.
    onHoveredChanged: if (hovered && menu) menu.pointed()

    contentItem: RowLayout {
        spacing: control.spacing

        Avatar {
            visible: control.person
            size: 20
            name: control.text
            // .hb-pop sets --surface-pressed to surface-raised-selected.
            color: Theme.surfaceRaisedSelected
        }
        // .hb-menu__lead: the account's mark centered in the 15 px column.
        Item {
            visible: !control.person && control.account > 0
            implicitWidth: 15
            implicitHeight: 15
            AccountMark {
                anchors.centerIn: parent
                tone: control.account
            }
        }
        // An item with no icon keeps the 15 px column, so labels line up.
        Icon {
            visible: !control.person && control.account === 0
            name: control.icon.name
            size: 15
            color: !control.enabled ? Theme.fgDisabled : control.danger ? Theme.danger : Theme.fgMuted
        }
        // .hb-menu__label: flex 1, min-width 0, one line with an ellipsis; the hint follows the
        // label inside it, 8 px after, and takes the rest of the row.
        RowLayout {
            Layout.fillWidth: true
            spacing: 8
            Label {
                id: itemLabel
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.maximumWidth: control.hint !== "" ? Math.ceil(implicitWidth) : Number.POSITIVE_INFINITY
                style: Theme.text.control
                font.weight: control.unread ? 600 : 400
                color: control.foreground
                elide: control.pathLabel ? Text.ElideLeft : Text.ElideRight
                text: control.text
            }
            Label {
                visible: control.hint !== ""
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                style: Theme.text.caption
                color: control.enabled ? Theme.fgSubtle : Theme.fgDisabled
                elide: Text.ElideRight
                text: control.hint
            }
        }
        // .hb-menu__meta: 12px, fg-subtle, tabular figures.
        Label {
            visible: control.meta !== ""
            style: Theme.text.caption
            font.features: { "tnum": 1 }
            color: control.enabled ? Theme.fgSubtle : Theme.fgDisabled
            text: control.meta
        }
        // .hb-menu__check: a 15 px column in place of the key.
        Item {
            visible: control.checkable
            implicitWidth: 15
            implicitHeight: 15
            Icon {
                visible: control.checked
                name: "check"
                size: 15
                color: control.enabled ? Theme.fg : Theme.fgDisabled
            }
        }
        // A submenu's item (a Menu inside a Menu): a chevron on the right (Insert booking link ›).
        Icon {
            visible: control.subMenu !== null
            name: "chevron-right"
            size: 14
            color: control.enabled ? Theme.fgMuted : Theme.fgDisabled
        }
        Kbd {
            visible: !control.checkable && control.kbd !== ""
            keys: control.kbd
            keyColor: Theme.surfaceRaisedHover
            textColor: control.enabled ? Theme.fgMuted : Theme.fgDisabled
        }
    }

    background: Rectangle {
        implicitHeight: 30
        radius: Theme.radiusMd
        // A disabled current item: surface-raised-hover and the tick (.hb-menu__item--disabled.--active).
        color: control.keyCurrent ? (control.enabled ? Theme.surfaceRaisedSelected : Theme.surfaceRaisedHover)
             : control.showActive ? Theme.surfaceRaisedSelected
             : control.showHover ? Theme.surfaceRaisedHover : "transparent"

        // .hb-menu__item--active::before: a 2 px accent tick, 8 px from the top and bottom.
        Rectangle {
            visible: control.keyCurrent
            anchors { left: parent.left; top: parent.top; bottom: parent.bottom; topMargin: 8; bottomMargin: 8 }
            width: 2
            radius: 1
            color: Theme.accentSolid
        }
    }

    // .hb-menu__reason: 12 px to the right of the item, centered on it. A popup in a disabled item
    // does not open, so it hangs on the menu's list, beside this item.
    Tooltip {
        id: reasonTip
        readonly property bool showPath: control.enabled && control.pathLabel && itemLabel.truncated
        readonly property bool byKeyboard: control.keyCurrent && (showPath || !control.enabled)
        parent: control.parent
        visible: (showPath || (!control.enabled && control.reason !== "")) && (byKeyboard || control.pointerOver)
        delay: byKeyboard || TooltipState.open > 0 ? 0 : Theme.timing.delayTooltip
        // A menu near the window's right edge shows it on its left (.hb-menu--flip).
        readonly property bool flip: control.mapToItem(null, control.width + Theme.space3 + width, 0).x > (control.Window.width - Theme.space2)
        x: flip ? control.x - width - Theme.space3 : control.x + control.width + Theme.space3
        y: control.y + Math.round((control.height - height) / 2)
        text: showPath ? control.text : control.reason
    }
    readonly property alias reasonTooltip: reasonTip
}
