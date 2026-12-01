import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// Ctrl K in the composer: the link's text and address. An address with no scheme becomes a web
// link ("example.com" → https://example.com), or a mail link when it is an email address. Only
// web and mail links are allowed. An existing link also gets "Remove link".
//     LinkPopover { anchor: caretMark; onApplied: (text, url) => …; onRemoved: … }
//     popover.openAt(selectedText, currentUrl)
Popover {
    id: root

    property bool editing: false
    signal applied(string text, string url)
    signal removed()

    function openAt(text, url) {
        editing = url !== ""
        textField.text = text
        address.text = url
        open()
    }
    // The address as a link, or "" when it cannot be one.
    function linkFor(typed) {
        const value = typed.trim()
        if (value === "" || /\s/.test(value)) return ""
        if (/^(https?:\/\/|mailto:)\S+/i.test(value)) return value
        if (/^[a-z][a-z0-9+.-]*:/i.test(value) && !/^[^:]+\.[^:]+:\d/.test(value)) return ""
        if (/^[^@\/]+@[^@\/]+\.[^@\/]+$/.test(value)) return "mailto:" + value
        return /^[^\/]+\.[^\/]+/.test(value) ? "https://" + value : ""
    }
    readonly property string url: linkFor(address.text)

    title: editing ? qsTr("Edit link") : qsTr("Add link")
    cardWidth: 320
    initialFocus: textField.text === "" ? textField.input : address.input
    submit: () => { if (root.url !== "") root.accept() }
    onAccepted: root.applied(textField.text, root.url)

    TextField {
        id: textField
        Layout.fillWidth: true
        label: qsTr("Text")
        placeholderText: qsTr("Shown text")
    }
    TextField {
        id: address
        objectName: "linkAddress"
        Layout.fillWidth: true
        label: qsTr("Address")
        placeholderText: qsTr("example.com or name@example.com")
        error: address.text.trim() !== "" && root.url === "" ? qsTr("Use a web or email address.") : ""
    }

    footer: [
        Button {
            visible: root.editing
            text: qsTr("Remove link")
            onClicked: {
                root.removed()
                root.done = true
                root.close()
            }
        },
        Button {
            variant: "primary"
            text: qsTr("Apply")
            enabled: root.url !== ""
            onClicked: root.accept()
        }
    ]
}
