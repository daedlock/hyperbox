import QtQuick

// What one part of the app gives the command palette (CommandCenter). The palette shows the groups
// of the active sources by `rank`: 0 the focus and the selection, 1 the page, 2 the whole app. An
// item is a CommandPalette item with an `id` and a `run` function; an item replaces the items with
// the same `id` in the sources of a higher rank (Calendar's "New event" on the date on show
// replaces the app's "New event").
QtObject {
    property bool active: true
    property int rank: 2
    // The palette's label in the input row and its placeholder while this source is active.
    property string prefix
    property string placeholder
    // Called before the palette opens: a source reads its focus or asks for its data.
    property var prepare: null
    // Opens the keyboard shortcuts of this page: the palette's "Press ? for all shortcuts".
    property var showShortcuts: null
    // [{ title, items }]. Called only while the palette shows: a closed palette reads nothing.
    property var groups: () => []
}
