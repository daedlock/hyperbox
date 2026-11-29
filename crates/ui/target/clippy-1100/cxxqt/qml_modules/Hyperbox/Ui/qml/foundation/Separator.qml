import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// A 1 px line in Theme.line, for a CSS border between two parts. In a ColumnLayout it is horizontal;
// set `vertical` for a line between columns.
Rectangle {
    property bool vertical: false

    implicitWidth: 1
    implicitHeight: 1
    Layout.fillWidth: !vertical
    Layout.fillHeight: vertical
    color: Theme.line
}
