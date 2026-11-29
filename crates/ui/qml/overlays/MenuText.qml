import QtQuick
import Hyperbox.Ui

// A row of a Menu that is not an item; the keys skip it.
//     MenuText { text: qsTr("3 selected") }                                  // the title, first
//     MenuText { note: true; text: qsTr("Hyperbox must be open at that time.") }  // a note, last
// .hb-menu__title: 500 12px/16px fg-subtle; .hb-menu__note: 400 12px/16px, it wraps. Both have
// padding 6px 8px 4px.
Label {
    property bool note: false

    leftPadding: 8
    rightPadding: 8
    topPadding: 6
    bottomPadding: 4
    style: note ? Theme.text.caption : Theme.text.labelSm
    color: Theme.fgSubtle
    wrapMode: note ? Text.WordWrap : Text.NoWrap
    elide: note ? Text.ElideNone : Text.ElideRight
    Accessible.role: Accessible.StaticText
    Accessible.name: text
}
