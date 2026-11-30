import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// A full page with the onboarding scene (artboards CalendarOnboard, MailOnboard: .ob): one
// centered column, 32 px from each side, that scrolls in a short window.
//     OnboardPage { Loader { sourceComponent: OnboardScene {} } OnboardWords {} Button {} }
// By default the column sits a little above the middle of the free space: 2 parts above, 3
// below, as CSS flex shares it (Qt's stretch factors would share only what is left after each
// gap's minimum). A page that keeps its column still between steps sets `columnTop` itself.
// `changeStep()` cross-fades the step under the scene (`step`: the words and what follows them):
// out over duration-fast (ease-exit), then `stepSwapped` (the page shows the new step), in over
// duration-base (ease-enter). The scene stays.
// `leave()` is the hand-off: the column fades out (200 ms, ease-exit) while the next page comes,
// and `faded` says it ended. The column stays faded: a page that shows again restores it.
Flickable {
    id: page

    default property alias content: column.data
    readonly property alias column: column
    property real columnWidth: 380
    property real columnTop: Math.max(Theme.space6, 0.4 * (height - column.implicitHeight))
    property Item step: null
    readonly property bool stepFading: stepFade.running
    readonly property bool leaving: leaveAnimation.running
    signal stepSwapped()
    signal faded()

    function changeStep() {
        stepFade.restart()
    }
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

    SequentialAnimation {
        id: stepFade
        NumberAnimation {
            target: page.step; property: "opacity"; to: 0; duration: Theme.fade(Theme.duration.fast)
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.exit
        }
        ScriptAction { script: page.stepSwapped() }
        NumberAnimation {
            target: page.step; property: "opacity"; to: 1; duration: Theme.fade(Theme.duration.base)
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
        }
    }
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
