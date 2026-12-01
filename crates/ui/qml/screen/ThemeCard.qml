import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// One theme in the picker (artboard ThemePicker): a small swatch in the theme's own colors and its
// name. The theme in use has a ring in fg. The … button shows on hover and focus (a right click opens
// the same menu); where a theme comes from shows in its tooltip. A second line shows only for a
// state: a short result ("Saved"), "Below AAA" with Fix colors on the theme in use, or Undo after a
// delete.
T.AbstractButton {
    id: root

    property string name
    // Where the theme comes from ("Mocha · Latte", "From KDE"): the tooltip.
    property string origin
    // A short result in the second line for a while ("Saved", "Copied to the clipboard").
    property string result
    property var colors: ({})
    property bool selected: false
    property bool deleted: false
    property bool unavailable: false
    // The theme's own single colors fail AAA.
    property bool below: false
    property bool showMore: true
    // The swatch's height. The picker gives every tile the same one: half of a tile's width,
    // rounded once, so the names line up.
    property real swatchHeight: Math.round(width * 0.5)
    property bool menuOpen: false
    property string forceState: ""

    readonly property alias moreButton: more
    signal moreClicked()
    signal undoClicked()
    signal fixClicked()

    readonly property bool _hovered: (hovered || forceState === "hover") && !unavailable && !deleted
    readonly property bool _moreShown: showMore && !deleted && !unavailable && (_hovered || visualFocus || more.activeFocus || menuOpen)
    readonly property string _second: deleted ? qsTr("Deleted") : result !== "" ? result : below && selected ? qsTr("Below AAA") : ""

    // A deleted card stays enabled, or its Undo link would be dead: it takes no focus, and the page
    // ignores its clicks.
    focusPolicy: deleted ? Qt.NoFocus : Qt.StrongFocus
    hoverEnabled: true
    implicitWidth: 136
    implicitHeight: content.implicitHeight
    Accessible.role: Accessible.RadioButton
    Accessible.checkable: true
    Accessible.checked: selected
    Accessible.name: name
    Accessible.description: below ? qsTr("Below AAA") : origin

    readonly property string tooltip: unavailable ? qsTr("Hyperbox found no desktop colors. Choose a color scheme in your desktop settings.")
                                      : below ? qsTr("%1. Some colors are below AAA (7:1)").arg(origin)
                                      : origin
    // Made on the first hover or focus, as IconButton's: the picker makes many tiles at once.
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

    background: null
    contentItem: ColumnLayout {
        id: content
        spacing: 6

        // The swatch, with the in-use ring 2 px outside it.
        Item {
            Layout.fillWidth: true
            Layout.preferredHeight: root.swatchHeight
            opacity: root.deleted ? 0.4 : 1
            Rectangle {
                anchors { fill: parent; margins: -3 }
                radius: Theme.radiusMd + 3
                color: "transparent"
                border.width: 1.5
                border.color: root.selected ? Theme.fg : root._hovered ? Theme.lineStrong : "transparent"
            }
            FocusRing { anchors { fill: parent; margins: -3 } radius: Theme.radiusMd + 3; visible: root.visualFocus || root.forceState === "focus" }
            Swatch { anchors.fill: parent; colors: root.colors; outline: root.unavailable }
        }

        RowLayout {
            Layout.fillWidth: true
            Layout.preferredHeight: 20
            spacing: 4
            Label {
                Layout.fillWidth: true
                style: Theme.text.caption
                color: root.unavailable || root.deleted ? Theme.fgMuted : Theme.fg
                elide: Text.ElideRight
                text: root.name
            }
            Icon { visible: root.below && !root.deleted; name: "alert"; size: 12; color: Theme.warning }
            IconButton {
                id: more
                // Kept in the row while hidden, so the name does not move on hover.
                opacity: root._moreShown ? 1 : 0
                enabled: root.showMore && !root.deleted && !root.unavailable
                Layout.preferredWidth: 20
                Layout.preferredHeight: 20
                size: "sm"
                icon.name: "more"
                text: qsTr("Options for %1").arg(root.name)
                forceState: root.menuOpen ? "active" : ""
                onClicked: root.moreClicked()
            }
        }

        RowLayout {
            visible: root._second !== ""
            Layout.fillWidth: true
            Layout.topMargin: -4
            spacing: 4
            Label {
                style: Theme.text.caption
                color: root.below && root.result === "" && !root.deleted ? Theme.warning : Theme.fgMuted
                elide: Text.ElideRight
                Layout.maximumWidth: root.width - (link.visible ? link.implicitWidth + 4 : 0)
                text: root._second
            }
            TextLink {
                id: link
                visible: root.deleted || (root.below && root.selected && root.result === "")
                text: root.deleted ? qsTr("Undo") : qsTr("Fix colors")
                onClicked: root.deleted ? root.undoClicked() : root.fixClicked()
            }
            Item { Layout.fillWidth: true }
        }
    }

    // The theme at a glance: the window ground, the sidebar with three account dots, a title and a
    // text line, and the accent as an unread dot and a button.
    component Swatch: Rectangle {
        id: swatch
        property var colors: ({})
        property bool outline: false
        function tone(name, fallback) { return outline ? "transparent" : (colors[name] ?? fallback) }
        function ink(name, fallback) { return outline ? Theme.lineStrong : (colors[name] ?? fallback) }
        radius: Theme.radiusMd
        color: tone("canvas", Theme.canvas)
        border.width: 1
        border.color: outline ? Theme.lineStrong : (colors.line ?? Theme.line)
        clip: true
        RowLayout {
            anchors { fill: parent; margins: 1 }
            spacing: 0
            Rectangle {
                Layout.fillHeight: true
                Layout.preferredWidth: parent.width * 0.26
                color: swatch.tone("surface", Theme.surface)
                Column {
                    anchors { left: parent.left; top: parent.top; leftMargin: 7; topMargin: 8 }
                    spacing: 5
                    Repeater {
                        model: 3
                        Rectangle {
                            required property int index
                            width: 5; height: 5; radius: 2.5
                            color: swatch.ink("acct" + (index + 1), Theme.acct1)
                        }
                    }
                }
            }
            Item {
                Layout.fillHeight: true
                Layout.fillWidth: true
                Column {
                    anchors { fill: parent; margins: 8 }
                    spacing: 5
                    Row {
                        spacing: 4
                        Rectangle { width: 5; height: 5; radius: 2.5; anchors.verticalCenter: parent.verticalCenter; color: swatch.ink("accent", Theme.accent) }
                        Rectangle { width: (parent.parent.width - 9) * 0.62; height: 4; radius: 2; color: swatch.ink("fg", Theme.fg) }
                    }
                    Rectangle { width: parent.width * 0.86; height: 4; radius: 2; color: swatch.ink("fgSubtle", Theme.fgSubtle); opacity: swatch.outline ? 1 : 0.6 }
                    Rectangle { width: parent.width * 0.7; height: 4; radius: 2; color: swatch.ink("fgSubtle", Theme.fgSubtle); opacity: swatch.outline ? 1 : 0.6 }
                }
                Rectangle {
                    anchors { right: parent.right; bottom: parent.bottom; margins: 8 }
                    width: parent.width * 0.32; height: 9; radius: 3
                    color: swatch.ink("accentSolid", Theme.accentSolid)
                }
            }
        }
    }
}
