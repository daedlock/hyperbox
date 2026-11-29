import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// A thin overlay scroll bar, as the design's scrolling lists (bundle.css .hb-listbox:
// scrollbar-width thin, a line-strong thumb on transparent). It shows while the view scrolls,
// while the pointer is on it or drags it, and fades out after. The thumb can be dragged.
//     ListView {
//         id: rows
//         WheelScroller { id: scroller; flickable: rows }
//         T.ScrollBar.vertical: ScrollBar { scrolling: scroller.scrolling }
//     }
T.ScrollBar {
    id: control

    // The view scrolls by wheel or touchpad (WheelScroller.scrolling); `active` covers flicks,
    // hover and drags.
    property bool scrolling: false
    readonly property bool shown: active || scrolling

    // A 10 px strip with a 6 px thumb: thin, as `scrollbar-width: thin`, and easy to hit.
    implicitWidth: 10
    implicitHeight: 10
    padding: 2
    visible: size < 1
    hoverEnabled: true
    minimumSize: 32 / Math.max(1, vertical ? height : width)

    contentItem: Rectangle {
        implicitWidth: 6
        implicitHeight: 6
        radius: 3
        color: control.pressed || control.hovered ? Theme.fgSubtle : Theme.lineStrong
        opacity: control.shown ? 1 : 0
        // In at once; out over duration-slow.
        Behavior on opacity {
            id: fade
            OpacityAnimator {
                duration: fade.targetValue > 0 ? 0 : Theme.fade(Theme.duration.slow)
            }
        }
    }
}
