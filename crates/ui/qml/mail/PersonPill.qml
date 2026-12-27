import QtQuick
import Hyperbox.Ui

// One person of a message's details: the name and the address, in one pill. The person's own alias
// has its mark, and the real address in the tooltip. A name or an address that is cut shows in full there. A click
// opens the person's card.
//     PersonPill { person: ({ name: "Lina Haddad", email: "lina@example.com" }); onClicked: … }
InlineAction {
    id: pill

    property var person: ({})
    readonly property var alias: AliasBook.find(person.email)

    implicitHeight: 22
    leftPadding: 8
    rightPadding: 8
    radius: height / 2
    restFill: Theme.surfaceSelected
    hoverFill: Theme.surfaceRaisedSelected
    pressedFill: Theme.surfaceSelected
    style: Theme.text.caption
    text: person.name || (person.email ?? "")
    note: person.name ? person.email ?? "" : ""
    leadingIcon: alias ? "alias" : ""
    tooltip: !cut ? AliasBook.about(alias) : alias ? AliasBook.full(alias) : Accessible.name
    Accessible.name: [text, note].filter(Boolean).join(", ")
    Accessible.description: [AliasBook.about(alias), qsTr("Show person")].filter(Boolean).join(", ")
}
