import QtQuick
import QtQuick.Layouts
import Hyperbox.Ui

// The signature's custom colour (artboard Signatures, "colour-custom"): the theme editor's parts,
// Hue and Strength tracks in OKLCH and the exact field (hex or oklch()). The colour is kept as
// picked for the rule and the logo; Hyperbox derives the link and icon tones from it, and the
// note says when links take a darker tone.
Popover {
    id: root

    required property QtObject editor
    // The colour now, `#rrggbb`.
    property string value: "#4f46e5"

    readonly property var info: JSON.parse(editor.colorInfo(value))
    readonly property real hue: info.h ?? 280
    readonly property real chroma: info.c ?? 0.12
    // The tracks keep a lightness that reads on white and on dark mail.
    readonly property real lightness: Math.max(0.45, Math.min(0.62, info.l ?? 0.5))

    title: qsTr("Custom colour")
    cardWidth: 268
    bodySpacing: 14

    function pick(l, c, h) { editor.setAccent(editor.oklchHex(l, c, h)) }

    ColorTrack {
        objectName: "signatureHue"
        Layout.fillWidth: true
        label: qsTr("Hue")
        from: 0; to: 360; stepSize: 1
        value: root.hue
        valueText: Math.round(value) + "°"
        stops: Oklch.stops(t => Oklch.color(root.lightness, Math.max(root.chroma, 0.12), t * 360))
        thumbColor: root.value
        onMoved: root.pick(root.lightness, Math.max(root.chroma, 0.04), value)
    }
    ColorTrack {
        objectName: "signatureStrength"
        Layout.fillWidth: true
        label: qsTr("Strength")
        from: 0; to: 0.21; stepSize: 0.005
        value: root.chroma
        valueText: value.toFixed(2)
        stops: Oklch.stops(t => Oklch.color(root.lightness, t * 0.21, root.hue))
        thumbColor: root.value
        onMoved: root.pick(root.lightness, value, root.hue)
    }
    TextField {
        id: exact
        objectName: "signatureExactColour"
        Layout.fillWidth: true
        label: qsTr("Exact colour")
        placeholderText: qsTr("Hex or oklch()")
        text: root.value
        // A colour value reads in code type, as the theme editor's.
        Component.onCompleted: exact.input.font.family = Theme.fontMono
        Connections {
            target: exact.input
            function onTextEdited() {
                const hex = root.editor.parseColor(exact.text)
                exact.error = hex !== "" || exact.text.trim() === "" ? "" : qsTr("Enter a hex or oklch() colour.")
                if (hex !== "") root.editor.setAccent(hex)
            }
            function onActiveFocusChanged() {
                // While the person types, the field keeps their words (a short hex is a colour too).
                if (exact.input.activeFocus) exact.text = exact.text
                else {
                    exact.error = ""
                    exact.text = Qt.binding(() => root.value)
                }
            }
        }
    }
    RowLayout {
        Layout.fillWidth: true
        spacing: 6
        Icon { Layout.alignment: Qt.AlignTop; Layout.topMargin: 2; name: "info"; size: 12; color: Theme.fgMuted }
        Label {
            Layout.fillWidth: true
            Layout.preferredWidth: 0
            style: Theme.text.caption
            color: Theme.fgMuted
            wrapMode: Text.WordWrap
            text: root.info.lifted ? qsTr("Links use a slightly darker tone of this colour, so they read on white and on dark mail.")
                : qsTr("Links and icons read on white and on dark mail.")
        }
    }
}
