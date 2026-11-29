import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The reader while a thread loads (LoadingEmptyKit, "Loading thread"): a subject bar, then a
// collapsed and an open message card, all placeholder bars. Like Skeleton, it shows only after
// delay-skeleton, so a fast load never flashes:
//     ReaderSkeleton { Layout.fillWidth: true }
ColumnLayout {
    id: root

    // Kit: gap 14px between the subject and the cards.
    spacing: 14
    visible: subject.shown
    Accessible.role: Accessible.StatusBar
    Accessible.name: qsTr("Loading thread")

    // A message card (.hb-msg) with its bars in --skeleton for a card.
    component Card: Surface {
        id: card
        property alias lines: bars.lines
        property alias spacing: bars.spacing
        property int padding: 12

        Layout.fillWidth: true
        implicitHeight: bars.implicitHeight + 2 * padding
        level: Theme.shadow.card
        radius: Theme.radiusLg
        color: Theme.surfaceCard

        Skeleton {
            id: bars
            anchors.fill: parent
            anchors.leftMargin: 18
            anchors.rightMargin: 18
            anchors.topMargin: card.padding
            anchors.bottomMargin: card.padding
            color: Theme.surfaceCardPressed
            shown: subject.shown
        }
    }

    // The subject: one bar, 14 px tall. Its bar's maximum is a share of the skeleton's width, so
    // the skeleton must not take its own maximum from the bar (it would shrink to nothing).
    Skeleton {
        id: subject
        Layout.fillWidth: true
        Layout.maximumWidth: Number.POSITIVE_INFINITY
        lines: [68]
        barHeight: 14
    }
    Card {
        lines: [34, 70]
        spacing: 8
    }
    Card {
        lines: [42, 96, 90, 64]
        padding: 14
    }
}
