import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// .bk-grid (artboards BookAppSetupLink … BookAppSetupHours, BookAppDone): the form in a 320 px
// column and, 32 px to its right, a drawing with its label over it ("Your week"), as wide as the
// rest of the page. The setup, "Your link is ready" and the pages of Settings › Booking (hours,
// calendars, your page) use it, so each page has the same columns. On a page too narrow for both,
// the drawing goes under the form, never narrower than `drawingMinimum` beside it, and the form
// fills the page (the compact artboards' one column), so its rows (an account's address, the
// link) are not cut at 320 px.
//     BookingGrid { label: qsTr("Your week"); form: [BookingHoursStep { … }]; drawing: [BookingWeek { Layout.fillWidth: true }] }
GridLayout {
    id: root
    property string label
    // Items on the right of the label (the time zone, "On").
    property alias labelExtras: extras.data
    property alias form: formColumn.data
    property alias drawing: drawingColumn.data
    property real drawingMinimum: 352
    readonly property bool stacked: width < 320 + columnSpacing + drawingMinimum

    columns: stacked ? 1 : 2
    columnSpacing: 32
    rowSpacing: 32

    // A fixed column (ADR 0003: min = preferred = max); stacked, the page's width.
    ColumnLayout {
        id: formColumn
        Layout.fillWidth: root.stacked
        Layout.preferredWidth: 320
        Layout.minimumWidth: 320
        Layout.maximumWidth: root.stacked ? Number.POSITIVE_INFINITY : 320
        Layout.alignment: Qt.AlignTop
        spacing: 0
    }
    ColumnLayout {
        Layout.fillWidth: true
        Layout.minimumWidth: root.drawingMinimum
        Layout.alignment: Qt.AlignTop
        spacing: 0
        // .bk-aside__label: 500 12px/24px fg-subtle, 8 px above the drawing.
        RowLayout {
            Layout.fillWidth: true
            Layout.bottomMargin: 8
            Label { Layout.fillWidth: true; style: Theme.text.labelSm; lineHeight: Theme.px(24); color: Theme.fgSubtle; text: root.label }
            RowLayout { id: extras; visible: children.length > 0 }
        }
        ColumnLayout { id: drawingColumn; Layout.fillWidth: true; spacing: 0 }
    }
}
