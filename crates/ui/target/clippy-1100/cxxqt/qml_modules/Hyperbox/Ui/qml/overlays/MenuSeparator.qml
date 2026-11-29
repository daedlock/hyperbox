import QtQuick
import QtQuick.Templates as T
import Hyperbox.Ui

// A line between groups of a Menu, before its destructive items: MenuSeparator {}
T.MenuSeparator {
    implicitWidth: Math.round(Math.max(implicitBackgroundWidth + leftInset + rightInset, implicitContentWidth + leftPadding + rightPadding))
    implicitHeight: Math.round(Math.max(implicitBackgroundHeight + topInset + bottomInset, implicitContentHeight + topPadding + bottomPadding))
    // .hb-menu__sep: height 1px, margin 4px 6px.
    leftPadding: 6
    rightPadding: 6
    topPadding: 4
    bottomPadding: 4
    Accessible.role: Accessible.Separator

    contentItem: Rectangle {
        implicitHeight: 1
        color: Theme.line
    }
}
