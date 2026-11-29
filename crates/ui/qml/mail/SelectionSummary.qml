import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The reader while threads are checked (ActionBar README, "SelectionSummary"): a deck of up to
// three cards, the count and one line that names the senders and accounts. It holds no actions.
//     SelectionSummary { count: 3; items: [{ from: "Linear", subject: "…", tone: 2 }, …]; detail: "…" }
// `items` ({ id, from, subject, tone }): the last checked thread first; that card is on top.
ColumnLayout {
    id: root

    property int count
    property var items: []
    property string detail

    // .hb-selsum: width 360px, gap 6px, centered.
    implicitWidth: 360
    spacing: 6
    Accessible.role: Accessible.StaticText
    Accessible.name: title.text + ". " + root.detail

    // A new check lays a new card on top: it fades in and drops 8 px over duration-base
    // (ease-enter); under reduced motion it only fades.
    readonly property real topThread: items.length ? items[0].id ?? -1 : -1
    onTopThreadChanged: if (topThread >= 0) animation.restart()

    // .hb-selsum__deck: 340 × 84, margin-bottom 18px.
    Item {
        Layout.alignment: Qt.AlignHCenter
        Layout.bottomMargin: 18
        implicitWidth: 340
        implicitHeight: 84
        Accessible.ignored: true

        Repeater {
            model: root.items.slice(0, 3)
            delegate: Item {
                id: card
                required property var modelData
                required property int index
                anchors.left: parent.left
                anchors.right: parent.right
                height: content.implicitHeight + 24
                z: 3 - index
                // translateY(i × 10px) scale(1 − i × 0.05), from the bottom center.
                transform: [
                    Scale {
                        origin.x: card.width / 2
                        origin.y: card.height
                        xScale: 1 - card.index * 0.05
                        yScale: 1 - card.index * 0.05
                    },
                    Translate { y: card.index * 10 + (card.index === 0 ? arrive.drop : 0) }
                ]
                opacity: index === 0 ? arrive.fade : 1

                Surface {
                    anchors.fill: parent
                    level: Theme.shadow.card
                    radius: Theme.radiusLg
                    color: Theme.surfaceCard
                }
                // .hb-selsum__card: padding 12px 16px, gap 4px; only the top card shows text.
                ColumnLayout {
                    id: content
                    visible: card.index === 0
                    anchors { left: parent.left; right: parent.right; top: parent.top; margins: 12; leftMargin: 16; rightMargin: 16 }
                    spacing: 4
                    RowLayout {
                        spacing: 8
                        Layout.fillWidth: true
                        AccountMark { tone: card.modelData.tone ?? 1 }
                        Label {
                            Layout.fillWidth: true
                            style: Theme.text.row
                            font.weight: 600
                            elide: Text.ElideRight
                            text: card.modelData.from
                        }
                    }
                    Label {
                        Layout.fillWidth: true
                        style: Theme.text.row
                        color: Theme.fgMuted
                        elide: Text.ElideRight
                        text: card.modelData.subject
                    }
                }
            }
        }
    }

    // .hb-selsum__title: 600 15px/22px.
    Label {
        id: title
        Layout.alignment: Qt.AlignHCenter
        style: Theme.text.subtitle
        font.features: { "tnum": 1 }
        text: root.count === 1 ? qsTr("1 thread selected")
            : qsTr("%1 threads selected").arg(root.count.toLocaleString(Format.locale, "f", 0))
    }
    // .hb-selsum__detail: 400 13px/18px, fg-muted. A sentence that does not fit starts a line.
    Label {
        visible: root.detail !== ""
        Layout.fillWidth: true
        style: Theme.text.row
        color: Theme.fgMuted
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        text: root.detail
    }

    QtObject {
        id: arrive
        property real fade: 1
        property real drop: 0
    }
    ParallelAnimation {
        id: animation
        NumberAnimation {
            target: arrive; property: "fade"; from: 0; to: 1
            duration: Theme.fade(Theme.duration.base)
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
        }
        NumberAnimation {
            target: arrive; property: "drop"; from: -8; to: 0
            duration: Theme.duration.base * Theme.motionScale
            easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter
        }
    }
}
