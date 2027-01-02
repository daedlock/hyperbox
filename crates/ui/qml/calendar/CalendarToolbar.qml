import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The calendar toolbar: Today, previous and next, the range title, the scope chip, refresh, the
// view switch and search (artboard CalendarWeek). The title cross-fades when the range changes.
RowLayout {
    id: bar

    required property bool compact
    // The width of the whole page: the toolbar shows less on a narrow page.
    required property real pageWidth
    required property real gutter
    required property string viewMode
    required property date title
    required property date rangeStart
    property string titleMode: viewMode
    property string scopeName: ""
    property bool canRefresh: false
    property bool refreshing: false
    readonly property alias search: search
    readonly property alias backButton: back
    signal backRequested(int reason)
    signal todayRequested()
    signal stepRequested(int step)
    signal viewRequested(string mode)
    signal scopeCleared()
    signal refreshRequested()

    function weekNumber(value) {
        const thursday = new Date(value.getFullYear(), value.getMonth(), value.getDate() + (4 - value.getDay() + 7) % 7, 12)
        return 1 + Math.floor((Date.UTC(thursday.getFullYear(), thursday.getMonth(), thursday.getDate()) - Date.UTC(thursday.getFullYear(), 0, 1)) / (7 * 86400000))
    }

    // A docked sidebar and caption buttons can leave much less room than pageWidth.
    readonly property real available: parent ? parent.width - Layout.rightMargin : pageWidth
    readonly property bool tight: available < 600
    readonly property real room: available - Layout.leftMargin

    Layout.fillWidth: true
    Layout.fillHeight: false
    Layout.preferredHeight: 56
    Layout.leftMargin: compact || tight ? Theme.space2 : gutter
    // The toolbar runs to the window's top-right corner: the app's window buttons sit there, and
    // the last control keeps 8 px from them, as in the reader.
    Layout.rightMargin: WindowFrame.buttonsRoom > 0 ? WindowFrame.buttonsRoom + 8 : compact ? Theme.space2 : Theme.space4
    spacing: tight ? Theme.space1 / 2 : compact ? Theme.space1 : Theme.space2

    IconButton {
        id: back
        objectName: "calendarNavigationBack"
        visible: bar.compact
        icon.name: "chevron-left"; text: qsTr("Calendars")
        onClicked: bar.backRequested(visualFocus ? Qt.TabFocusReason : Qt.MouseFocusReason)
    }
    Button { size: "sm"; text: qsTr("Today"); onClicked: bar.todayRequested() }
    RowLayout {
        spacing: 0
        IconButton { text: qsTr("Previous") + " " + bar.viewMode; kbd: Keymap.hint("workspace.previous"); size: "sm"; icon.name: "chevron-left"; onClicked: bar.stepRequested(-1) }
        IconButton { text: qsTr("Next") + " " + bar.viewMode; kbd: Keymap.hint("workspace.next"); size: "sm"; icon.name: "chevron-right"; onClicked: bar.stepRequested(1) }
    }
    CrossFadeLabel {
        // Match CrossFadeLabel's rounded preferred width. A fractional pixel lost
        // to the maximum width is enough for Qt to elide the last letters.
        Layout.minimumWidth: Math.min(Math.ceil(implicitWidth), Theme.controlSm + Theme.space4)
        Layout.fillWidth: true
        Layout.maximumWidth: Math.ceil(implicitWidth)
        text: Format.locale.toString(bar.title, bar.titleMode === "day" ? "MMM d" : "MMMM")
        style: Theme.text.title
        elide: Text.ElideRight
    }
    CrossFadeLabel {
        visible: bar.pageWidth > 550 && bar.room >= (search.visible ? 740 : 610)
        text: bar.title.getFullYear()
        style: Theme.text.title
        fontWeight: Font.Normal
        color: Theme.fgMuted
    }
    CrossFadeLabel {
        // The dock and window buttons can leave a wide page with a narrow toolbar.
        visible: bar.pageWidth > 1120 && bar.room >= 850
        text: bar.titleMode === "week" ? qsTr("Week %1").arg(bar.weekNumber(bar.rangeStart)) : ""
        style: Theme.text.caption
        color: Theme.fgSubtle
    }
    // M6: the scope chip fades in and out; it keeps its name while it fades out.
    Button {
        id: chip
        // Give the title its natural width before spending spare room on a long address.
        Layout.preferredWidth: bar.tight ? Layout.minimumWidth : Math.min(implicitWidth, 160)
        Layout.fillWidth: true
        Layout.maximumWidth: Math.ceil(implicitWidth)
        Layout.minimumWidth: Math.min(implicitWidth, leftPadding + iconSize + rightPadding
                                      + (bar.tight ? 0 : spacing + Theme.controlSm))
        readonly property bool shown: bar.scopeName !== "" && bar.pageWidth >= 850
        visible: false
        size: "sm"; variant: "ghost"
        icon.name: "x"
        tooltip: qsTr("Show all calendars")
        onClicked: bar.scopeCleared()
        function follow() {
            chipFade.stop()
            if (shown) {
                text = bar.scopeName
                if (!visible) opacity = 0
                visible = true
            }
            chipFade.from = opacity
            chipFade.to = shown ? 1 : 0
            chipFade.start()
        }
        onShownChanged: follow()
        Connections {
            target: bar
            function onScopeNameChanged() { if (bar.scopeName) chip.text = bar.scopeName }
        }
        Component.onCompleted: { text = bar.scopeName; visible = shown }
        OpacityAnimator {
            id: chipFade
            target: chip
            duration: Theme.fade(Theme.duration.fast)
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.easing.standard
            onFinished: if (!chip.shown) chip.visible = false
        }
    }
    Item { Layout.fillWidth: true }
    IconButton {
        visible: bar.canRefresh
        enabled: !bar.refreshing
        size: "sm"; icon.name: "refresh"
        text: bar.refreshing ? qsTr("Getting events…") : qsTr("Refresh calendars")
        onClicked: bar.refreshRequested()
    }
    Segmented {
        objectName: "calendarViewMode"
        visible: !bar.compact || bar.pageWidth >= 600
        label: qsTr("Calendar view"); value: bar.viewMode
        options: [{value: "day", label: qsTr("Day")}, {value: "week", label: qsTr("Week")}, {value: "month", label: qsTr("Month")}]
        onActivated: mode => bar.viewRequested(mode)
    }
    SearchField {
        id: search
        kbd: Keymap.hint("workspace.search")
        Layout.fillWidth: true
        Layout.minimumWidth: 120
        Layout.maximumWidth: 160
        Layout.preferredWidth: 160
        visible: bar.pageWidth >= 1160
        placeholderText: qsTr("Search this view"); clearable: hasQuery
    }
}
