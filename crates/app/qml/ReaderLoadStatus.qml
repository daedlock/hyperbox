import QtQuick
import Hyperbox
import Hyperbox.Ui

// The cold preview shares the reader's content inset in both states. A thread the store cannot
// read (old-mail.md R8, artboard ReadLoading "thread unavailable") says why under its header:
// the database failed (danger), or a write holds it (busy: warning; the read goes on and the
// thread shows when it answers). The banner is a polite status, so J and K do not repeat it.
Loader {
    id: root
    required property real thread
    required property ThreadReader reader
    visible: active
    // The skeleton or the banner was on screen for this thread: its content then fades in
    // (ReaderPane.fadeIn); a thread that loads before delay-skeleton shows at once.
    property bool seen: false
    readonly property bool showing: active && !!item && item.visible
    onShowingChanged: if (showing) seen = true
    onThreadChanged: seen = showing
    sourceComponent: reader && thread >= 0 && reader.failedThread === thread ? unavailable : pending
    Component { id: pending; ReaderSkeleton {} }
    Component {
        id: unavailable
        Banner {
            readonly property bool busy: root.reader.failedReason === "busy"
            tone: busy ? "warning" : "danger"
            icon: busy ? "clock" : "alert"
            polite: true
            text: busy ? qsTr("Could not load this thread: Hyperbox is busy saving mail.")
                       : qsTr("Could not load this thread: the mail database did not answer.")
            action: qsTr("Try again")
            onActionClicked: root.reader.retryRead(root.thread)
        }
    }
}
