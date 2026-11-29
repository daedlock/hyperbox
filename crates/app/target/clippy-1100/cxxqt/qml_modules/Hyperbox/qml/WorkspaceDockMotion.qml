import QtQuick
import Hyperbox.Ui

// The panel beside the app rail opens and closes as a drawer (sidebar.md Motion S3): it slides
// out from under the rail with its content, and the panes move with its edge. Settle layout once:
// translate the content and clip the dock to the painted edge.
WorkspaceTransition {
    id: dock
    property bool expanded: true
    shown: expanded
    duration: Theme.duration.slow
    // The panes take the wide layout while the dock moves and the narrow one when it has opened,
    // so the moving content always reaches the right edge (no strip of background shows).
    // `live`: the panes are laid out at the dock's width on every frame instead, so the content
    // resizes with the motion and never settles in one frame at its end (the mail list and reader).
    property bool live: false
    readonly property real layoutWidth: live ? visualWidth : expanded && !running ? Theme.sidebarWidth : 0
    // Whole pixels: the last frames of the ease land on the rest place, not 1 px short of it.
    readonly property real visualWidth: Math.round(progress * Theme.sidebarWidth)
    readonly property real offset: visualWidth - layoutWidth
    // The panel's own move: it is under the rail when closed.
    readonly property real panelShift: visualWidth - Theme.sidebarWidth
    readonly property bool moving: running
}
