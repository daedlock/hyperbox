import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// A full page with the onboarding scene (artboards CalendarOnboard, MailOnboard: .ob): one
// centered column, 32 px from each side, that scrolls in a short window.
//     OnboardPage { Loader { sourceComponent: OnboardScene {} } OnboardWords {} Button {} }
// By default the column sits a little above the middle of the free space: 2 parts above, 3
// below, as CSS flex shares it (Qt's stretch factors would share only what is left after each
// gap's minimum). A page that keeps its column still between steps sets `columnTop` itself.
// `leave()` is the hand-off: the column fades out (200 ms, ease-exit) while the next page comes,
// and `faded` says it ended. The column stays faded: a page that shows again restores it.
Flickable {
    id: page

    default property alias content: column.data
    readonly property alias column: column
    property real columnWidth: 380
    property real columnTop: Math.max(Theme.space6, 0.4 * (height - column.implicitHeight))
    readonly property bool leaving: leaveAnimation.running
    signal faded()

    function leave() {
        leaveAnimation.start()
    }

    clip: true
    contentWidth: width
    contentHeight: Math.max(height, layout.implicitHeight)
    boundsBehavior: Flickable.StopAtBounds

    ColumnLayout {
        id: layout
        width: page.width
        height: page.contentHeight
        spacing: 0
        Item { Layout.preferredHeight: page.columnTop }
        ColumnLayout {
            id: column
            Layout.alignment: Qt.AlignHCenter
            Layout.leftMargin: 32
            Layout.rightMargin: 32
            Layout.maximumWidth: page.columnWidth
            spacing: 0
        }
        Item { Layout.fillHeight: true; Layout.minimumHeight: Theme.space6 }
    }
    WheelScroller { flickable: page; enabled: page.contentHeight > page.height }

    ParallelAnimation {
        id: leaveAnimation
        NumberAnimation {
            target: column; property: "opacity"; to: 0; duration: 200 * Theme.motionScale
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit
        }
        NumberAnimation {
            target: column; property: "scale"; to: 0.98; duration: 200 * Theme.motionScale
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit
        }
        onFinished: page.faded()
    }
}
