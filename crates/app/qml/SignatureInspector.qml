import QtQuick
import QtQuick.Layouts
import QtQuick.Shapes
import QtQuick.Dialogs
import Hyperbox.Ui

// The signature window's inspector (artboard Signatures): Design, Colour and Content, and a pane
// for each part (Name, Title and company, Phone, Links, Logo) with a breadcrumb back. Own HTML
// shows only "Your HTML". A pane comes in on an opaque shell that slides 16 px (push from the
// right over duration-push, back from the left over duration-pop) with its content visible from
// its first frame; the old pane is hidden at once. After Back, the focus goes to the row that was
// open. While AI works, the inspector dims and takes no input.
Rectangle {
    id: root

    required property QtObject editor
    // The part open (empty: the list), and the part the pointer is over in the list.
    property string selected: ""
    property string hovered: ""
    property bool compact: false
    property bool busy: false
    // The link field to focus when the links pane opens (a link just added).
    property int focusLink: -1
    // The custom colour is open (Esc closes it, not the window).
    property bool colourOpen: false

    readonly property var model: Object.assign({ design: "plain", hasAi: false, accent: "indigo", presets: [], linkStyle: "icons",
        logoSize: "m", name: "", title: "", company: "", phone: "", links: [], logo: null }, JSON.parse(editor.modelJson))
    readonly property var glyphs: JSON.parse(editor.glyphsJson)
    readonly property bool custom: model.design === "custom"
    readonly property bool appDark: Theme.surface.hslLightness < 0.5
    readonly property Item pane: pane.item

    signal select(string part)
    signal openHtml()
    signal designAgainRequested()

    readonly property var parts: [
        { key: "name", name: qsTr("Name") }, { key: "role", name: qsTr("Title and company") },
        { key: "phone", name: qsTr("Phone") }, { key: "links", name: qsTr("Links") }, { key: "logo", name: qsTr("Logo") }]
    function nameOf(part) { return parts.find(p => p.key === part)?.name ?? "" }
    function glyph(kind, where) { return glyphs[kind]?.[where]?.[appDark ? "dark" : "light"] ?? "" }

    color: Theme.surface
    // The sheet's corner, when the inspector is the sheet's right column.
    bottomRightRadius: compact ? 0 : Theme.radiusXl
    implicitWidth: 300
    implicitHeight: pane.item ? pane.item.implicitHeight + 40 : 0
    opacity: busy ? 0.5 : 1
    enabled: !busy
    Behavior on opacity { NumberAnimation { duration: Theme.duration.base * Theme.motionScale; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.standard } }

    // The pane on show; a change of `selected` slides the new one in.
    property string shownPane: custom ? "custom" : selected === "" ? "root" : selected
    property string lastPane: "root"
    property string backTo: ""
    onShownPaneChanged: {
        const back = shownPane === "root"
        if (back && lastPane !== "root" && lastPane !== "custom") backTo = lastPane
        lastPane = shownPane
        slide.from = back ? -16 : 16
        slide.duration = (back ? Theme.duration.pop : Theme.duration.push) * Theme.motionScale
        fade.duration = slide.duration
        if (root.visible && Theme.motionScale > 0) enterMotion.restart()
    }

    Flickable {
        id: scroll
        anchors.fill: parent
        contentHeight: pane.item ? pane.item.implicitHeight + 40 : 0
        clip: true
        interactive: !root.compact && contentHeight > height
        boundsBehavior: Flickable.StopAtBounds
        WheelScroller { flickable: scroll }

        Loader {
            id: pane
            x: 0
            y: 16
            width: scroll.width
            transform: Translate { id: shift }
            sourceComponent: root.shownPane === "root" ? listPane
                : root.shownPane === "custom" ? customPane
                : root.shownPane === "links" ? linksPane
                : root.shownPane === "logo" ? logoPane
                : fieldsPane
            onLoaded: {
                if (root.shownPane === "root" && root.backTo !== "") {
                    const row = item.rowFor(root.backTo)
                    root.backTo = ""
                    if (row) row.forceActiveFocus(Qt.TabFocusReason)
                }
            }
        }
    }
    ParallelAnimation {
        id: enterMotion
        NumberAnimation { id: slide; target: shift; property: "x"; to: 0; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter }
        NumberAnimation { id: fade; target: pane; property: "opacity"; from: 0.35; to: 1; easing.type: Easing.BezierSpline; easing.bezierCurve: Theme.easing.enter }
    }

    component Section: ColumnLayout {
        property string title
        default property alias body: inner.data
        property bool first: false
        Layout.fillWidth: true
        spacing: 0
        Separator { Layout.fillWidth: true; visible: !parent.first }
        Label {
            visible: parent.title !== ""
            Layout.topMargin: parent.first ? 0 : 16
            Layout.leftMargin: 16
            Layout.bottomMargin: 10
            style: Theme.text.labelSm
            color: Theme.fgMuted
            text: parent.title
        }
        ColumnLayout {
            id: inner
            Layout.fillWidth: true
            Layout.leftMargin: 16
            Layout.rightMargin: 16
            Layout.bottomMargin: 16
            spacing: 0
        }
    }

    component Crumb: RowLayout {
        Layout.fillWidth: true
        Layout.leftMargin: 16
        Layout.rightMargin: 16
        Layout.bottomMargin: 14
        spacing: 6
        Button {
            id: backButton
            objectName: "signatureBack"
            variant: "ghost"
            size: "sm"
            icon.name: "chevron-left"
            text: qsTr("Signature")
            tooltip: qsTr("Back")
            kbd: "Esc"
            Layout.leftMargin: -6
            onClicked: root.select("")
        }
        Label { style: Theme.text.control; color: Theme.fgSubtle; text: "/" }
        Label { style: Theme.text.label; color: Theme.fg; text: root.nameOf(root.selected); Layout.fillWidth: true; elide: Text.ElideRight }
    }

    // A field that writes each change to the signature and takes the signature's value while it
    // has no focus.
    component Field: TextField {
        id: field
        property string key
        property string value
        Layout.fillWidth: true
        Layout.bottomMargin: 12
        text: value
        Connections {
            target: field.input
            function onTextEdited() { root.editor.setField(field.key, field.text) }
        }
    }

    // The list: Design, Colour, Content.
    Component {
        id: listPane
        ColumnLayout {
            id: list
            spacing: 0
            function rowFor(part) { return rows.itemAt(root.parts.findIndex(p => p.key === part)) }

            Section {
                first: true
                title: qsTr("Design")
                GridLayout {
                    id: designs
                    objectName: "signatureDesigns"
                    Layout.fillWidth: true
                    columns: 2
                    columnSpacing: 8
                    rowSpacing: 8
                    readonly property var items: (root.model.hasAi ? [{ id: "ai", name: qsTr("Made by AI") }] : []).concat([
                        { id: "plain", name: qsTr("Text only") }, { id: "side", name: qsTr("Logo beside") }, { id: "top", name: qsTr("Logo above") }])
                    Repeater {
                        model: designs.items.length
                        DesignTile {
                            required property int index
                            readonly property var item: designs.items[index]
                            design: item.id
                            text: item.name
                            wide: index === designs.items.length - 1 && designs.items.length % 2 === 1
                            Layout.columnSpan: wide ? 2 : 1
                            Layout.fillWidth: true
                            Layout.preferredWidth: 1
                            checked: root.model.design === item.id
                            onClicked: root.editor.setDesign(item.id)
                        }
                    }
                }
            }
            Section {
                title: qsTr("Colour")
                AccentPicker { Layout.fillWidth: true }
            }
            Section {
                title: qsTr("Content")
                ColumnLayout {
                    Layout.fillWidth: true
                    Layout.leftMargin: -8
                    Layout.rightMargin: -8
                    spacing: 0
                    Repeater {
                        id: rows
                        model: root.parts.length
                        PartRow {
                            required property int index
                            part: root.parts[index].key
                            name: root.parts[index].name
                        }
                    }
                }
            }
        }
    }

    // A row of the Content list: the part's name, its value (two lines at most) and a chevron.
    component PartRow: Item {
        id: row
        property string part
        property string name
        readonly property bool showHover: tap.hovered || root.hovered === part
        objectName: "signaturePart-" + part
        Layout.fillWidth: true
        implicitHeight: Math.max(34, value.implicitHeight + 18)
        activeFocusOnTab: true
        Accessible.role: Accessible.Button
        Accessible.name: name
        Keys.onPressed: event => {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                root.select(part)
                event.accepted = true
            }
        }
        function click() { root.select(part) }
        Rectangle {
            anchors.fill: parent
            radius: Theme.radiusMd
            color: row.showHover ? Theme.surfaceHover : "transparent"
        }
        FocusRing { visible: row.activeFocus; radius: Theme.radiusMd }
        HoverHandler { id: tap; cursorShape: Qt.PointingHandCursor; onHoveredChanged: root.hovered = hovered ? row.part : (root.hovered === row.part ? "" : root.hovered) }
        TapHandler { onTapped: row.click() }
        RowLayout {
            anchors { left: parent.left; right: parent.right; top: parent.top; leftMargin: 8; rightMargin: 8; topMargin: 9 }
            spacing: 8
            Label {
                Layout.preferredWidth: 112
                Layout.alignment: Qt.AlignTop
                style: Theme.text.caption
                lineHeight: Theme.px(18)
                color: Theme.fgMuted
                text: row.name
                elide: Text.ElideRight
            }
            Item {
                id: value
                Layout.fillWidth: true
                Layout.alignment: Qt.AlignTop
                implicitHeight: row.part === "links" && root.model.links.length ? 18 : text.implicitHeight
                Label {
                    id: text
                    width: parent.width
                    visible: !(row.part === "links" && root.model.links.length)
                    style: Theme.text.row
                    wrapMode: Text.WordWrap
                    maximumLineCount: 2
                    elide: Text.ElideRight
                    readonly property string shown: {
                        const m = root.model
                        switch (row.part) {
                        case "name": return m.name
                        // Each stays whole; the break comes after the dot.
                        case "role": return [m.title, m.company].filter(s => s && s.trim() !== "").map(s => s.split(" ").join("\u00a0")).join("\u00a0· ")
                        case "phone": return m.phone
                        case "logo": return m.logo ? (root.editor.logoName || qsTr("Logo")) : ""
                        }
                        return ""
                    }
                    color: shown === "" ? Theme.fgSubtle : Theme.fg
                    text: shown === "" ? qsTr("Add") : shown
                }
                Row {
                    visible: !text.visible
                    spacing: 6
                    y: 2
                    Repeater {
                        model: row.part === "links" ? root.model.links.filter(l => l.url.trim() !== "") : []
                        Image {
                            required property var modelData
                            width: 14; height: 14
                            sourceSize: Qt.size(28, 28)
                            asynchronous: true
                            source: root.glyph(modelData.kind, "row")
                        }
                    }
                }
            }
            Icon {
                Layout.alignment: Qt.AlignVCenter
                name: "chevron-right"
                size: 14
                color: Theme.fgSubtle
                opacity: row.showHover || row.activeFocus ? 1 : 0
            }
        }
    }

    // A design tile: its diagram and name (the diagram over the name in the wide inspector, beside
    // it in a small window and on an odd last tile). The AI design has a sparkle in its corner.
    component DesignTile: Item {
        id: tile
        property string design
        property string text
        property bool checked
        property bool wide
        signal clicked()
        readonly property bool beside: root.compact || wide
        objectName: "signatureDesign-" + design
        implicitHeight: beside ? 48 : 66
        activeFocusOnTab: true
        Accessible.role: Accessible.RadioButton
        Accessible.name: text
        Accessible.checked: checked
        Keys.onPressed: event => {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                tile.clicked()
                event.accepted = true
            }
        }
        Rectangle {
            anchors.fill: parent
            radius: Theme.radiusMd
            color: tile.checked ? Theme.surfaceSelected : hover.hovered ? Theme.surfaceHover : "transparent"
            border.width: tile.checked ? 2 : 1
            border.color: tile.checked ? Theme.fg : Theme.line
        }
        FocusRing { visible: tile.activeFocus; radius: Theme.radiusMd }
        HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
        TapHandler { onTapped: tile.clicked() }
        GridLayout {
            anchors { left: parent.left; right: parent.right; verticalCenter: parent.verticalCenter; leftMargin: 10; rightMargin: 10 }
            columns: tile.beside ? 2 : 1
            columnSpacing: 10
            rowSpacing: 8
            DesignGlyph { design: tile.design; color: tile.checked ? Theme.fg : Theme.fgMuted; Layout.alignment: Qt.AlignVCenter }
            Label {
                Layout.fillWidth: true
                style: Theme.text.labelSm
                color: tile.checked ? Theme.fg : Theme.fgMuted
                text: tile.text
                elide: Text.ElideRight
            }
        }
        Icon {
            visible: tile.design === "ai"
            anchors { top: parent.top; right: parent.right; margins: 6 }
            name: "sparkle"
            size: 12
            color: Theme.accent
        }
    }

    // A design's diagram, 40 × 28: its logo, lines and rule.
    component DesignGlyph: Item {
        id: g
        property string design
        property color color
        implicitWidth: 40
        implicitHeight: 28
        // [x, y, w, h, strength] per part, as the prototype draws them.
        readonly property var bars: ({
            plain: [[4, 6, 20, 3, 0.9], [4, 13, 30, 3, 0.55], [4, 20, 24, 3, 0.55]],
            side: [[2, 8, 12, 12, 0.9, 3], [19, 6, 16, 3, 0.9], [19, 13, 20, 3, 0.55], [19, 20, 18, 3, 0.55]],
            top: [[4, 0, 12, 12, 0.9, 3], [4, 16, 20, 3, 0.9], [4, 22, 30, 3, 0.55]],
            ai: [[2, 1, 34, 2, 0.9], [2, 8, 10, 10, 0.9, 3], [16, 9, 18, 3, 0.9], [16, 15, 14, 3, 0.55], [2, 23, 34, 3, 0.55]]
        })[design] ?? []
        Repeater {
            model: g.bars.length
            Rectangle {
                required property int index
                readonly property var b: g.bars[index]
                x: b[0]; y: b[1]; width: b[2]; height: b[3]
                radius: b[5] ?? 1.5
                color: g.color
                opacity: b[4]
            }
        }
    }

    // Colour: six quick colours and Custom (the theme editor's tracks and the exact field).
    component AccentPicker: RowLayout {
        id: picker
        spacing: 6
        readonly property bool customSet: root.model.accent.charAt(0) === "#"
        Repeater {
            model: root.model.presets
            Swatch {
                required property var modelData
                objectName: "signatureAccent-" + modelData.id
                fill: modelData.color
                label: ({ indigo: qsTr("Indigo"), ink: qsTr("Ink"), teal: qsTr("Teal"), coral: qsTr("Coral"), plum: qsTr("Plum"), sky: qsTr("Sky") })[modelData.id]
                checked: root.model.accent === modelData.id
                onClicked: {
                    colorPop.close()
                    root.editor.setAccent(modelData.id)
                }
            }
        }
        Swatch {
            id: customSwatch
            objectName: "signatureAccent-custom"
            label: qsTr("Custom colour")
            wheel: !picker.customSet
            fill: picker.customSet ? root.model.accent : "transparent"
            checked: picker.customSet
            onClicked: colorPop.opened ? colorPop.close() : colorPop.open()
        }
        Item { Layout.fillWidth: true }
        SignatureColor {
            id: colorPop
            anchor: customSwatch
            onOpened: root.colourOpen = true
            onClosed: root.colourOpen = false
            editor: root.editor
            value: picker.customSet ? root.model.accent : (root.model.presets.find(p => p.id === root.model.accent)?.color ?? "#4f46e5")
        }
    }

    component Swatch: Item {
        id: swatch
        property color fill
        property string label
        property bool checked
        property bool wheel: false
        signal clicked()
        implicitWidth: 28
        implicitHeight: 28
        activeFocusOnTab: true
        Accessible.role: Accessible.RadioButton
        Accessible.name: label
        Accessible.checked: checked
        Keys.onPressed: event => {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) {
                swatch.clicked()
                event.accepted = true
            }
        }
        HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
        TapHandler { onTapped: swatch.clicked() }
        Tooltip { text: swatch.label; visible: hover.hovered || swatch.activeFocus }
        Rectangle {
            anchors.fill: parent
            radius: width / 2
            color: "transparent"
            border.width: swatch.checked ? 2 : hover.hovered ? 1 : 0
            border.color: swatch.checked ? Theme.fg : Theme.lineStrong
        }
        Rectangle {
            visible: !swatch.wheel
            anchors.fill: parent
            anchors.margins: 4
            radius: width / 2
            color: swatch.fill
            border.width: 1
            border.color: root.appDark ? Qt.rgba(1, 1, 1, 0.36) : Theme.lineStrong
        }
        Shape {
            visible: swatch.wheel
            anchors.fill: parent
            anchors.margins: 4
            preferredRendererType: Shape.CurveRenderer
            ShapePath {
                strokeColor: "transparent"
                fillGradient: ConicalGradient {
                    centerX: 10; centerY: 10; angle: 0
                    GradientStop { position: 0; color: Oklch.color(0.62, 0.2, 25) }
                    GradientStop { position: 0.17; color: Oklch.color(0.62, 0.2, 340) }
                    GradientStop { position: 0.33; color: Oklch.color(0.62, 0.2, 280) }
                    GradientStop { position: 0.5; color: Oklch.color(0.62, 0.2, 210) }
                    GradientStop { position: 0.67; color: Oklch.color(0.62, 0.2, 150) }
                    GradientStop { position: 0.83; color: Oklch.color(0.62, 0.2, 95) }
                    GradientStop { position: 1; color: Oklch.color(0.62, 0.2, 25) }
                }
                PathAngleArc { centerX: 10; centerY: 10; radiusX: 10; radiusY: 10; startAngle: 0; sweepAngle: 360 }
            }
        }
        FocusRing { visible: swatch.activeFocus; radius: width / 2 }
    }

    // Name, Title and company, Phone.
    Component {
        id: fieldsPane
        ColumnLayout {
            spacing: 0
            Crumb {}
            ColumnLayout {
                Layout.fillWidth: true
                Layout.leftMargin: 16
                Layout.rightMargin: 16
                spacing: 0
                Field {
                    id: first
                    objectName: "signatureField-" + key
                    key: root.selected === "role" ? "title" : root.selected
                    label: root.selected === "role" ? qsTr("Title") : root.nameOf(root.selected)
                    placeholderText: root.selected === "role" ? qsTr("Add a title") : root.selected === "phone" ? qsTr("Add a phone number") : ""
                    value: root.model[key] ?? ""
                    Component.onCompleted: input.forceActiveFocus(Qt.OtherFocusReason)
                }
                Field {
                    objectName: "signatureField-company"
                    visible: root.selected === "role"
                    key: "company"
                    label: qsTr("Company")
                    placeholderText: qsTr("Add a company")
                    value: root.model.company ?? ""
                }
            }
        }
    }

    // A link field: the site's icon inside (the type written out in a small window), the
    // address without `https://` and `www.`; out of focus, a long address is shortened in the
    // middle to the width it has, so its end shows.
    component LinkBox: Rectangle {
        id: box
        property string glyphSource
        property string iconName
        property string type
        property string value
        property bool words: false
        property string placeholder
        signal edited(string text)
        readonly property alias input: input
        readonly property string shortValue: words ? value : value.replace(/^https?:\/\//i, "").replace(/^www\./i, "")
        Layout.fillWidth: true
        implicitHeight: Theme.controlMd
        radius: Theme.radiusMd
        color: "transparent"
        border.width: 1
        border.color: input.activeFocus ? Theme.accentSolid : hover.hovered ? Theme.controlHover : Theme.lineStrong
        HoverHandler { id: hover; cursorShape: Qt.IBeamCursor }
        Tooltip { text: box.words ? "" : box.type + (box.shortValue ? ": " + box.shortValue : ""); visible: hover.hovered && !box.words && !input.activeFocus }
        Rings { visible: input.activeFocus; rings: [{ width: 3, color: Theme.accentSoft }]; radius: Theme.radiusMd }
        RowLayout {
            anchors { fill: parent; leftMargin: 10; rightMargin: 10 }
            spacing: 6
            Image {
                visible: box.glyphSource !== ""
                Layout.preferredWidth: 14
                Layout.preferredHeight: 14
                sourceSize: Qt.size(28, 28)
                asynchronous: true
                source: box.glyphSource
            }
            Icon { visible: box.iconName !== ""; name: box.iconName; size: 14; color: Theme.fgMuted }
            Label {
                visible: root.compact
                Layout.preferredWidth: 84
                Layout.rightMargin: 2
                style: Theme.text.caption
                color: box.words ? Theme.fgSubtle : Theme.fgMuted
                text: box.type
                elide: Text.ElideRight
            }
            Item {
                Layout.fillWidth: true
                Layout.fillHeight: true
                TextInput {
                    id: input
                    anchors.fill: parent
                    verticalAlignment: TextInput.AlignVCenter
                    font.family: Theme.fontSans
                    font.pixelSize: Theme.px(13)
                    color: activeFocus || box.words ? Theme.fg : "transparent"
                    selectionColor: Theme.accentSoft
                    selectedTextColor: Theme.accentOnSoft
                    selectByMouse: true
                    clip: true
                    renderType: Text.NativeRendering
                    text: box.shortValue
                    Accessible.role: Accessible.EditableText
                    Accessible.name: box.words ? box.type + " " + qsTr("words") : box.type + " " + qsTr("address")
                    onTextEdited: box.edited(text)
                    onActiveFocusChanged: if (!activeFocus) text = Qt.binding(() => box.shortValue)
                }
                Label {
                    anchors.fill: parent
                    visible: !input.activeFocus && !box.words
                    verticalAlignment: Text.AlignVCenter
                    style: Theme.text.control
                    color: input.text === "" ? Theme.fgSubtle : Theme.fg
                    elide: Text.ElideMiddle
                    text: input.text === "" ? box.placeholder : box.shortValue
                }
                TapHandler { onTapped: input.forceActiveFocus(Qt.MouseFocusReason) }
            }
        }
    }

    Component {
        id: linksPane
        ColumnLayout {
            spacing: 0
            Crumb {}
            ColumnLayout {
                Layout.fillWidth: true
                Layout.leftMargin: 16
                Layout.rightMargin: 16
                spacing: 0
                RowLayout {
                    Layout.fillWidth: true
                    Layout.bottomMargin: 14
                    Label { style: Theme.text.control; text: qsTr("Show as"); Layout.fillWidth: true }
                    Segmented {
                        objectName: "signatureLinkStyle"
                        label: qsTr("Show links as")
                        options: [{ value: "icons", label: qsTr("Icons") }, { value: "words", label: qsTr("Words") }, { value: "both", label: qsTr("Both") }]
                        value: root.model.linkStyle
                        onActivated: v => root.editor.setLinkStyle(v)
                    }
                }
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 10
                    Repeater {
                        id: linkRows
                        model: root.model.links.length
                        RowLayout {
                            id: linkRow
                            required property int index
                            readonly property var link: root.model.links[index] ?? ({ url: "", kind: "link", type: "Link", words: "" })
                            objectName: "signatureLink-" + index
                            Layout.fillWidth: true
                            spacing: 8
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 6
                                LinkBox {
                                    id: address
                                    objectName: "signatureLinkAddress-" + linkRow.index
                                    glyphSource: linkRow.link.url.trim() === "" ? "" : root.glyph(linkRow.link.kind, "field")
                                    iconName: linkRow.link.url.trim() === "" ? "link" : ""
                                    type: linkRow.link.type
                                    value: linkRow.link.url
                                    placeholder: qsTr("Paste a link")
                                    onEdited: text => root.editor.setLink(linkRow.index, text)
                                    Component.onCompleted: if (linkRow.index === root.focusLink) { input.forceActiveFocus(Qt.OtherFocusReason); root.focusLink = -1 }
                                }
                                LinkBox {
                                    visible: root.model.linkStyle !== "icons"
                                    objectName: "signatureLinkWords-" + linkRow.index
                                    words: true
                                    iconName: "type"
                                    type: qsTr("Words")
                                    value: linkRow.link.words
                                    onEdited: text => root.editor.setLinkWords(linkRow.index, text)
                                }
                            }
                            IconButton {
                                objectName: "signatureLinkRemove-" + linkRow.index
                                Layout.alignment: Qt.AlignTop
                                Layout.topMargin: 2
                                size: "sm"
                                icon.name: "x"
                                text: qsTr("Remove %1").arg(linkRow.link.type)
                                onClicked: root.editor.removeLink(linkRow.index)
                            }
                        }
                    }
                }
                Button {
                    objectName: "signatureAddLink"
                    Layout.topMargin: 8
                    Layout.leftMargin: -8
                    variant: "ghost"
                    size: "sm"
                    icon.name: "plus"
                    text: qsTr("Add a link")
                    onClicked: {
                        root.focusLink = root.model.links.length
                        root.editor.addLink()
                    }
                }
                Label {
                    Layout.fillWidth: true
                    Layout.preferredWidth: 0
                    Layout.topMargin: 14
                    style: Theme.text.caption
                    color: Theme.fgMuted
                    wrapMode: Text.WordWrap
                    text: qsTr("Hyperbox finds the icon from the address: LinkedIn, X, GitHub, Instagram, YouTube and more.")
                }
            }
        }
    }

    Component {
        id: logoPane
        ColumnLayout {
            spacing: 0
            Crumb {}
            ColumnLayout {
                Layout.fillWidth: true
                Layout.leftMargin: 16
                Layout.rightMargin: 16
                spacing: 0
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 12
                    Rectangle {
                        Layout.preferredWidth: 48
                        Layout.preferredHeight: 48
                        radius: Theme.radiusMd
                        color: Theme.surfaceHover
                        border.width: 1
                        border.color: Theme.line
                        clip: true
                        Image {
                            anchors.fill: parent
                            sourceSize: Qt.size(96, 96)
                            visible: root.editor.logoImage !== ""
                            source: root.editor.logoImage
                            asynchronous: true
                            fillMode: Image.PreserveAspectFit
                        }
                        Icon { anchors.centerIn: parent; visible: root.editor.logoImage === ""; name: "image"; size: 18; color: Theme.fgMuted }
                        Rectangle {
                            anchors.fill: parent
                            visible: root.editor.logoState === "up"
                            color: Qt.alpha(Theme.surface, 0.7)
                            Spinner { anchors.centerIn: parent; size: 16; decorative: true }
                        }
                    }
                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2
                        Label {
                            Layout.fillWidth: true
                            style: Theme.text.label
                            elide: Text.ElideMiddle
                            text: !root.model.logo ? qsTr("No logo")
                                : root.editor.logoState === "up" ? qsTr("Uploading %1…").arg(root.editor.logoName) : (root.editor.logoName || qsTr("Logo"))
                        }
                        Label {
                            Layout.fillWidth: true
                            visible: text !== ""
                            style: Theme.text.caption
                            color: Theme.fgMuted
                            text: root.model.logo ? root.editor.logoMeta : qsTr("PNG, JPEG or GIF, at most 1 MB")
                        }
                    }
                }
                RowLayout {
                    visible: root.editor.logoError !== ""
                    Layout.fillWidth: true
                    Layout.topMargin: 12
                    spacing: 6
                    Icon { Layout.alignment: Qt.AlignTop; Layout.topMargin: 1; name: "alert"; size: 13; color: Theme.danger }
                    Label {
                        objectName: "signatureLogoError"
                        Layout.fillWidth: true
                        Layout.preferredWidth: 0
                        style: Theme.text.caption
                        color: Theme.danger
                        wrapMode: Text.WordWrap
                        text: root.editor.logoError
                        Accessible.role: Accessible.AlertMessage
                    }
                }
                RowLayout {
                    Layout.topMargin: 12
                    spacing: 8
                    Button {
                        objectName: "signatureLogoPrimary"
                        size: "sm"
                        icon.name: root.editor.logoState === "failed" ? "refresh" : "image"
                        text: root.editor.logoState === "failed" ? qsTr("Try again") : root.model.logo ? qsTr("Replace") : qsTr("Upload a logo")
                        onClicked: root.editor.logoState === "failed" ? root.editor.retryLogo() : fileDialog.open()
                    }
                    Button {
                        objectName: "signatureLogoRemove"
                        visible: !!root.model.logo
                        size: "sm"
                        variant: "ghost"
                        text: qsTr("Remove")
                        onClicked: root.editor.removeLogo()
                    }
                }
                RowLayout {
                    visible: !!root.model.logo
                    Layout.fillWidth: true
                    Layout.topMargin: 16
                    Label { style: Theme.text.control; text: qsTr("Size"); Layout.fillWidth: true }
                    Segmented {
                        objectName: "signatureLogoSize"
                        label: qsTr("Logo size")
                        options: [{ value: "s", label: "S" }, { value: "m", label: "M" }, { value: "l", label: "L" }]
                        value: root.model.logoSize
                        onActivated: v => root.editor.setLogoSize(v)
                    }
                }
                Label {
                    Layout.fillWidth: true
                    Layout.preferredWidth: 0
                    Layout.topMargin: 14
                    style: Theme.text.caption
                    color: Theme.fgMuted
                    wrapMode: Text.WordWrap
                    text: qsTr("Hyperbox keeps the logo at r2.hyperbox.email, so every mail program can show it. Anyone with the link can see it.")
                }
            }
        }
    }

    // Own HTML: what Hyperbox can still change, Edit HTML, and Use a design again.
    Component {
        id: customPane
        ColumnLayout {
            spacing: 0
            function rowFor() { return null }
            Section {
                first: true
                title: qsTr("Your HTML")
                Label {
                    Layout.fillWidth: true
                    Layout.preferredWidth: 0
                    style: Theme.text.row
                    color: Theme.fgMuted
                    wrapMode: Text.WordWrap
                    text: qsTr("The signature is your own HTML now. Hyperbox can still change your name, title, phone, links and logo. The design and colour tools are off.")
                }
                RowLayout {
                    Layout.topMargin: 12
                    spacing: 8
                    Button { objectName: "signatureEditHtml"; size: "sm"; icon.name: "code"; text: qsTr("Edit HTML"); onClicked: root.openHtml() }
                    Button { objectName: "signatureDesignAgain"; size: "sm"; variant: "ghost"; text: qsTr("Use a design again"); onClicked: root.designAgainRequested() }
                }
                Label {
                    Layout.fillWidth: true
                    Layout.preferredWidth: 0
                    Layout.topMargin: 14
                    style: Theme.text.caption
                    color: Theme.fgMuted
                    wrapMode: Text.WordWrap
                    text: qsTr("Using a design again removes your HTML changes.")
                }
            }
        }
    }

    FileDialog {
        id: fileDialog
        title: qsTr("Choose a logo")
        fileMode: FileDialog.OpenFile
        nameFilters: [qsTr("Images (*.png *.jpg *.jpeg *.gif)")]
        onAccepted: root.editor.chooseLogo(String(selectedFile))
    }
}
