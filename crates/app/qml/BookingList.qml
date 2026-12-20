import QtCore
import QtQuick
import QtQuick.Dialogs
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// Calendar › Bookings, in place of the week (booking.md H-5; artboards BookAppBookings,
// BookAppBookingsEmpty): Upcoming, Needs your OK, Past and Canceled, with search, a filter by
// event type and Export as CSV; the list by day and the chosen booking beside it. ‹ or Esc goes
// back to the week. While the service cannot be reached it shows the saved bookings.
FocusScope {
    id: root
    objectName: "bookingList"
    // The booking to show at once (a notification's click), and the action it starts with.
    property string openId: ""
    property string openAction: ""
    signal closed()
    signal message(string text, string icon)
    signal shareLinkCopied()

    property string view: "upcoming"
    property string eventType: ""
    property var rows: BookingKit.bookings(view)
    property bool offline: false
    property string selected: openId
    readonly property var current: rows.find(b => b.id === selected) ?? rows[0] ?? null
    readonly property bool hasPending: BookingKit.bookings("pending").length > 0 || view === "pending"
    Keys.onEscapePressed: root.closed()
    Component.onCompleted: { reload(); Qt.callLater(() => backButton.forceActiveFocus()) }
    onOpenIdChanged: if (openId) { selected = openId; detailCall.run("booking", { id: openId }) }

    function reload() {
        list.run("bookings", { view: view, q: search.text.trim(), eventType: eventType })
    }
    onViewChanged: { rows = BookingKit.bookings(view); reload() }
    onEventTypeChanged: reload()
    Timer { id: searchLater; interval: 250; onTriggered: root.reload() }
    BookingCall {
        id: list
        onDone: answer => {
            // "Needs your OK" shows the pending bookings in Upcoming too, as the artboard does.
            root.rows = root.view === "upcoming" && !search.text && !root.eventType
                ? answer.bookings.concat(BookingKit.bookings("pending")).sort((a, b) => a.start.localeCompare(b.start))
                : answer.bookings
            root.offline = answer.offline
        }
        onFailed: text => root.message(text, "alert")
    }
    BookingCall {
        id: detailCall
        onDone: booking => { if (!root.rows.some(b => b.id === booking.id)) root.rows = [booking].concat(root.rows) }
    }
    Connections {
        target: Booking
        // The copy changed (a new booking, an action): read the list again.
        function onSnapshotJsonChanged() { reloadLater.restart() }
    }
    Timer { id: reloadLater; interval: 300; onTriggered: root.reload() }
    BookingCall {
        id: exportCall
        onDone: answer => root.message(qsTr("Saved %1").arg(answer.path.split("/").pop()), "check")
        onFailed: text => root.message(text, "alert")
    }
    FileDialog {
        id: exportFile
        fileMode: FileDialog.SaveFile
        defaultSuffix: "csv"
        nameFilters: [qsTr("CSV files (*.csv)")]
        currentFolder: StandardPaths.writableLocation(StandardPaths.DownloadLocation)
        selectedFile: currentFolder + "/" + qsTr("bookings-%1.csv").arg(root.view)
        onAccepted: exportCall.run("exportCsv", { view: root.view, file: String(selectedFile) })
    }

    // "Tomorrow · Friday, November 13"
    function dayTitle(iso) {
        const d = new Date(iso), today = BookingKit.today
        const days = Math.round((new Date(d.getFullYear(), d.getMonth(), d.getDate()) - new Date(today.getFullYear(), today.getMonth(), today.getDate())) / 86400000)
        const long = BookingKit.dayLong(iso)
        return days === 0 ? qsTr("Today · %1").arg(long) : days === 1 ? qsTr("Tomorrow · %1").arg(long) : long
    }
    readonly property var groups: {
        const out = []
        for (const b of rows) {
            const title = dayTitle(b.start)
            const last = out[out.length - 1]
            if (last && last.title === title) last.rows.push(b)
            else out.push({ title: title, rows: [b] })
        }
        return out
    }

    Rectangle { anchors.fill: parent; color: Theme.pageGround }
    ColumnLayout {
        anchors.fill: parent
        spacing: 0
        // .bkl__head: 56 px.
        RowLayout {
            Layout.fillWidth: true
            Layout.preferredHeight: 56
            Layout.leftMargin: 12
            Layout.rightMargin: 12
            spacing: 12
            IconButton {
                id: backButton
                objectName: "bookingListBack"
                size: "sm"; icon.name: "chevron-left"; kbd: "Esc"
                text: qsTr("Back to the week")
                onClicked: root.closed()
            }
            Label { Layout.rightMargin: 8; style: Theme.text.title; text: qsTr("Bookings"); Accessible.role: Accessible.Heading }
            Segmented {
                objectName: "bookingViews"
                label: qsTr("Show")
                options: [{ value: "upcoming", label: qsTr("Upcoming") }].concat(root.hasPending ? [{ value: "pending", label: qsTr("Needs your OK") }] : [])
                    .concat([{ value: "past", label: qsTr("Past") }, { value: "canceled", label: qsTr("Canceled") }])
                value: root.view
                onActivated: v => root.view = v
            }
            Item { Layout.fillWidth: true }
            // In a narrow window (1280 px with the sidebar) the search and the filter give up width
            // before anything leaves the header. A layout shrinks only an item that fills.
            SearchField {
                id: search
                objectName: "bookingSearch"
                Layout.fillWidth: true
                Layout.maximumWidth: 220
                Layout.minimumWidth: 96
                placeholderText: qsTr("Search name or email")
                onTextChanged: searchLater.restart()
            }
            Select {
                objectName: "bookingTypeFilter"
                Layout.fillWidth: true
                Layout.maximumWidth: implicitWidth
                Layout.minimumWidth: 100
                variant: "inline"
                label: qsTr("Event type")
                options: [{ value: "", label: qsTr("All event types") }].concat(BookingKit.eventTypes.map(t => ({ value: t.id, label: t.title })))
                value: root.eventType
                onActivated: v => root.eventType = v
            }
            IconButton {
                objectName: "bookingExport"
                icon.name: "download"
                text: qsTr("Export as CSV")
                onClicked: exportFile.open()
            }
        }
        Separator { Layout.fillWidth: true }
        // The list and the chosen booking, or the empty state.
        Item {
            Layout.fillWidth: true
            Layout.fillHeight: true
            EmptyState {
                objectName: "bookingListEmpty"
                visible: root.rows.length === 0
                anchors.centerIn: parent
                icon: "calendar"
                title: ({ upcoming: qsTr("No upcoming bookings"), pending: qsTr("Nothing waits for your OK"), past: qsTr("No past bookings"), canceled: qsTr("No canceled bookings") })[root.view]
                body: search.text ? qsTr("No booking matches “%1”.").arg(search.text) : qsTr("Share your link, and new bookings show here.")
                actions: [{ label: qsTr("Copy link"), icon: "copy", primary: true }]
                onActionClicked: { BookingKit.copy(BookingKit.url); root.shareLinkCopied() }
            }
            RowLayout {
                visible: root.rows.length > 0
                anchors.fill: parent
                spacing: 0
                // .bkl__list: 400 px, a line on the right.
                ListView {
                    id: listView
                    objectName: "bookingRows"
                    Layout.preferredWidth: 400
                    Layout.fillHeight: true
                    clip: true
                    model: root.groups
                    topMargin: 4
                    bottomMargin: 16
                    boundsBehavior: Flickable.StopAtBounds
                    WheelScroller { flickable: listView }
                    delegate: ColumnLayout {
                        id: group
                        required property var modelData
                        width: listView.width - 16
                        x: 8
                        spacing: 0
                        Label {
                            Layout.leftMargin: 12
                            Layout.topMargin: 16
                            Layout.bottomMargin: 6
                            style: Theme.text.labelSm
                            color: Theme.fgSubtle
                            text: group.modelData.title
                        }
                        Repeater {
                            model: group.modelData.rows
                            // .bkl__row: the time and length, the event type's bar, who and what.
                            delegate: ListRow {
                                id: row
                                required property var modelData
                                objectName: "bookingRow"
                                Layout.fillWidth: true
                                onCard: false
                                radius: Theme.radiusMd
                                chevron: false
                                minimumHeight: 56
                                gap: 12
                                leftPadding: 12
                                rightPadding: 12
                                topPadding: 0
                                bottomPadding: 0
                                titleStyle: Theme.text.label
                                titleLineHeight: 18
                                selected: root.current?.id === modelData.id
                                text: modelData.name
                                meta: [modelData.eventType.title, modelData.location?.label ?? ""].filter(s => s).join(" · ")
                                onClicked: root.selected = modelData.id
                                leading: [RowLayout {
                                    spacing: 12
                                    height: 56
                                    ColumnLayout {
                                        Layout.preferredWidth: 64
                                        spacing: 0
                                        Label { style: Theme.text.label; lineHeight: Theme.px(18); font.features: { "tnum": 1 }; text: BookingKit.time(row.modelData.start) }
                                        Label { style: Theme.text.caption; color: Theme.fgSubtle; text: qsTr("%1 min").arg(Math.round((Date.parse(row.modelData.end) - Date.parse(row.modelData.start)) / 60000)) }
                                    }
                                    Rectangle {
                                        Layout.fillHeight: true
                                        Layout.topMargin: 10
                                        Layout.bottomMargin: 10
                                        implicitWidth: 3
                                        radius: 2
                                        color: BookingKit.color(BookingKit.eventType(row.modelData.eventTypeId)?.config.color ?? 1)
                                    }
                                }]
                                trailing: [Badge { visible: row.modelData.status === "pending"; tone: "accent"; text: qsTr("Needs your OK") }]
                            }
                        }
                    }
                }
                Rectangle { Layout.fillHeight: true; implicitWidth: 1; color: Theme.line }
                // .bkl__detail: padding 28px 40px.
                Flickable {
                    id: detailScroll
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    contentWidth: width
                    contentHeight: detail.implicitHeight + 56
                    boundsBehavior: Flickable.StopAtBounds
                    WheelScroller { flickable: detailScroll }
                    BookingDetail {
                        id: detail
                        anchors { left: parent.left; top: parent.top; leftMargin: 40; topMargin: 28 }
                        width: Math.min(560, detailScroll.width - 80)
                        booking: root.current
                        startAction: root.current?.id === root.openId ? root.openAction : ""
                        onMessage: (text, icon) => root.message(text, icon)
                    }
                }
            }
        }
    }
}
