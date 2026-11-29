import QtQuick
import Hyperbox.Ui

Label {
    id: stamp
    property string exactTime
    property bool hoveredThroughCard: false
    activeFocusOnTab: exactTime !== ""
    Accessible.description: exactTime
    HoverHandler { id: pointer }
    // Made on the first hover or focus and then kept, so it can fade out (as IconButton).
    readonly property bool tooltipWanted: exactTime !== "" && (pointer.hovered || hoveredThroughCard || activeFocus)
    property bool tooltipMade: false
    onTooltipWantedChanged: if (tooltipWanted) tooltipMade = true
    Loader {
        active: stamp.tooltipMade || stamp.tooltipWanted
        sourceComponent: Tooltip {
            parent: stamp
            text: stamp.exactTime
            visible: stamp.tooltipWanted
        }
    }
}
