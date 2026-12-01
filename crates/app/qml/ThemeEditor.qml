import QtQuick
import QtQuick.Controls
import QtQuick.Layouts
import Hyperbox.Ui
import Hyperbox

// The theme editor (artboard ThemeEditor): a panel docked at the right edge of the mail window. The
// draft colors the whole window as it changes (ThemeState.draft), so the person judges it on real
// mail. Version picks which half of the theme is edited, and the window shows that half. Accent:
// eight quick hues, Hue and Strength, or an exact color; Surfaces: Tint, on the accent's hue or its
// own. Single colors lists each listed token with its contrast; the footer always gives the AAA
// result, with Fix colors when an edit is below it. Cancel with changes asks first.
Item {
    id: root

    required property ThemeState themes
    // The theme to edit: an entry of ThemeState, with `theme` (its file text) when it has one.
    property var entry: null
    // True for a new theme made from `entry` (New theme, Duplicate).
    property bool copy: true
    // The id of the saved theme, once saved (an own theme being edited keeps its id).
    readonly property string savedId: !copy && entry?.kind === "custom" ? entry.id : ""

    // The draft: { name, dark: seed, light: seed }, each seed { accent: {l,c,h}, tint, hue, sameHue,
    // ground, tokens }.
    property var draft: null
    property string version: themes.scheme
    property bool dirty: false
    property bool singleColors: false
    property string openToken: ""
    // The last answer of the engine for the draft: { dark, light } (see ThemeState.entry).
    property var made: null
    property int _request: 0

    signal closed(string savedId, bool use)

    readonly property var seed: draft ? draft[version] : null
    readonly property var madeVersion: made ? made[version] : null
    readonly property var failVersions: !made ? [] : ["dark", "light"].filter(v => (made[v].fails?.length ?? 0) > 0)

    // Quick hues: indigo (Hyperbox), blue, teal, green, yellow, orange, red, pink; lightness steps
    // apart so they stay apart in color-blind vision.
    readonly property var quickHues: [280, 245, 195, 152, 95, 55, 25, 350]
    readonly property var quickLight: version === "light" ? [0.46, 0.50, 0.52, 0.50, 0.54, 0.50, 0.46, 0.48]
                                                           : [0.78, 0.82, 0.84, 0.82, 0.86, 0.82, 0.78, 0.80]
    readonly property var listed: [
        { token: "fg", name: qsTr("Text"), group: qsTr("Text") },
        { token: "fg-muted", name: qsTr("Secondary text"), group: qsTr("Text") },
        { token: "fg-subtle", name: qsTr("Subtle text"), group: qsTr("Text") },
        { token: "fg-disabled", name: qsTr("Disabled text"), group: qsTr("Text") },
        { token: "accent", name: qsTr("Accent text"), group: qsTr("Accent") },
        { token: "accent-solid", name: qsTr("Accent fill"), group: qsTr("Accent") },
        { token: "highlight", name: qsTr("Search highlight"), group: qsTr("Accent") },
        { token: "canvas", name: qsTr("Window background"), group: qsTr("Surfaces") },
        { token: "surface", name: qsTr("Panel background"), group: qsTr("Surfaces") }
    ]
    readonly property var groundNames: ({
        "canvas": qsTr("window background"), "surface": qsTr("panel background"), "surface-card": qsTr("message card"),
        "surface-card-hover": qsTr("hovered card"), "surface-card-pressed": qsTr("pressed card"), "surface-raised": qsTr("menu"),
        "surface-hover": qsTr("hovered row"), "surface-selected": qsTr("selected row"), "surface-pressed": qsTr("pressed row"),
        "surface-raised-hover": qsTr("hovered menu item"), "surface-raised-selected": qsTr("selected menu item"),
        "control-thumb": qsTr("selected segment in Settings")
    })

    // ---- The draft and the theme file.

    function seedFrom(file) {
        const accent = Oklch.parse(file?.accent ?? "") ?? { l: 0.6653, c: 0.1809, h: 280 }
        const neutral = Oklch.parse(file?.neutral ?? "")
        return {
            accent,
            tint: neutral ? neutral.c : 0,
            hue: neutral && neutral.c > 0.003 ? neutral.h : accent.h,
            sameHue: !neutral || neutral.c <= 0.003 || Math.abs(((neutral.h - accent.h + 540) % 360) - 180) < 1,
            ground: neutral ? neutral.l : NaN,
            tokens: Object.assign({}, file?.tokens ?? {})
        }
    }

    function start(entry, copy) {
        root.entry = entry
        root.copy = copy
        const text = entry?.theme ?? (entry?.kind === "desktop" ? DesktopTheme.themeText : "")
        const file = text ? JSON.parse(text) : {}
        const base = entry ? entry.name : "Hyperbox"
        draft = {
            name: copy ? (entry && entry.kind === "custom" ? qsTr("%1 copy").arg(base) : qsTr("Untitled theme")) : (file.name ?? base),
            dark: seedFrom(file.dark ?? file.light),
            light: seedFrom(file.light ?? file.dark)
        }
        version = themes.scheme
        dirty = false
        singleColors = false
        openToken = ""
        rebuild()
    }

    function themeText() {
        const seedOut = s => {
            const o = { accent: Oklch.format(s.accent.l, s.accent.c, s.accent.h) }
            if (s.tint > 0 || !isNaN(s.ground))
                o.neutral = Oklch.format(isNaN(s.ground) ? 0.5 : s.ground, s.tint, s.sameHue ? s.accent.h : s.hue)
            if (Object.keys(s.tokens).length) o.tokens = s.tokens
            return o
        }
        return JSON.stringify({ format: "hyperbox-theme", version: 1, name: draft.name, dark: seedOut(draft.dark), light: seedOut(draft.light) })
    }

    function edit(change) {
        const d = JSON.parse(JSON.stringify(draft, (k, v) => typeof v === "number" && isNaN(v) ? "NaN" : v),
                             (k, v) => v === "NaN" ? NaN : v)
        change(d[version], d)
        draft = d
        dirty = true
        rebuild()
    }

    function rebuild() {
        const id = ++_request
        themes.call("draft", { theme: themeText() }, answer => {
            if (id !== root._request || answer.error) return
            root.made = answer
            themes.draft = { dark: answer.dark, light: answer.light, version: root.version }
            themes.applyNow()
        })
    }
    onVersionChanged: if (made) {
        themes.draft = { dark: made.dark, light: made.light, version }
        themes.applyNow()
    }

    function fix() {
        themes.call("fix", { theme: themeText() }, answer => {
            if (answer.error) return
            const file = JSON.parse(answer.theme)
            const d = JSON.parse(JSON.stringify(draft))
            d.dark.tokens = file.dark?.tokens ?? {}
            d.light.tokens = file.light?.tokens ?? {}
            draft = d
            dirty = true
            fixedNote = true
            rebuild()
        })
    }
    property bool fixedNote: false

    function save(use) {
        themes.call("save", { id: savedId, theme: themeText() }, answer => {
            if (answer.error) return
            root.finish(answer.id, use)
        })
    }

    function finish(id, use) {
        themes.draft = null
        root.closed(id, use)
    }

    function cancel() {
        if (dirty) discardDialog.open()
        else finish("", false)
    }

    function ratioText(r) { return r === null || r === undefined ? "" : r.toFixed(1) + ":1" }

    implicitWidth: 360

    Rectangle {
        anchors.fill: parent
        color: Theme.surface
        Separator { anchors { left: parent.left; top: parent.top; bottom: parent.bottom } vertical: true }
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.leftMargin: 1
        spacing: 0

        // Header.
        RowLayout {
            Layout.fillWidth: true
            Layout.topMargin: 12
            Layout.leftMargin: root.singleColors ? 8 : 18
            Layout.rightMargin: 10
            spacing: 8
            IconButton {
                visible: root.singleColors
                size: "sm"
                icon.name: "chevron-left"
                text: qsTr("Back")
                onClicked: root.singleColors = false
            }
            Label {
                Layout.fillWidth: true
                style: Theme.text.heading
                color: Theme.fg
                elide: Text.ElideRight
                text: root.singleColors ? qsTr("Single colors")
                    : root.copy ? qsTr("New theme") : qsTr("Edit %1").arg(root.draft?.name ?? "")
            }
            IconButton { size: "sm"; icon.name: "x"; text: qsTr("Close"); kbd: "Esc"; onClicked: root.cancel() }
        }
        Label {
            visible: root.copy && !root.singleColors
            Layout.leftMargin: 18
            style: Theme.text.caption
            color: Theme.fgMuted
            text: qsTr("Starts from %1").arg(root.entry?.name ?? "Hyperbox")
        }

        // The guided page.
        Flickable {
            id: guided
            visible: !root.singleColors && root.draft !== null
            Layout.fillWidth: true
            Layout.fillHeight: true
            contentHeight: form.implicitHeight + 32
            clip: true
            boundsBehavior: Flickable.StopAtBounds
            WheelScroller { flickable: guided }

            ColumnLayout {
                id: form
                x: 18
                y: 12
                width: guided.width - 36
                spacing: 16

                TextField {
                    id: nameField
                    Layout.fillWidth: true
                    label: qsTr("Name")
                    text: root.draft?.name ?? ""
                    Connections {
                        target: nameField.input
                        function onTextEdited() {
                            const t = nameField.text
                            root.edit((s, d) => d.name = t.length ? t.slice(0, 60) : qsTr("Untitled theme"))
                        }
                    }
                }

                ColumnLayout {
                    spacing: 8
                    Label { style: Theme.text.label; color: Theme.fg; text: qsTr("Version") }
                    Segmented {
                        label: qsTr("Version")
                        options: [{ value: "dark", label: qsTr("Dark") }, { value: "light", label: qsTr("Light") }]
                        value: root.version
                        onActivated: v => root.version = v
                    }
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 10
                    ColumnLayout {
                        spacing: 2
                        Label { style: Theme.text.label; color: Theme.fg; text: qsTr("Accent") }
                        Label { style: Theme.text.caption; color: Theme.fgMuted; text: qsTr("Unread marks, focus, links and today in the calendar.") }
                    }
                    Row {
                        Layout.leftMargin: -4
                        spacing: 2
                        Repeater {
                            model: root.quickHues.length
                            QuickHue {
                                required property int index
                                hue: root.quickHues[index]
                                fill: Oklch.color(root.quickLight[index], root.version === "light" ? 0.13 : 0.12, hue)
                                checked: !!root.seed && Math.abs(root.seed.accent.h - hue) < 0.5
                                onClicked: root.edit(s => { s.accent.h = hue; s.accent.c = Math.max(s.accent.c, 0.08) })
                            }
                        }
                    }
                    ColorTrack {
                        Layout.fillWidth: true
                        label: qsTr("Hue")
                        from: 0; to: 360; stepSize: 1
                        value: root.seed?.accent.h ?? 280
                        valueText: Math.round(value) + "°"
                        stops: Oklch.stops(t => Oklch.color(root.version === "light" ? 0.5 : 0.8, 0.12, t * 360))
                        thumbColor: Oklch.color(root.version === "light" ? 0.5 : 0.8, 0.12, value)
                        onMoved: root.edit(s => s.accent.h = value)
                    }
                    ColorTrack {
                        Layout.fillWidth: true
                        label: qsTr("Strength")
                        from: 0; to: 0.2; stepSize: 0.005
                        value: root.seed?.accent.c ?? 0.14
                        valueText: Math.round(value / 0.2 * 100) + "%"
                        stops: Oklch.stops(t => Oklch.color(root.version === "light" ? 0.5 : 0.8, t * 0.2, root.seed?.accent.h ?? 280))
                        thumbColor: Oklch.color(root.version === "light" ? 0.5 : 0.8, value, root.seed?.accent.h ?? 280)
                        onMoved: root.edit(s => s.accent.c = value)
                    }
                    TextField {
                        id: exact
                        Layout.fillWidth: true
                        label: qsTr("Accent color")
                        placeholderText: qsTr("Hex or oklch()")
                        text: root.seed ? Oklch.format(root.seed.accent.l, root.seed.accent.c, root.seed.accent.h) : ""
                        Connections {
                            target: exact.input
                            function onEditingFinished() {
                                const v = exact.text.trim()
                                let c = Oklch.parse(v)
                                if (!c && /^#?[0-9a-fA-F]{6}$/.test(v)) {
                                    const col = Qt.color(v.startsWith("#") ? v : "#" + v)
                                    c = root.fromRgb(col.r, col.g, col.b)
                                }
                                exact.error = c || v === "" ? "" : qsTr("Enter a hex or oklch() color.")
                                if (c) root.edit(s => s.accent = { l: c.l, c: c.c, h: c.h })
                            }
                        }
                    }
                    RowLayout {
                        spacing: 8
                        Rectangle { width: 8; height: 8; radius: 2; color: Theme.accent }
                        Label { style: Theme.text.caption; color: Theme.fgMuted; text: root.version === "light" ? qsTr("In use in Light") : qsTr("In use in Dark") }
                        Label {
                            style: Theme.text.monoQuery
                            color: Theme.fg
                            text: root.madeVersion?.colors?.accent?.replace(/(\.\d\d)\d+/g, "$1") ?? ""
                            ToolTip.visible: hover.hovered
                            ToolTip.text: qsTr("Hyperbox changes the lightness so text keeps AAA contrast.")
                            HoverHandler { id: hover }
                        }
                    }
                    RowLayout {
                        spacing: 12
                        TextLink { text: qsTr("Link"); focusPolicy: Qt.NoFocus }
                        RowLayout { spacing: 6; Rectangle { width: 6; height: 6; radius: 3; color: Theme.accentSolid } Label { style: Theme.text.caption; color: Theme.fgMuted; text: qsTr("3 unread") } }
                        Rectangle {
                            implicitWidth: focusText.implicitWidth + 16
                            implicitHeight: 24
                            radius: Theme.radiusSm
                            color: "transparent"
                            Label { id: focusText; anchors.centerIn: parent; style: Theme.text.caption; color: Theme.fg; text: qsTr("Focus") }
                            FocusRing { radius: Theme.radiusSm }
                        }
                    }
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 10
                    RowLayout {
                        Layout.fillWidth: true
                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 2
                            Label { style: Theme.text.label; color: Theme.fg; text: qsTr("Surfaces") }
                            Label { style: Theme.text.caption; color: Theme.fgMuted; text: qsTr("The tint of backgrounds, lines and text.") }
                        }
                        Label { style: Theme.text.caption; color: Theme.fgMuted; text: qsTr("Same hue") }
                        Switch {
                            text: qsTr("Same hue as the accent")
                            hideLabel: true
                            checked: root.seed?.sameHue ?? true
                            onToggled: root.edit(s => { s.sameHue = checked; if (!checked) s.hue = s.accent.h })
                        }
                    }
                    ColorTrack {
                        Layout.fillWidth: true
                        readonly property real hue: root.seed ? (root.seed.sameHue ? root.seed.accent.h : root.seed.hue) : 280
                        readonly property real ground: root.version === "light" ? 0.95 : 0.3
                        label: qsTr("Tint")
                        from: 0; to: 0.04; stepSize: 0.001
                        value: root.seed?.tint ?? 0
                        valueText: Math.round(value / 0.04 * 100) + "%"
                        stops: Oklch.stops(t => Oklch.color(ground, t * 0.04, hue))
                        thumbColor: Oklch.color(ground, value, hue)
                        onMoved: root.edit(s => s.tint = value)
                    }
                    ColorTrack {
                        visible: !(root.seed?.sameHue ?? true)
                        Layout.fillWidth: true
                        label: qsTr("Tint hue")
                        from: 0; to: 360; stepSize: 1
                        value: root.seed?.hue ?? 280
                        valueText: Math.round(value) + "°"
                        stops: Oklch.stops(t => Oklch.color(root.version === "light" ? 0.9 : 0.35, 0.04, t * 360))
                        thumbColor: Oklch.color(root.version === "light" ? 0.9 : 0.35, 0.04, value)
                        onMoved: root.edit(s => s.hue = value)
                    }
                }
            }
        }

        // Single colors.
        ColumnLayout {
            visible: root.singleColors
            Layout.fillWidth: true
            Layout.fillHeight: true
            Layout.leftMargin: 10
            Layout.rightMargin: 10
            Layout.topMargin: 8
            spacing: 2

            Repeater {
                model: root.singleColors ? root.groupsShown() : []
                ColumnLayout {
                    required property var modelData
                    Layout.fillWidth: true
                    spacing: 2
                    Label {
                        Layout.topMargin: 12
                        Layout.leftMargin: 8
                        style: Theme.text.label
                        color: Theme.fg
                        text: modelData.title
                    }
                    Repeater {
                        model: modelData.rows
                        TokenRow {
                            required property var modelData
                            Layout.fillWidth: true
                            item: modelData
                        }
                    }
                }
            }
            Item { Layout.fillHeight: true }
        }

        // Single colors row, pinned above the footer.
        Separator { Layout.fillWidth: true; visible: !root.singleColors }
        ItemDelegate {
            id: singleRow
            visible: !root.singleColors
            Layout.fillWidth: true
            Layout.preferredHeight: 44
            leftPadding: 18
            rightPadding: 14
            background: Rectangle { color: singleRow.hovered ? Theme.surfaceHover : "transparent" }
            contentItem: RowLayout {
                spacing: 10
                Icon { name: "sliders"; size: 15; color: Theme.fgMuted }
                Label { Layout.fillWidth: true; style: Theme.text.row; color: Theme.fg; text: qsTr("Single colors") }
                Label {
                    style: Theme.text.caption
                    color: Theme.fgMuted
                    readonly property int n: Object.keys(root.draft?.dark.tokens ?? {}).length + Object.keys(root.draft?.light.tokens ?? {}).length
                    text: n === 0 ? qsTr("None changed") : qsTr("%n changed", "", n)
                }
                Icon { name: "chevron-right"; size: 14; color: Theme.fgMuted }
            }
            onClicked: root.singleColors = true
        }

        // Footer: the AAA result and the actions.
        ColumnLayout {
            Layout.fillWidth: true
            Layout.leftMargin: 18
            Layout.rightMargin: 18
            Layout.topMargin: 12
            Layout.bottomMargin: 14
            spacing: 12
            RowLayout {
                Layout.fillWidth: true
                Layout.minimumHeight: 28
                spacing: 8
                Icon {
                    name: root.failVersions.length ? "alert" : "check"
                    size: 14
                    color: root.failVersions.length ? Theme.warning : Theme.success
                }
                Label {
                    Layout.fillWidth: true
                    style: Theme.text.caption
                    color: root.failVersions.length ? Theme.fg : Theme.fgMuted
                    elide: Text.ElideRight
                    text: root.failVersions.length
                        ? qsTr("Below AAA in %1").arg(root.failVersions.map(v => v === "dark" ? qsTr("Dark") : qsTr("Light")).join(qsTr(" and ")))
                        : root.fixedNote ? qsTr("Hyperbox fixed the colors") : qsTr("Every text color meets AAA (7:1)")
                }
                Button { visible: root.failVersions.length > 0; size: "sm"; text: qsTr("Fix colors"); onClicked: root.fix() }
            }
            RowLayout {
                Layout.alignment: Qt.AlignRight
                spacing: 8
                Button { variant: "ghost"; text: qsTr("Cancel"); onClicked: root.cancel() }
                readonly property bool inUse: root.savedId !== "" && root.themes.activeId === root.savedId
                Button { visible: !parent.inUse; text: qsTr("Save"); onClicked: root.save(false) }
                Button { variant: "primary"; text: parent.inUse ? qsTr("Save") : qsTr("Save and use"); onClicked: root.save(true) }
            }
        }
    }

    function fromRgb(r, g, b) {
        const lin = x => x <= 0.04045 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4)
        const [R, G, B] = [lin(r), lin(g), lin(b)]
        const l = Math.cbrt(0.4122214708 * R + 0.5363325363 * G + 0.0514459929 * B)
        const m = Math.cbrt(0.2119034982 * R + 0.6806995451 * G + 0.1073969566 * B)
        const s = Math.cbrt(0.0883024619 * R + 0.2817188376 * G + 0.6299787005 * B)
        const L = 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s
        const a = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s
        const bb = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s
        return { l: L, c: Math.hypot(a, bb), h: (Math.atan2(bb, a) * 180 / Math.PI + 360) % 360 }
    }

    // The Single colors groups: tokens below AAA first, then Text, Accent and Surfaces.
    function groupsShown() {
        const r = madeVersion?.ratios ?? {}
        const rows = listed.map(l => Object.assign({}, l, r[l.token] ?? {}))
        const below = rows.filter(x => x.below)
        const out = []
        if (below.length)
            out.push({ title: qsTr("Below AAA (%1) · %2").arg(below.length).arg(version === "light" ? qsTr("Light") : qsTr("Dark")), rows: below })
        for (const g of [qsTr("Text"), qsTr("Accent"), qsTr("Surfaces")])
            out.push({ title: g, rows: rows.filter(x => !x.below && x.group === g) })
        return out
    }

    component QuickHue: AbstractButton {
        id: hueButton
        property real hue
        property color fill
        implicitWidth: 32
        implicitHeight: 32
        Accessible.role: Accessible.RadioButton
        Accessible.checked: checked
        Accessible.name: qsTr("Hue %1°").arg(hue)
        background: Rectangle {
            radius: Theme.radiusMd
            color: hueButton.hovered ? Theme.surfaceHover : "transparent"
            FocusRing { radius: Theme.radiusMd; visible: hueButton.visualFocus }
        }
        contentItem: Item {
            Rectangle {
                anchors.centerIn: parent
                width: 24; height: 24; radius: 12
                visible: hueButton.checked
                color: "transparent"
                border.width: 2
                border.color: Theme.fg
            }
            Rectangle { anchors.centerIn: parent; width: 16; height: 16; radius: 8; color: hueButton.fill }
        }
    }

    component TokenRow: ColumnLayout {
        id: row
        property var item
        readonly property bool open: root.openToken === item.token
        readonly property bool changed: (root.seed?.tokens ?? {})[item.token] !== undefined
        spacing: 8
        Rectangle {
            Layout.fillWidth: true
            Layout.preferredHeight: body.implicitHeight + (row.open ? 20 : 0)
            radius: Theme.radiusMd
            color: row.open ? Theme.surfaceSelected : "transparent"
            ColumnLayout {
                id: body
                anchors { left: parent.left; right: parent.right; top: parent.top; margins: row.open ? 8 : 0; leftMargin: 8; rightMargin: 8 }
                spacing: 8
                RowLayout {
                    Layout.fillWidth: true
                    Layout.preferredHeight: 40
                    spacing: 0
                    MouseArea {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        cursorShape: Qt.PointingHandCursor
                        onClicked: root.openToken = row.open ? "" : row.item.token
                        RowLayout {
                            anchors.fill: parent
                            spacing: 10
                            Rectangle {
                                width: 16; height: 16; radius: 4
                                color: root.madeVersion?.palette?.[row.item.token.replace(/-(\w)/g, (m, c) => c.toUpperCase())] ?? "transparent"
                                border.width: 1
                                border.color: Theme.line
                            }
                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 0
                                Label { Layout.fillWidth: true; style: Theme.text.row; color: Theme.fg; elide: Text.ElideRight; text: row.item.name }
                                Label { Layout.fillWidth: true; style: Theme.text.monoKey; color: Theme.fgMuted; elide: Text.ElideRight; text: row.item.token }
                            }
                        }
                    }
                    Rectangle { visible: row.changed; width: 6; height: 6; radius: 3; color: Theme.fgMuted; Layout.rightMargin: 8 }
                    IconButton {
                        visible: row.changed
                        size: "sm"
                        icon.name: "undo"
                        text: qsTr("Reset %1").arg(row.item.name)
                        onClicked: root.edit(s => delete s.tokens[row.item.token])
                    }
                    ColumnLayout {
                        Layout.preferredWidth: 76
                        Layout.leftMargin: 8
                        spacing: 0
                        RowLayout {
                            Layout.alignment: Qt.AlignRight
                            spacing: 4
                            Icon { visible: row.item.below === true; name: "alert"; size: 12; color: Theme.warning }
                            Label {
                                style: Theme.text.label
                                font.features: { "tnum": 1 }
                                color: row.item.below ? Theme.warning : Theme.fg
                                text: root.ratioText(row.item.ratio)
                            }
                        }
                        Label {
                            Layout.alignment: Qt.AlignRight
                            style: Theme.text.caption
                            color: Theme.fgMuted
                            text: row.item.ratio === null || row.item.ratio === undefined ? qsTr("Not checked")
                                : ["canvas", "surface"].includes(row.item.token) ? qsTr("Text on it")
                                : qsTr("Needs %1:1").arg(row.item.need)
                        }
                    }
                }
                ColorTrack {
                    visible: row.open
                    Layout.fillWidth: true
                    readonly property var current: Oklch.parse(root.madeVersion?.colors?.[row.item.token] ?? "") ?? { l: 0.5, c: 0, h: 0, alpha: 1 }
                    label: qsTr("Lightness")
                    from: 0; to: 1; stepSize: 0.005
                    value: current.l
                    valueText: value.toFixed(2)
                    stops: Oklch.stops(t => Oklch.color(t, current.c, current.h))
                    thumbColor: Oklch.color(value, current.c, current.h)
                    onMoved: {
                        const c = current
                        root.edit(s => s.tokens[row.item.token] = Oklch.format(value, c.c, c.h) .replace(")", c.alpha < 1 ? " / " + c.alpha.toFixed(2) + ")" : ")"))
                    }
                }
                Label {
                    visible: row.open && row.item.ground !== ""
                    Layout.fillWidth: true
                    Layout.bottomMargin: 4
                    style: Theme.text.caption
                    color: Theme.fgMuted
                    wrapMode: Text.WordWrap
                    text: qsTr("The lowest ratio is %1, on the %2.").arg(root.ratioText(row.item.ratio)).arg(root.groundNames[row.item.ground] ?? row.item.ground)
                }
            }
        }
    }

    Dialog {
        id: discardDialog
        title: qsTr("Discard the changes to %1?").arg(root.draft?.name ?? "")
        body: qsTr("Hyperbox has not saved them. If you discard them, the theme stays as it was.")
        confirmText: qsTr("Discard changes")
        cancelText: qsTr("Keep editing")
        danger: true
        onAccepted: root.finish("", false)
    }

    Keys.onEscapePressed: root.singleColors ? root.singleColors = false : root.cancel()
}
