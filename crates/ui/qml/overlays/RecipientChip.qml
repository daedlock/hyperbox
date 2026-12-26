import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// A recipient in the composer's To field: RecipientChip { name: "Lina Haddad"; onRemoveClicked: … }
// Hover, or `selected` (Backspace in the empty field, or Send on an invalid address), shows the
// remove button. An invalid address has a danger outline and always shows it.
// An address outside the person's domains (`external`, Settings › Compose) has its name and a
// 1 px ring in warning, and says so in its tooltip.
// An event guest (EventCreate artboard) always shows its remove button: `removeAlwaysVisible`.
// A guest that cannot be removed (the organizer) sets `removable: false`.
T.Control {
    id: control

    property string name
    // The address behind the name. The person's own alias has its mark, and the real address in
    // the tooltip.
    property string email
    readonly property var alias: AliasBook.find(email)
    property bool invalid: false
    property bool external: false
    property bool selected: false
    property bool removable: true
    property bool removeAlwaysVisible: false

    signal removeClicked()

    readonly property bool showHover: hovered && !removeAlwaysVisible || selected
    readonly property bool showRemove: removable && (showHover || invalid || removeAlwaysVisible)

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    // .hb-recipient: height 24px, padding 0 8px, gap 4px; hovered, padding-right 4px.
    leftPadding: 8
    // An event chip shows its x all the time, so a selection changes only the fill.
    rightPadding: showRemove && showHover && !removeAlwaysVisible ? 4 : 8
    topPadding: 0
    bottomPadding: 0
    spacing: 4
    hoverEnabled: true
    Accessible.role: Accessible.StaticText
    Accessible.name: invalid ? qsTr("%1, not a valid address").arg(name)
        : external ? qsTr("%1, outside your domains").arg(name)
        : alias ? qsTr("%1, %2").arg(name).arg(about) : name
    // The chip shows a name, or the address itself.
    readonly property string about: name === email ? AliasBook.about(alias) : AliasBook.full(alias)
    Accessible.selected: selected

    background: Rectangle {
        implicitHeight: 24
        radius: height / 2
        // --invalid: no fill, a 1 px danger ring inside.
        color: control.invalid ? "transparent" : control.showHover ? Theme.surfaceRaisedSelected : Theme.surfaceSelected
        border.width: control.invalid || control.external ? 1 : 0
        border.color: control.invalid ? Theme.danger : Theme.warning
    }

    contentItem: RowLayout {
        spacing: control.spacing

        Icon {
            visible: control.alias !== null
            name: "alias"
            size: 14
            color: Theme.fgMuted
        }
        Label {
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            elide: Text.ElideRight
            style: Theme.text.labelSm
            color: control.invalid ? Theme.danger : control.external ? Theme.warning : Theme.fg
            text: control.name
        }
        // .hb-recipient__x: 16 px, round; an 11 px x with a 2.25 stroke. Backspace removes a chip
        // from the keyboard, so the button takes no focus.
        T.Button {
            id: remove
            visible: control.showRemove
            implicitWidth: 16
            implicitHeight: 16
            padding: 0
            hoverEnabled: true
            focusPolicy: Qt.NoFocus
            text: qsTr("Remove %1").arg(control.name)
            Accessible.role: Accessible.Button
            Accessible.name: text
            onClicked: control.removeClicked()

            background: Rectangle {
                radius: width / 2
                color: remove.hovered ? Theme.surfaceRaisedSelected : "transparent"
            }
            contentItem: Item {
                Icon {
                    anchors.centerIn: parent
                    name: "x"
                    size: 11
                    stroke: 2.25
                    color: !remove.enabled ? Theme.fgDisabled : remove.hovered ? Theme.fg : Theme.fgMuted
                }
            }
            Tooltip {
                visible: remove.hovered
                text: remove.text
            }
        }
    }

    Tooltip {
        visible: text !== "" && control.hovered && !remove.hovered
        text: control.invalid ? qsTr("Not a valid address") : control.external ? qsTr("Outside your domains") : control.about
    }
}
