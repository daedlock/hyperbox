import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// Settings: the section list in the sidebar
// column (sidebar.md S13) and the section's page (SettingsPages). Esc, Ctrl , or "Back to mail"
// goes back to the mail.
AppFrame {
    id: root

    // Islands: the section list on the chrome, the pages as one island.
    islands: Theme.islands && width >= Theme.widthMedium

    // QtCore Settings in Main.qml: { theme, density, motion } and { blockRemoteImages }.
    required property QtObject appearance
    required property QtObject privacy
    required property QtObject notifications
    required property QtObject desktop
    // UpdateFlow (Main.qml): Settings › About.
    required property QtObject updates
    // The theme engine's state (Main.qml); null in tests that drive Settings alone.
    property ThemeState themeState: null

    readonly property alias section: pages.section
    readonly property alias pages: pages

    // For tst_Settings.qml.
    readonly property alias nav: nav
    readonly property alias themeControl: pages.themeControl
    readonly property alias layoutControl: pages.layoutControl
    readonly property alias densityControl: pages.densityControl
    readonly property alias accountList: pages.accountList
    readonly property alias accountMenu: pages.accountMenu
    readonly property alias removeDialog: pages.removeDialog

    signal closed()
    signal themeEditRequested(var entry, bool copy)
    signal themeImportRequested(string source)
    // An account was added from Settings, with the calendars it connected.
    signal added(string name, var calendars)
    // "Open Outbox" in the remove dialog.
    signal openOutbox()
    // The bookings list in Calendar, from Settings › Booking.
    signal bookingRequested(string view)
    signal bookingBackToReply()
    signal bookingCompose(string text)
    signal bookingShareTimes()
    // Opens Settings › Booking at `page` ("setup", "editor" with `id`…); `reply`: the recipient
    // of the reply that started a setup.
    function openBooking(page, id = "", reply = "") {
        pages.openSection(qsTr("Booking"))
        pages.bookingPage.reply = reply
        pages.bookingPage.open(page, id)
    }

    // The keyboard starts on the current section. The mail's one-key shortcuts (E, J, R…) stay in
    // the hidden mail: a Shortcut does not follow its item's visibility, so Settings takes them.
    Component.onCompleted: nav.focusCurrent()
    Keys.onShortcutOverride: event => event.accepted = event.text >= " " && !(event.modifiers & (Qt.ControlModifier | Qt.AltModifier | Qt.MetaModifier))

    Shortcut {
        sequence: "Esc"
        enabled: root.visible && root.enabled && !pages.busy
        onActivated: root.closed()
    }

    SettingsNav {
        id: nav
        sections: pages.sections
        attention: BookingKit.paused ? { [qsTr("Booking")]: qsTr("Booking is paused") }
            : BookingKit.brokenConnection ? { [qsTr("Booking")]: qsTr("A calendar needs you to sign in again") } : ({})
        current: pages.section
        // updates.md: no mark on "About"; the rail's More dot is the one mark.
        onSectionActivated: name => pages.openSection(name)
        onBackClicked: root.closed()
    }

    SettingsPages {
        id: pages
        Layout.fillWidth: true
        Layout.fillHeight: true
        Layout.topMargin: root.islandGap
        Layout.bottomMargin: root.islandGap
        Layout.rightMargin: root.islandGap
        island: root.islands
        appearance: root.appearance
        privacy: root.privacy
        notifications: root.notifications
        desktop: root.desktop
        updates: root.updates
        themeState: root.themeState
        onThemeEditRequested: (entry, copy) => root.themeEditRequested(entry, copy)
        onThemeImportRequested: source => root.themeImportRequested(source)
        onAdded: (name, calendars) => root.added(name, calendars)
        onOpenOutbox: root.openOutbox()
        onBookingRequested: view => root.bookingRequested(view)
        onBookingBackToReply: root.bookingBackToReply()
        onBookingClosed: root.closed()
        onBookingCompose: text => root.bookingCompose(text)
        onBookingShareTimes: root.bookingShareTimes()
    }
}
