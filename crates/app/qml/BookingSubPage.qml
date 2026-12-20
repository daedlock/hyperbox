import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// A page under Settings › Booking (hours, calendars, your page): "‹ Booking" (Esc), the title,
// the form, and the unsaved bar of the event type editor while there are changes.
FocusScope {
    id: root
    property string title
    property bool dirty: false
    property bool busy: false
    property bool canSave: true
    default property alias content: body.data
    signal back()
    signal save()

    Keys.onEscapePressed: if (!dirty) root.back()
    KeyAction { action: "booking.save"; enabled: root.visible && root.dirty && root.canSave; onActivated: root.save() }

    SettingsPage {
        id: settingsPage
        anchors { left: parent.left; right: parent.right; top: parent.top; bottom: footer.visible ? footer.top : parent.bottom }
        // BookingSettingsPage draws the ground, with the island's corners.
        color: "transparent"
        title: root.title
        back: qsTr("Booking")
        backName: "bookingSubPageBack"
        backKbd: "Esc"
        onBackClicked: root.back()
        ColumnLayout { id: body; Layout.fillWidth: true; spacing: 0 }
    }
    ActionFooter {
        id: footer
        visible: root.dirty
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        mark: "warn"
        note: qsTr("Unsaved changes")
        Button { objectName: "bookingSubPageDiscard"; variant: "ghost"; text: qsTr("Discard"); onClicked: root.back() }
        Button { objectName: "bookingSubPageSave"; variant: "primary"; kbd: Keymap.hint("booking.save"); text: qsTr("Save"); enabled: root.canSave; loading: root.busy; loadingLabel: qsTr("Saving…"); onClicked: root.save() }
    }
}
