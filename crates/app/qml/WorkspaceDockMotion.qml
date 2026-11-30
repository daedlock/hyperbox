import QtQuick
import Hyperbox.Ui

// The panel beside the app rail opens and closes as a drawer (sidebar.md Motion S3): it slides
// out from under the rail with its content, and the panes beside it are laid out at its width on
// every frame, so they resize with the motion and never settle in one frame at its end.
WorkspaceTransition {
    id: dock
    property bool expanded: true
    shown: expanded
    duration: Theme.duration.slow
    // Whole pixels: the last frames of the ease land on the rest place, not 1 px short of it.
    readonly property real visualWidth: Math.round(progress * Theme.sidebarWidth)
    // The panel's own move: it is under the rail when closed.
    readonly property real panelShift: visualWidth - Theme.sidebarWidth
    readonly property bool moving: running
}
