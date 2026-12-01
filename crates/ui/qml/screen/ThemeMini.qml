import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// A theme at a glance: a small window drawn in the theme's own colors (artboard ThemePicker): the
// sidebar with three account dots, the list with the selected and an unread row, the reader with a
// card, a link and a button. `colors` is one version of a theme as `Theme.qml` reads it (camelCase
// token names); `outline` draws only the lines (the Desktop card when the desktop gives no colors).
Rectangle {
    id: root

    property var colors: ({})
    property bool outline: false

    readonly property color _line: outline ? Theme.lineStrong : (colors.line ?? Theme.line)
    function tone(name, fallback) { return outline ? "transparent" : (colors[name] ?? fallback) }
    function ink(name) { return outline ? Theme.lineStrong : (colors[name] ?? Theme.fgSubtle) }

    implicitWidth: 200
    implicitHeight: 104
    radius: Theme.radiusMd
    color: tone("canvas", Theme.canvas)
    border.width: 1
    border.color: _line
    clip: true

    component Bar: Rectangle {
        property real share: 1
        Layout.preferredWidth: parent ? parent.width * share : 0
        Layout.preferredHeight: 4
        radius: 2
    }

    RowLayout {
        anchors.fill: parent
        anchors.margins: 1
        spacing: 0

        // Sidebar.
        Rectangle {
            Layout.fillHeight: true
            Layout.preferredWidth: parent.width * 0.22
            color: root.tone("surface", Theme.surface)
            ColumnLayout {
                anchors { fill: parent; margins: 7; topMargin: 9 }
                spacing: 5
                Repeater {
                    model: [[1, 0.7], [2, 0.55], [3, 0.62]]
                    RowLayout {
                        required property var modelData
                        Layout.fillWidth: true
                        spacing: 4
                        Rectangle {
                            Layout.preferredWidth: 5
                            Layout.preferredHeight: 5
                            radius: 2.5
                            color: root.outline ? Theme.lineStrong : root.colors["acct" + modelData[0]] ?? Theme.acct1
                        }
                        Rectangle {
                            Layout.preferredWidth: 22 * modelData[1]
                            Layout.preferredHeight: 4
                            radius: 2
                            color: root.ink("fgSubtle")
                            opacity: root.outline ? 1 : 0.55
                        }
                    }
                }
                Item { Layout.fillHeight: true }
            }
            Rectangle { anchors { right: parent.right; top: parent.top; bottom: parent.bottom } width: 1; color: root._line }
        }

        // List.
        Rectangle {
            Layout.fillHeight: true
            Layout.preferredWidth: parent.width * 0.34
            color: root.tone("surface", Theme.surface)
            ColumnLayout {
                anchors { fill: parent; margins: 5; topMargin: 7 }
                spacing: 3
                Repeater {
                    model: [{ selected: true, unread: false, a: 0.62, b: 0.86 },
                            { selected: false, unread: true, a: 0.48, b: 0.74 },
                            { selected: false, unread: false, a: 0.56, b: 0.8 }]
                    Rectangle {
                        required property var modelData
                        Layout.fillWidth: true
                        Layout.preferredHeight: 19
                        radius: 3
                        color: modelData.selected ? root.tone("surfaceSelected", Theme.surfaceSelected) : "transparent"
                        Rectangle {
                            visible: modelData.unread
                            x: 2; y: 5; width: 5; height: 5; radius: 2.5
                            color: root.outline ? Theme.lineStrong : root.colors.accent ?? Theme.accent
                        }
                        Column {
                            x: 9; y: 4; spacing: 3
                            Rectangle { width: (parent.parent.width - 13) * modelData.a; height: 4; radius: 2; color: modelData.selected || modelData.unread ? root.ink("fg") : root.ink("fgSubtle"); opacity: modelData.selected || modelData.unread || root.outline ? 1 : 0.55 }
                            Rectangle { width: (parent.parent.width - 13) * modelData.b; height: 4; radius: 2; color: root.ink("fgSubtle"); opacity: root.outline ? 1 : 0.55 }
                        }
                    }
                }
                Item { Layout.fillHeight: true }
            }
            Rectangle { anchors { right: parent.right; top: parent.top; bottom: parent.bottom } width: 1; color: root._line }
        }

        // Reader.
        Item {
            Layout.fillHeight: true
            Layout.fillWidth: true
            ColumnLayout {
                anchors { fill: parent; margins: 9 }
                spacing: 6
                Rectangle { Layout.preferredWidth: parent.width * 0.58; Layout.preferredHeight: 5; radius: 2; color: root.ink("fg") }
                Rectangle {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 36
                    radius: 4
                    color: root.tone("surfaceCard", Theme.surfaceCard)
                    border.width: root.outline ? 1 : 0
                    border.color: Theme.line
                    Column {
                        anchors { fill: parent; margins: 7 }
                        spacing: 4
                        Rectangle { width: parent.width * 0.92; height: 4; radius: 2; color: root.ink("fgSubtle"); opacity: root.outline ? 1 : 0.55 }
                        Rectangle { width: parent.width * 0.76; height: 4; radius: 2; color: root.ink("fgSubtle"); opacity: root.outline ? 1 : 0.55 }
                        Rectangle { width: parent.width * 0.46; height: 5; radius: 2; color: root.outline ? Theme.lineStrong : root.colors.accent ?? Theme.accent }
                    }
                }
                Rectangle { Layout.preferredWidth: parent.width * 0.3; Layout.preferredHeight: 9; radius: 3; color: root.outline ? Theme.lineStrong : root.colors.primary ?? Theme.primary }
                Item { Layout.fillHeight: true }
            }
        }
    }
}
