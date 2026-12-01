import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// One theme in the picker (artboard ThemePicker): its preview in the version on show, its name with
// the check when it is in use, and a subtitle that says where it comes from. A short result
// ("Copied to the clipboard", "Saved") takes the subtitle's place for a while; a theme whose own
// single colors fail AAA says "Below AAA" with Fix colors. The … button opens the card's menu; a
// deleted theme stays faded with Undo in that place.
T.AbstractButton {
    id: root

    property string name
    property string subtitle
    // "" | "warn" (Below AAA) | "result" (a short result in place of the subtitle)
    property string subtitleKind: ""
    property var colors: ({})
    property bool selected: false
    property bool deleted: false
    property bool unavailable: false
    property bool showMore: true
    property bool showFix: false
    property bool menuOpen: false
    property string forceState: ""

    readonly property alias moreButton: more
    signal moreClicked()
    signal undoClicked()
    signal fixClicked()

    readonly property bool _hovered: (hovered || forceState === "hover") && !unavailable && !deleted

    // A deleted card stays enabled, or its Undo button would be dead: it takes no focus, and the
    // page ignores its clicks.
    focusPolicy: deleted ? Qt.NoFocus : Qt.StrongFocus
    hoverEnabled: true
    implicitWidth: 200
    implicitHeight: content.implicitHeight + 8
    Accessible.role: Accessible.RadioButton
    Accessible.checkable: true
    Accessible.checked: selected
    Accessible.name: name
    Accessible.description: subtitle

    background: Surface {
        level: root.selected ? null : Theme.shadow.card
        radius: Theme.radiusLg
        color: root.down && !root.deleted ? Theme.surfaceCardPressed : root._hovered ? Theme.surfaceCardHover : Theme.surfaceCard
        // In use: a 1.5 px ring in fg in place of the card shadow.
        Rectangle {
            anchors.fill: parent
            visible: root.selected
            radius: Theme.radiusLg
            color: "transparent"
            border.width: 1.5
            border.color: Theme.fg
        }
        FocusRing { anchors.fill: parent; radius: Theme.radiusLg; visible: root.visualFocus || root.forceState === "focus" }
    }

    contentItem: ColumnLayout {
        id: content
        spacing: 0
        opacity: root.deleted ? 0.3 : 1
        ThemeMini {
            Layout.fillWidth: true
            Layout.margins: 4
            Layout.bottomMargin: 0
            colors: root.colors
            outline: root.unavailable
        }
        RowLayout {
            Layout.fillWidth: true
            Layout.minimumHeight: 44
            Layout.leftMargin: 12
            Layout.rightMargin: 6
            spacing: 6
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 0
                RowLayout {
                    spacing: 6
                    Label {
                        Layout.fillWidth: true
                        style: Theme.text.label
                        color: root.unavailable || root.deleted ? Theme.fgMuted : Theme.fg
                        elide: Text.ElideRight
                        text: root.name
                    }
                    Icon { visible: root.selected; name: "check"; size: 14; color: Theme.fg }
                }
                RowLayout {
                    spacing: 4
                    Icon { visible: root.subtitleKind === "warn"; name: "alert"; size: 12; color: Theme.warning }
                    Label {
                        Layout.fillWidth: !root.showFix
                        style: Theme.text.caption
                        color: root.subtitleKind === "warn" ? Theme.warning : root.unavailable ? Theme.fgSubtle : Theme.fgMuted
                        elide: Text.ElideRight
                        text: root.subtitle + (root.showFix ? " ·" : "")
                    }
                    TextLink {
                        visible: root.showFix
                        Layout.fillWidth: true
                        text: qsTr("Fix colors")
                        onClicked: root.fixClicked()
                    }
                }
            }
            Button {
                visible: root.deleted
                size: "sm"
                icon.name: "undo"
                text: qsTr("Undo")
                onClicked: root.undoClicked()
            }
            IconButton {
                id: more
                visible: root.showMore && !root.deleted && !root.unavailable
                size: "sm"
                icon.name: "more"
                text: qsTr("Options for %1").arg(root.name)
                forceState: root.menuOpen ? "active" : ""
                onClicked: root.moreClicked()
            }
        }
    }
}
