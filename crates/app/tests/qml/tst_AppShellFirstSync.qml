// env: HYPERBOX_DEMO_STATE=slow
// env: QSG_USE_SIMPLE_ANIMATION_DRIVER=1
import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The first load: the demo's first sync answers after
// 1.5 s. The list shows skeleton rows after delay-skeleton and account progress in the footer, the reader says
// mail is on its way, then the rows replace the skeleton with a crossfade and the newest thread
// opens (artboards FirstSync, ImapFirstSync; LoadingEmptyKit).
Item {
    id: test
    readonly property bool busy: driver.busy

    readonly property var list: shell.listPane

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }

    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    // The crossfade runs at full motion here (captures run at motion scale 0).
    Component.onCompleted: Theme.motionScale = 1

    // The handover, read when it happens. An animator sets the opacity only at its end, so the
    // in-between values cannot be read, and the wall clock cannot time it either: the offscreen
    // window has no vsync, so Qt's animation driver steps a display frame per rendered frame and
    // the render thread draws hundreds of them while the GUI thread makes the first rows (140 ms
    // of motion took 2 ms). The env line above puts both threads on the wall clock; the measure
    // is a reference animator half the crossfade long, started with the rows: it ends while the
    // skeleton still shows, so the skeleton stayed past half the crossfade.
    property real rowsAt: 0
    property bool skeletonAtRows: false
    property bool halfwayWithSkeleton: false
    property real skeletonGoneAt: 0
    Rectangle {
        id: reference
        width: 1
        height: 1
        OpacityAnimator {
            id: halfway
            target: reference
            from: 1
            to: 0
            duration: Theme.duration.base * Theme.motionScale / 2
            easing.type: Easing.BezierSpline
            easing.bezierCurve: Theme.easing.standard
            onFinished: test.halfwayWithSkeleton = test.list.showsSkeleton
        }
    }
    Connections {
        target: test.list.listView
        function onCountChanged() {
            if (test.rowsAt === 0 && test.list.listView.count > 0) {
                test.rowsAt = Date.now()
                test.skeletonAtRows = test.list.showsSkeleton
                halfway.start()
            }
        }
    }
    Connections {
        target: test.list
        function onShowsSkeletonChanged() {
            if (!test.list.showsSkeleton && test.rowsAt > 0 && test.skeletonGoneAt === 0)
                test.skeletonGoneAt = Date.now()
        }
    }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "skeleton rows show in a first load", until: () => test.list.showsSkeleton,
              then: () => {
                  check(shell.threads.threadCount === 0, "no thread yet")
                  check(test.list.syncActivities.some(a => a.name === "Gmail" && a.detail.length > 0), "footer names the working account and operation")
                  check(shell.banner.parent.height === 0, "no routine sync banner or empty strip below Search")
                  check(test.list.footerStart === "Syncing…", "the footer says Syncing…, got " + test.list.footerStart)
                  check(!shell.banner.visible, "no offline banner")
                  check(!test.list.listView.children.some(c => c.item && c.item.title !== undefined), "no empty state during the first load")
                  const pick = shell.pickPane.children[0]
                  check(shell.pickPane.visible && pick.title === "Pick a thread"
                      && pick.body === "Mail shows up in the list as it downloads, newest first.", "the reader says mail is on its way")
              } },
            { what: "the crossfade ends", until: () => shell.threads.threadCount > 0 && !test.list.showsSkeleton && test.list.listView.contentItem.opacity === 1,
              // The skeleton was still there when the rows came, and it faded out while they faded in:
              // it stayed past half the crossfade.
              then: () => check(test.skeletonAtRows && test.halfwayWithSkeleton,
                                "the skeleton hands over with a crossfade, not at once; skeleton at the rows " + test.skeletonAtRows
                                + ", at half the crossfade " + test.halfwayWithSkeleton
                                + ", gone after " + (test.skeletonGoneAt - test.rowsAt) + " ms of wall time") },
            { what: "the newest thread opens after the sync", until: () => shell.thread !== null && MailService.status === "Synced just now",
              then: () => {
                  check(!test.list.syncActivities.length, "idle footer has no spinner or activity")
                  check(!shell.pickPane.visible, "the reader shows the thread")
              } },
        ]
    }
}
