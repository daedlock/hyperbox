import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// One theme in the picker (artboard ThemePicker): one row with a dot in the theme's own colors (its
// window ground and its accent), the name, and the check when it is in use. The … button shows on
// hover and focus (a right click opens the same menu); where a theme comes from shows in the
// tooltip. A short result ("Saved") takes the check's place for a while; a deleted theme shows Undo
// there.
T.AbstractButton {
    id: root

    property string name
    // Where the theme comes from ("Mocha · Latte", "From KDE"): the tooltip.
    property string origin
    // A short result at the end of the row for a while ("Saved", "Copied to the clipboard").
    property string result
    property var colors: ({})
    property bool selected: false
    property bool deleted: false
    property bool unavailable: false
    // The theme's own single colors fail AAA.
    property bool below: false
    property bool showMore: true
    property bool menuOpen: false
    property string forceState: ""

    readonly property alias moreButton: more
    signal moreClicked()
    signal undoClicked()

    readonly property bool _hovered: (hovered || forceState === "hover") && !unavailable && !deleted
    readonly property bool _moreShown: showMore && !deleted && !unavailable && (_hovered || visualFocus || more.activeFocus || menuOpen)

    // A deleted row stays enabled, or its Undo link would be dead: it takes no focus, and the page
    // ignores its clicks.
    focusPolicy: deleted ? Qt.NoFocus : Qt.StrongFocus
    hoverEnabled: true
    implicitWidth: 168
    implicitHeight: 36
    leftPadding: 10
    rightPadding: 6
    Accessible.role: Accessible.RadioButton
    Accessible.checkable: true
    Accessible.checked: selected
    Accessible.name: name
    Accessible.description: below ? qsTr("Below AAA") : origin

    readonly property string tooltip: unavailable ? qsTr("Hyperbox found no desktop colors. Choose a color scheme in your desktop settings.")
                                      : below ? qsTr("%1. Some colors are below AAA (7:1)").arg(origin)
                                      : origin
    // Made on the first hover or focus, as IconButton's: the picker makes many rows at once.
    readonly property bool _tipWanted: (hovered || visualFocus) && !deleted && !more.hovered && tooltip !== ""
    property bool _tipMade: false
    on_TipWantedChanged: if (_tipWanted) _tipMade = true
    Loader {
        active: root._tipMade
        sourceComponent: Tooltip {
            parent: root
            delay: TooltipState.open > 0 ? 0 : Theme.timing.delayTooltip
            visible: root._tipWanted
            text: root.tooltip
            y: root.height + Theme.space2
        }
    }

    TapHandler {
        acceptedButtons: Qt.RightButton
        enabled: root.showMore && !root.deleted && !root.unavailable
        onTapped: root.moreClicked()
    }

    background: Rectangle {
        radius: Theme.radiusMd
        color: root.down && !root.deleted ? Theme.surfacePressed : root._hovered ? Theme.surfaceHover : "transparent"
        border.width: root.selected ? 1.5 : 1
        border.color: root.selected ? Theme.fg : Theme.line
        FocusRing { radius: Theme.radiusMd; visible: root.visualFocus || root.forceState === "focus" }
    }

    contentItem: RowLayout {
        spacing: 8
        // The theme at a glance: its window ground with its accent in the middle.
        Rectangle {
            Layout.preferredWidth: 18
            Layout.preferredHeight: 18
            radius: 9
            opacity: root.deleted ? 0.4 : 1
            color: root.unavailable ? "transparent" : (root.colors.canvas ?? Theme.canvas)
            border.width: 1
            border.color: root.unavailable ? Theme.lineStrong : (root.colors.lineStrong ?? Theme.lineStrong)
            Rectangle {
                anchors.centerIn: parent
                width: 8; height: 8; radius: 4
                color: root.unavailable ? Theme.lineStrong : (root.colors.accentSolid ?? Theme.accentSolid)
            }
        }
        Label {
            Layout.fillWidth: true
            style: Theme.text.row
            color: root.unavailable || root.deleted ? Theme.fgMuted : Theme.fg
            elide: Text.ElideRight
            text: root.name
        }
        Icon { visible: root.below && !root.deleted; name: "alert"; size: 12; color: Theme.warning }
        Label {
            visible: root.result !== "" && !root.deleted
            style: Theme.text.caption
            color: Theme.fgMuted
            text: root.result
        }
        Icon { visible: root.selected && root.result === "" && !root._moreShown; name: "check"; size: 14; color: Theme.fg }
        TextLink {
            visible: root.deleted
            text: qsTr("Undo")
            onClicked: root.undoClicked()
        }
        IconButton {
            id: more
            visible: root._moreShown
            size: "sm"
            icon.name: "more"
            text: qsTr("Options for %1").arg(root.name)
            forceState: root.menuOpen ? "active" : ""
            onClicked: root.moreClicked()
        }
    }
}
