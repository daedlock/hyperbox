import QtQuick
import QtQuick.Layouts
import QtQuick.Templates as T
import Hyperbox.Ui

// One header line of the ComposeSheet: a 64 px label, the value, an optional trailing part, and an
// error line under the value.
//     ComposeField { label: qsTr("Subject"); labelFor: subject; T.TextField { id: subject } }
T.Control {
    id: root

    property string label
    property int labelWidth: 64
    // A click on the label focuses this item, as an HTML <label for>.
    property Item labelFor: null
    property string error
    default property alias content: value.data
    property alias trailing: trailingRow.data
    property alias below: lowerRow.data
    property bool showBelow: false

    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    // .hb-sheet__field: min-height 42px with its 1 px bottom border, padding 8px 16px.
    leftPadding: 16
    rightPadding: 16
    topPadding: 8
    bottomPadding: 9

    background: Item {
        implicitHeight: 42
        Rectangle {
            anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
            height: 1
            color: Theme.line
        }
    }

    // grid-template-columns: 64px minmax(0, 1fr) auto; the error spans the last two columns.
    contentItem: GridLayout {
        columns: 3
        columnSpacing: 0
        rowSpacing: 0

        Label {
            Layout.row: 0
            Layout.column: 0
            Layout.minimumWidth: root.labelWidth
            Layout.preferredWidth: root.labelWidth
            Layout.maximumWidth: root.labelWidth
            style: Theme.text.row
            color: Theme.fgSubtle
            text: root.label
            TapHandler { onTapped: root.labelFor?.forceActiveFocus(Qt.MouseFocusReason) }
        }
        // .hb-sheet__value: gap 6px. It takes the free width even when its content does not grow
        // (a layout's maximum is otherwise its children's).
        RowLayout {
            id: value
            Layout.row: 0
            Layout.column: 1
            Layout.fillWidth: true
            Layout.minimumWidth: 0
            Layout.maximumWidth: Number.POSITIVE_INFINITY
            spacing: 6
        }
        Row {
            id: trailingRow
            Layout.row: 0
            Layout.column: 2
        }
        // .hb-field-error: padding-top 4px.
        Label {
            visible: root.error !== ""
            Layout.row: 1
            Layout.column: 1
            Layout.columnSpan: 2
            Layout.fillWidth: true
            topPadding: 4
            style: Theme.text.caption
            color: Theme.danger
            wrapMode: Text.Wrap
            text: root.error
            Accessible.role: Accessible.AlertMessage
        }
        RowLayout {
            id: lowerRow
            Layout.row: 2
            Layout.column: 0
            Layout.columnSpan: 3
            Layout.alignment: Qt.AlignRight
            Layout.topMargin: 8
            visible: root.showBelow
            spacing: 0
        }
    }
}
