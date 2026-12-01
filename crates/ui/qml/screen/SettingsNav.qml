import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// The section list of Settings in the sidebar column: "Back to mail" (Esc) at the top, then the
// sections, each with its icon.
//     SettingsNav { sections: [qsTr("General"), qsTr("Appearance")]; icons: ({ [qsTr("General")]: "sliders" })
//                   current: qsTr("General"); onSectionActivated: name => page = name }
// One Tab stop: Tab lands on the current section; Up, Down, Home and End move the focus; Enter or
// Space opens the focused section. A click opens a section at once.
// The current section has a pill (the selected fill and a 2 px bar) that slides to a new section
// over duration-push (ease-standard); the labels swap weight when the pill is about 90% of the
// way. Reduced motion: the pill jumps.
T.Pane {
    id: root

    property var sections: []
    // Section name to its icon name.
    property var icons: ({})
    property string current
    // A section that needs the person: its name to what it needs ("Booking is paused"). It shows
    // a warning mark, with the text in its tooltip and accessible description.
    property var attention: ({})
    // The section whose label is bold: `current`, once the pill has nearly arrived.
    property string shown: current
    readonly property alias pill: pill

    signal sectionActivated(string name)
    signal backClicked()

    // Gives the keyboard focus to the current section.
    function focusCurrent() {
        moveFocus(Math.max(0, sections.indexOf(current)))
    }
    function moveFocus(index) {
        const item = items.itemAt(Math.max(0, Math.min(items.count - 1, index)))
        if (item) item.forceActiveFocus(Qt.TabFocusReason)
    }

    onCurrentChanged: {
        if (Theme.motionScale === 0) shown = current
        else labelSwap.restart()
    }
    Timer {
        id: labelSwap
        // ease-standard puts the pill at about 90% of its way here.
        interval: Math.round(Theme.duration.push * 0.56 * Theme.motionScale)
        onTriggered: root.shown = root.current
    }

    // .hb-settingsnav: sidebar-width, padding 0 8px 20px, a line on the right (chrome, no line on islands).
    Layout.fillHeight: true
    Layout.preferredWidth: Theme.sidebarWidth
    Layout.minimumWidth: Theme.sidebarWidth
    Layout.maximumWidth: Theme.sidebarWidth
    topPadding: 0
    bottomPadding: 20
    leftPadding: 8
    rightPadding: Theme.islands ? 8 : 9
    Accessible.role: Accessible.PageTabList
    Accessible.name: qsTr("Settings")

    background: Rectangle {
        color: Theme.navGround
        Separator {
            visible: !Theme.islands
            vertical: true
            anchors { top: parent.top; bottom: parent.bottom; right: parent.right }
        }
    }

    contentItem: ColumnLayout {
        opacity: Theme.navOpacity
        spacing: 0

        // .hb-settingsnav__back: padding 12px 2px 0. The chevron sits in the icon column and the
        // label on the section labels' edge.
        Button {
            Layout.leftMargin: 2
            Layout.topMargin: 12
            variant: "ghost"
            onNav: true
            size: "sm"
            leading: true
            spacing: 10
            icon.name: "chevron-left"
            text: qsTr("Back to mail")
            kbd: "Esc"
            onClicked: root.backClicked()
        }

        // .hb-settingsnav__head: min-height 20px, padding 14px 10px, margin-bottom 4px.
        Label {
            Layout.fillWidth: true
            Layout.leftMargin: 10
            Layout.rightMargin: 10
            Layout.topMargin: 14
            Layout.bottomMargin: 18
            style: Theme.text.heading
            color: Theme.fg
            text: qsTr("Settings")
        }

        Item {
            id: list
            Layout.fillWidth: true
            implicitHeight: column.implicitHeight

            // The current section's pill: the selected fill and a 2 px bar, 4 px inside it.
            Rectangle {
                id: pill
                // Reads `count`, so the binding runs again when the Repeater makes its items.
                readonly property Item target: items.count > 0 ? items.itemAt(Math.max(0, root.sections.indexOf(root.current))) : null
                visible: root.sections.indexOf(root.current) >= 0 && target !== null
                width: list.width
                height: 30
                y: target ? target.y : 0
                radius: Theme.radiusMd
                color: Theme.navSelected
                Behavior on y {
                    enabled: Theme.motionScale > 0 && root.visible
                    NumberAnimation {
                        duration: Theme.duration.push * Theme.motionScale
                        easing.type: Easing.BezierSpline
                        easing.bezierCurve: Theme.easing.standard
                    }
                }
                Rectangle {
                    x: 4
                    anchors.verticalCenter: parent.verticalCenter
                    width: 2
                    height: 16
                    radius: 1
                    color: Theme.fg
                }
            }

            Column {
                id: column
                width: parent.width
                spacing: 2

                Repeater {
                    id: items
                    model: root.sections
                    delegate: T.Button {
                        id: item
                        required property string modelData
                        required property int index
                        readonly property bool current: root.current === modelData
                        readonly property bool bold: root.shown === modelData
                        readonly property bool showHover: hovered
                        readonly property bool showActive: down

                        width: column.width
                        implicitHeight: 30
                        // .hb-folders__item: padding 0 10px.
                        leftPadding: 10
                        rightPadding: 10
                        hoverEnabled: true
                        text: modelData
                        // One Tab stop: the current section.
                        focusPolicy: current || activeFocus ? Qt.StrongFocus : Qt.ClickFocus
                        Accessible.role: Accessible.PageTab
                        Accessible.name: text
                        Accessible.description: root.attention[modelData] ?? ""
                        Accessible.selected: current

                        onClicked: root.sectionActivated(modelData)
                        Keys.onPressed: event => {
                            if (event.key === Qt.Key_Up) root.moveFocus(index - 1)
                            else if (event.key === Qt.Key_Down) root.moveFocus(index + 1)
                            else if (event.key === Qt.Key_Home) root.moveFocus(0)
                            else if (event.key === Qt.Key_End) root.moveFocus(items.count - 1)
                            else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) root.sectionActivated(modelData)
                            else return
                            event.accepted = true
                        }

                        contentItem: RowLayout {
                            spacing: 10
                            Icon {
                                name: root.icons[item.modelData] ?? ""
                                visible: name !== ""
                                size: 15
                                color: item.bold || item.showHover ? Theme.fg : Theme.fgMuted
                            }
                            Label {
                                Layout.fillWidth: true
                                verticalAlignment: Text.AlignVCenter
                                style: Theme.text.row
                                font.weight: item.bold ? 600 : 400
                                color: item.bold || item.showHover ? Theme.fg : Theme.fgMuted
                                elide: Text.ElideRight
                                text: item.text
                            }
                            Icon {
                                visible: !!root.attention[item.modelData]
                                name: "alert"
                                size: 14
                                color: Theme.warning
                                HoverHandler { id: markHover }
                                // A popup makes its parts when it is made: only for a mark that shows.
                                Loader {
                                    anchors.fill: parent
                                    active: parent.visible
                                    sourceComponent: Tooltip { visible: markHover.hovered; text: root.attention[item.modelData] ?? "" }
                                }
                            }
                        }

                        // Pressed over hover; the current fill is the pill. Hover: instant in, eased out.
                        background: Rectangle {
                            radius: Theme.radiusMd
                            color: item.showActive ? Theme.navPressed : item.showHover && !item.current ? Theme.navHover : "transparent"
                            StateFade on color { instant: () => item.showHover || item.showActive }
                            // The focus ring inside the row, so it never touches the pill next to it.
                            Rectangle {
                                anchors.fill: parent
                                visible: item.visualFocus
                                radius: Theme.radiusMd
                                color: "transparent"
                                border.width: 2
                                border.color: Theme.accentSolid
                            }
                        }
                    }
                }
            }
        }

        Item { Layout.fillHeight: true }
    }
}
