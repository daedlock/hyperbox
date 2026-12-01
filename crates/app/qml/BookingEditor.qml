import QtQuick
import QtQuick.Layouts
import Hyperbox
import Hyperbox.Ui

// An event type, a page in Settings › Booking (booking.md H-2; artboards BookAppEditor,
// BookAppEditorDirty, BookAppEditorError): six tabs and a live preview of the public page.
// Changes wait in an unsaved bar (Save, Ctrl S; Discard); a link another event type has stays
// on its field and the bar says so. A new event type (no `typeId`) starts with the defaults.
FocusScope {
    id: root
    objectName: "bookingEditor"
    property string typeId: ""
    signal back()
    signal message(string text, string icon)
    signal editHours(string id)

    readonly property var saved: BookingKit.eventType(typeId)
    // The event type as edited.
    property var draft: JSON.parse(JSON.stringify(saved ?? fresh()))
    property var original: JSON.parse(JSON.stringify(saved ?? fresh()))
    function fresh() {
        return {
            id: Booking.newId("et"), slug: "", title: "", description: "", secret: false, active: true,
            kind: "standard", position: BookingKit.eventTypes.length,
            config: { durations: [30], defaultDuration: 30, locations: [{ kind: "meet" }], scheduleId: BookingKit.schedules[0]?.id ?? "",
                      bufferBefore: 0, bufferAfter: 0, minNotice: 240, horizon: { kind: "rolling", days: 60 }, maxPerDay: null,
                      maxPerWeek: null, increment: 30, questions: [], allowGuests: true, maxGuests: 10, seats: 1, showSeatsLeft: true,
                      requiresApproval: false, changeNotice: 1440, allowInviteeCancel: true, allowInviteeReschedule: true,
                      redirectUrl: null, passDetailsToRedirect: false, confirmationNote: "",
                      reminders: [{ before: 1440, to: "invitee" }, { before: 60, to: "invitee" }], followup: null, emails: {},
                      notifyHost: true, color: Math.min(4, BookingKit.eventTypes.length % 4 + 1), fixedSlots: null }
        }
    }
    readonly property bool dirty: JSON.stringify(draft) !== JSON.stringify(original)
    // The link is taken: by another event type (known here) or the service said so.
    property string slugError: ""
    readonly property var clash: BookingKit.eventTypes.find(t => t.id !== draft.id && t.slug === draft.slug) ?? null
    property bool savedFlash: false
    property bool saving: false
    property string tab: "basics"

    // "24 hours before" (as the artboard writes a day), "1 hour before", "30 min before".
    function before(m) {
        return m % 60 === 0 ? BookingKit.count(m / 60, qsTr("1 hour before"), qsTr("%1 hours before")) : qsTr("%1 min before").arg(m)
    }
    function set(fields) { draft = Object.assign({}, draft, fields); slugError = "" }
    function setConfig(fields) { draft = Object.assign({}, draft, { config: Object.assign({}, draft.config, fields) }) }
    function cleanSlug(text) {
        return String(text).toLowerCase().replace(/\s+/g, "-").replace(/[^a-z0-9-]/g, "").replace(/-{2,}/g, "-").slice(0, 40)
    }
    function save() {
        if (!dirty && !slugError) return
        if (clash || draft.slug.length < 1) {
            slugError = clash ? qsTr("Your %1 uses this link.").arg(clash.title) : qsTr("Enter a link name.")
            tab = "basics"
            return
        }
        const toSave = Object.assign({}, draft, { title: draft.title.trim() || qsTr("Untitled") })
        Booking.edit(JSON.stringify({ op: "putEventType", eventType: toSave }))
        original = JSON.parse(JSON.stringify(toSave))
        draft = JSON.parse(JSON.stringify(toSave))
        typeId = toSave.id
        savedFlash = true
        savedLater.restart()
    }
    function discard() { draft = JSON.parse(JSON.stringify(original)); slugError = "" }
    Timer { id: savedLater; interval: 1200; onTriggered: root.savedFlash = false }
    Connections {
        target: Booking
        function onRefused(target, field, text) {
            if (target !== root.draft.id) return
            if (field === "slug") { root.slugError = text; root.tab = "basics" }
            else root.message(text, "alert")
        }
    }
    Shortcut { sequence: "Ctrl+S"; enabled: root.visible; onActivated: root.save() }
    Keys.onEscapePressed: if (!dirty) root.back()

    // Copy link shows "Copied" for 1.5 s.
    property bool copied: false
    Timer { id: copiedLater; interval: 1500; onTriggered: root.copied = false }
    readonly property string linkUrl: BookingKit.url + "/" + draft.slug

    Flickable {
        id: flick
        anchors { left: parent.left; right: parent.right; top: parent.top; bottom: footer.visible ? footer.top : parent.bottom }
        contentWidth: width
        contentHeight: page.implicitHeight + page.y + 56
        boundsBehavior: Flickable.StopAtBounds
        clip: true
        WheelScroller { flickable: flick }
        ColumnLayout {
            id: page
            // The Settings page column: centered, at most 880 px, 48 px sides (24 px when narrow).
            readonly property int side: flick.width < 640 ? 24 : 48
            x: Math.max(side, (flick.width - width) / 2)
            y: flick.width < 640 ? 28 : 40
            width: Math.min(880, flick.width - 2 * side)
            spacing: 0
            transform: rise.shift
            EnterRise { id: rise; target: page; running: true }
            Button {
                objectName: "bookingEditorBack"
                // In the top padding, as a Settings page's back, so the title keeps its place.
                Layout.topMargin: -34
                Layout.leftMargin: -13
                Layout.bottomMargin: 4
                variant: "ghost"; size: "sm"; leading: true; icon.name: "chevron-left"; kbd: "Esc"
                text: qsTr("Booking")
                onClicked: root.back()
            }
            // .ed__head: the color bar, the title and link; On, Copy link, Open.
            RowLayout {
                Layout.fillWidth: true
                spacing: 12
                Rectangle { implicitWidth: 4; Layout.fillHeight: true; radius: 2; color: BookingKit.color(root.draft.config.color) }
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 2
                    Label { Layout.fillWidth: true; style: Theme.text.title; font.pixelSize: 24; lineHeight: 32; elide: Text.ElideRight; text: root.draft.title || qsTr("Untitled"); Accessible.role: Accessible.Heading }
                    Label {
                        Layout.fillWidth: true
                        style: Theme.text.row
                        color: Theme.fgMuted
                        textFormat: Text.StyledText
                        elide: Text.ElideRight
                        text: BookingKit.link + "/<span style='font-weight:500'>" + root.draft.slug + "</span>"
                    }
                }
                Switch {
                    objectName: "bookingEditorActive"
                    hideLabel: true
                    text: qsTr("People can book it")
                    checked: root.draft.active
                    onToggled: {
                        // On and off apply at once, as in the list.
                        root.original = Object.assign({}, root.original, { active: checked })
                        root.set({ active: checked })
                        if (root.saved) Booking.edit(JSON.stringify({ op: "putEventType", eventType: Object.assign({}, root.saved, { active: checked }) }))
                    }
                }
                Label { Layout.rightMargin: 8; style: Theme.text.control; color: Theme.fgMuted; text: root.draft.active ? qsTr("On") : qsTr("Off") }
                Button {
                    objectName: "bookingEditorCopy"
                    size: "sm"
                    icon.name: root.copied ? "check" : "copy"
                    text: root.copied ? qsTr("Copied") : qsTr("Copy link")
                    onClicked: { BookingKit.copy(root.linkUrl); root.copied = true; copiedLater.restart() }
                }
                IconButton { size: "sm"; icon.name: "external"; text: qsTr("Open the page in the browser"); onClicked: Qt.openUrlExternally(root.linkUrl) }
            }
            // .ed__tabs: six tabs over a line (kit Tabs); Basics shows a dot while the link is taken.
            Tabs {
                objectName: "bookingTabs"
                Layout.fillWidth: true
                Layout.topMargin: 24
                label: qsTr("Event type settings")
                options: [{ value: "basics", label: qsTr("Basics"), error: root.slugError !== "" }, { value: "when", label: qsTr("When") },
                          { value: "limits", label: qsTr("Limits") }, { value: "questions", label: qsTr("Questions") },
                          { value: "notify", label: qsTr("Notifications") }, { value: "advanced", label: qsTr("Advanced") }]
                value: root.tab
                onActivated: v => root.tab = v
            }
            Separator { Layout.fillWidth: true }
            RowLayout {
                Layout.fillWidth: true
                Layout.topMargin: 24
                spacing: 40
                Loader {
                    Layout.fillWidth: true
                    Layout.maximumWidth: 520
                    Layout.alignment: Qt.AlignTop
                    sourceComponent: ({ basics: basicsTab, when: whenTab, limits: limitsTab, questions: questionsTab, notify: notifyTab, advanced: advancedTab })[root.tab]
                }
                ColumnLayout {
                    Layout.preferredWidth: 340
                    Layout.maximumWidth: 340
                    Layout.alignment: Qt.AlignTop
                    spacing: 8
                    RowLayout {
                        Layout.fillWidth: true
                        Label { Layout.fillWidth: true; style: Theme.text.labelSm; lineHeight: 24; color: Theme.fgSubtle; text: qsTr("Preview") }
                        TextLink { text: qsTr("Open the page"); onClicked: Qt.openUrlExternally(root.linkUrl) }
                    }
                    BookingPhonePreview {
                        objectName: "bookingPreview"
                        Layout.fillWidth: true
                        eventType: root.draft
                        hostName: BookingKit.host?.name ?? ""
                        schedule: BookingKit.schedule(root.draft.config.scheduleId) ?? BookingKit.schedules[0] ?? null
                    }
                }
            }
        }
    }

    // The unsaved bar: it rises when there is a change, says "Saved" for 1.2 s, then leaves.
    ActionFooter {
        id: footer
        objectName: "bookingEditorBar"
        visible: root.dirty || root.slugError !== "" || root.savedFlash
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
        mark: root.slugError ? "bad" : !root.dirty && root.savedFlash ? "check" : "warn"
        markColor: Theme.success
        note: root.slugError ? qsTr("Not saved. Change the link, then save.")
            : !root.dirty && root.savedFlash ? qsTr("Saved. Your page shows the change now.")
            : qsTr("Unsaved changes")
        onVisibleChanged: if (visible) barRise.restart()
        transform: barRise.shift
        EnterRise { id: barRise; target: footer; distance: 60 }
        Button { visible: root.dirty || root.slugError !== ""; objectName: "bookingEditorDiscard"; variant: "ghost"; text: qsTr("Discard"); onClicked: root.discard() }
        Button {
            visible: root.dirty || root.slugError !== ""
            objectName: "bookingEditorSave"
            variant: "primary"
            kbd: "Ctrl S"
            text: qsTr("Save")
            enabled: root.slugError === ""
            tooltip: enabled ? "" : qsTr("Change the link first")
            onClicked: root.save()
        }
    }

    // A label over a group, and its line under it.
    component Group: ColumnLayout {
        property string label
        property string hint
        default property alias body: inner.data
        Layout.fillWidth: true
        spacing: 8
        Label { style: Theme.text.label; text: parent.label }
        ColumnLayout { id: inner; Layout.fillWidth: true; spacing: 6 }
        Label { visible: parent.hint !== ""; Layout.fillWidth: true; style: Theme.text.caption; color: Theme.fgMuted; wrapMode: Text.WordWrap; text: parent.hint }
    }
    // A switch with its label and line on the left.
    component SwitchRow: RowLayout {
        id: switchRow
        property string label
        property string hint
        property bool checked
        signal toggled(bool checked)
        Layout.fillWidth: true
        spacing: 24
        ColumnLayout {
            Layout.fillWidth: true
            spacing: 2
            Label { style: Theme.text.label; text: switchRow.label }
            Label { Layout.fillWidth: true; style: Theme.text.caption; color: Theme.fgMuted; wrapMode: Text.WordWrap; text: switchRow.hint }
        }
        Switch { Layout.alignment: Qt.AlignTop; hideLabel: true; text: switchRow.label; checked: switchRow.checked; onToggled: switchRow.toggled(checked) }
    }
    // .ed__q: a row of a list (a question, a reminder) with its actions; at least 48 px, a long
    // question wraps.
    component ItemRow: Rectangle {
        id: itemRow
        property string title
        property string meta
        property alias actions: actionRow.data
        Layout.fillWidth: true
        implicitHeight: Math.max(48, itemContent.implicitHeight + 12)
        radius: Theme.radiusMd
        color: Theme.surfaceSelected
        RowLayout {
            id: itemContent
            anchors { fill: parent; leftMargin: 14; rightMargin: 6 }
            spacing: 10
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 1
                Label { Layout.fillWidth: true; style: Theme.text.label; lineHeight: 18; wrapMode: Text.WordWrap; text: itemRow.title }
                Label { visible: itemRow.meta !== ""; style: Theme.text.caption; color: Theme.fgMuted; text: itemRow.meta }
            }
            RowLayout { id: actionRow; spacing: 2 }
        }
    }

    Component {
        id: basicsTab
        ColumnLayout {
            spacing: 22
            TextField {
                objectName: "bookingEditorName"
                Layout.fillWidth: true
                label: qsTr("Name")
                text: root.draft.title
                onTextChanged: if (text !== root.draft.title) {
                    // A new event type's link follows its name until the link is edited.
                    const follow = !root.saved && root.draft.slug === root.cleanSlug(root.draft.title)
                    root.set(follow ? { title: text, slug: root.cleanSlug(text) } : { title: text })
                }
            }
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 6
                TextField {
                    id: slugField
                    objectName: "bookingEditorSlug"
                    Layout.fillWidth: true
                    label: qsTr("Link")
                    prefix: BookingKit.link + "/"
                    text: root.draft.slug
                    error: root.slugError
                    onTextChanged: {
                        const clean = root.cleanSlug(text)
                        if (clean !== text) { text = clean; return }
                        if (clean !== root.draft.slug) root.set({ slug: clean })
                    }
                    trailing: [
                        RowLayout {
                            visible: root.slugError !== ""
                            height: 38
                            spacing: 5
                            Icon { name: "alert"; size: 14; color: Theme.danger }
                            Label { style: Theme.text.labelSm; color: Theme.danger; text: qsTr("Taken") }
                        }
                    ]
                }
                RowLayout {
                    visible: root.slugError !== ""
                    spacing: 6
                    Label { style: Theme.text.caption; color: Theme.fgMuted; text: qsTr("Free links:") }
                    Repeater {
                        model: {
                            const base = root.cleanSlug(root.draft.title) || "meeting"
                            const words = base.split("-")
                            const tries = [words.slice(0, 2).join("-"), words[words.length - 1] + "-" + words[0], base + "-2", base + "-call"]
                            return tries.filter((s, i) => s && tries.indexOf(s) === i && !BookingKit.eventTypes.some(t => t.slug === s)).slice(0, 2)
                        }
                        delegate: Button {
                            required property string modelData
                            objectName: "bookingEditorSuggestion"
                            size: "sm"; variant: "tonal"; text: modelData
                            onClicked: { slugField.text = modelData }
                        }
                    }
                }
            }
            BookingTextArea {
                objectName: "bookingEditorDescription"
                Layout.fillWidth: true
                label: qsTr("Description")
                text: root.draft.description
                onTextChanged: if (text !== root.draft.description) root.set({ description: text })
            }
            Group {
                label: qsTr("Length")
                hint: root.draft.config.durations.length > 1
                    ? qsTr("People pick %1. %2 min is picked at first.").arg(BookingKit.lengths(root.draft.config.durations)).arg(root.draft.config.durations[0])
                    : qsTr("Pick more than one to let people choose.")
                Flow {
                    Layout.fillWidth: true
                    spacing: 6
                    Repeater {
                        model: [15, 20, 30, 45, 60, 90]
                        delegate: Button {
                            id: chip
                            required property int modelData
                            readonly property bool on: root.draft.config.durations.includes(modelData)
                            objectName: "bookingLength"
                            implicitHeight: 30
                            variant: on ? "primary" : "secondary"
                            text: qsTr("%1 min").arg(modelData)
                            Accessible.role: Accessible.CheckBox
                            Accessible.checked: on
                            onClicked: {
                                const d = on ? root.draft.config.durations.filter(x => x !== modelData) : root.draft.config.durations.concat([modelData]).sort((a, b) => a - b)
                                if (d.length) root.setConfig({ durations: d, defaultDuration: d.includes(root.draft.config.defaultDuration) ? root.draft.config.defaultDuration : d[0] })
                            }
                        }
                    }
                }
            }
            Group {
                label: qsTr("Place")
                hint: qsTr("With more than one place, people pick one.")
                Repeater {
                    model: root.draft.config.locations
                    delegate: RowLayout {
                        id: placeRow
                        required property var modelData
                        required property int index
                        Layout.fillWidth: true
                        spacing: 8
                        Select {
                            objectName: "bookingPlace"
                            Layout.fillWidth: true
                            label: qsTr("Place")
                            hideLabel: true
                            options: BookingKit.places.map(p => ({ value: p.value, label: p.label, icon: p.icon ?? "", hint: p.value === "meet" ? qsTr("a new link for each booking") : "" }))
                            value: placeRow.modelData.kind
                            onActivated: v => {
                                const list = root.draft.config.locations.slice()
                                list[placeRow.index] = { kind: v }
                                root.setConfig({ locations: list })
                            }
                        }
                        IconButton {
                            size: "sm"; icon.name: "x"
                            text: qsTr("Remove %1").arg(BookingKit.placeOf(placeRow.modelData))
                            enabled: root.draft.config.locations.length > 1
                            onClicked: root.setConfig({ locations: root.draft.config.locations.filter((_, i) => i !== placeRow.index) })
                        }
                    }
                }
                Button {
                    Layout.leftMargin: 2
                    variant: "ghost"; size: "sm"; icon.name: "plus"
                    text: qsTr("Add a place")
                    onClicked: root.setConfig({ locations: root.draft.config.locations.concat([{ kind: "phone_invitee" }]) })
                }
            }
            Group {
                label: qsTr("Color")
                ColorSwatches {
                    objectName: "bookingColor"
                    label: qsTr("Color")
                    colors: [Theme.cal1Bar, Theme.cal2Bar, Theme.cal3Bar, Theme.cal4Bar]
                    value: root.draft.config.color
                    onChosen: tone => root.setConfig({ color: tone })
                }
            }
        }
    }
    Component {
        id: whenTab
        ColumnLayout {
            spacing: 22
            Group {
                label: qsTr("Hours")
                hint: BookingKit.weekSum(BookingKit.schedule(root.draft.config.scheduleId)?.weekly ?? []) + ". " + qsTr("Other event types that use these hours change too.")
                RowLayout {
                    spacing: 8
                    Select {
                        objectName: "bookingEditorHours"
                        label: qsTr("Hours")
                        hideLabel: true
                        listWidth: 200
                        options: BookingKit.schedules.map(s => ({ value: s.id, label: s.name }))
                        value: root.draft.config.scheduleId
                        onActivated: v => root.setConfig({ scheduleId: v })
                    }
                    Button { variant: "ghost"; size: "sm"; icon.name: "pencil"; text: qsTr("Edit hours"); onClicked: root.editHours(root.draft.config.scheduleId) }
                }
            }
            Group {
                label: qsTr("Start times")
                hint: qsTr("Times start at %1 and so on.").arg([0, 1, 2].map(i => BookingKit.clock(540 + i * root.draft.config.increment)).join(", "))
                Segmented {
                    objectName: "bookingIncrement"
                    label: qsTr("Start times")
                    options: [{ value: 15, label: qsTr("Every 15 min") }, { value: 30, label: qsTr("Every 30 min") }, { value: 60, label: qsTr("Every hour") }]
                    value: root.draft.config.increment
                    onActivated: v => root.setConfig({ increment: v })
                }
            }
            RowLayout {
                Layout.fillWidth: true
                spacing: 16
                Select {
                    Layout.fillWidth: true
                    Layout.preferredWidth: 1
                    label: qsTr("Book up to")
                    hint: qsTr("Days ahead, from today.")
                    options: [{ value: 30, label: qsTr("30 days") }, { value: 60, label: qsTr("60 days") }, { value: 90, label: qsTr("90 days") }, { value: 0, label: qsTr("No limit") }]
                    value: root.draft.config.horizon?.kind === "rolling" ? root.draft.config.horizon.days : 0
                    onActivated: v => root.setConfig({ horizon: v ? { kind: "rolling", days: v } : { kind: "none" } })
                }
                Select {
                    Layout.fillWidth: true
                    Layout.preferredWidth: 1
                    label: qsTr("Not sooner than")
                    hint: qsTr("Gives you time to get ready.")
                    options: [{ value: 60, label: qsTr("1 hour from now") }, { value: 240, label: qsTr("4 hours from now") }, { value: 1440, label: qsTr("1 day from now") }]
                    value: root.draft.config.minNotice
                    onActivated: v => root.setConfig({ minNotice: v })
                }
            }
        }
    }
    Component {
        id: limitsTab
        ColumnLayout {
            spacing: 22
            ColumnLayout {
                Layout.fillWidth: true
                spacing: 10
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 16
                    Repeater {
                        model: [["bufferBefore", qsTr("Free time before")], ["bufferAfter", qsTr("Free time after")]]
                        delegate: Select {
                            required property var modelData
                            Layout.fillWidth: true
                            Layout.preferredWidth: 1
                            label: modelData[1]
                            options: [{ value: 0, label: qsTr("None") }, { value: 5, label: qsTr("5 min") }, { value: 10, label: qsTr("10 min") }, { value: 15, label: qsTr("15 min") }]
                            value: root.draft.config[modelData[0]] ?? 0
                            onActivated: v => root.setConfig({ [modelData[0]]: v })
                        }
                    }
                }
                Label { style: Theme.text.caption; color: Theme.fgMuted; text: qsTr("A gap around each booking, also next to your other events.") }
            }
            RowLayout {
                Layout.fillWidth: true
                spacing: 16
                Repeater {
                    model: [["maxPerDay", qsTr("At most a day")], ["maxPerWeek", qsTr("At most a week")]]
                    delegate: Select {
                        required property var modelData
                        Layout.fillWidth: true
                        Layout.preferredWidth: 1
                        label: modelData[1]
                        options: [{ value: 0, label: qsTr("No limit") }, { value: 3, label: qsTr("3 bookings") }, { value: 5, label: qsTr("5 bookings") }]
                        value: root.draft.config[modelData[0]] ?? 0
                        onActivated: v => root.setConfig({ [modelData[0]]: v || null })
                    }
                }
            }
        }
    }
    Component {
        id: questionsTab
        ColumnLayout {
            spacing: 22
            Group {
                label: qsTr("Always asked")
                RowLayout {
                    spacing: 6
                    Repeater {
                        model: [qsTr("Name"), qsTr("Email")]
                        delegate: Rectangle {
                            required property string modelData
                            implicitWidth: fixedLabel.implicitWidth + 20; implicitHeight: 28; radius: Theme.radiusSm
                            color: Theme.surfaceSelected
                            Label { id: fixedLabel; anchors.centerIn: parent; style: Theme.text.control; color: Theme.fgMuted; text: parent.modelData }
                        }
                    }
                }
            }
            SwitchRow {
                label: qsTr("Guests")
                hint: qsTr("People can add up to %1 guests.").arg(root.draft.config.maxGuests ?? 10)
                checked: root.draft.config.allowGuests
                onToggled: on => root.setConfig({ allowGuests: on })
            }
            Group {
                label: qsTr("Your questions")
                Repeater {
                    model: root.draft.config.questions
                    delegate: ItemRow {
                        id: question
                        required property var modelData
                        required property int index
                        title: modelData.label
                        meta: ({ line: qsTr("One line"), text: qsTr("Several lines"), choice: qsTr("One choice"), choices: qsTr("Several choices"), select: qsTr("Drop-down"), phone: qsTr("Phone number") })[modelData.kind] + " · " + (modelData.required ? qsTr("Required") : qsTr("Optional"))
                        actions: [
                            IconButton { size: "sm"; icon.name: "pencil"; text: qsTr("Edit the question"); onClicked: questionEdit.edit(question.index, question) },
                            IconButton { size: "sm"; icon.name: "x"; text: qsTr("Remove the question"); onClicked: root.setConfig({ questions: root.draft.config.questions.filter((_, i) => i !== question.index) }) }
                        ]
                    }
                }
                Button {
                    id: addQuestion
                    variant: "ghost"; size: "sm"; icon.name: "plus"
                    text: qsTr("Add a question")
                    onClicked: questionEdit.edit(-1, addQuestion)
                }
            }
            // A question: its text, its kind, required or not; under the row or the button that
            // opened it.
            Popover {
                id: questionEdit
                anchor: addQuestion
                title: index < 0 ? qsTr("Add a question") : qsTr("Edit the question")
                cardWidth: 360
                property int index: -1
                property string label
                property string kind: "line"
                property bool required: false
                function edit(i, from) {
                    anchor = from
                    index = i
                    const q = i >= 0 ? root.draft.config.questions[i] : { label: "", kind: "line", required: false }
                    label = q.label; kind = q.kind; required = q.required
                    open()
                }
                submit: () => {
                    if (!label.trim()) return
                    const list = root.draft.config.questions.slice()
                    const q = { id: index >= 0 ? list[index].id : Booking.newId("q"), label: label.trim(), kind: kind, required: required }
                    if (index >= 0) list[index] = Object.assign({}, list[index], q)
                    else list.push(q)
                    root.setConfig({ questions: list })
                    accept()
                }
                footer: [Button { variant: "primary"; text: qsTr("Save"); onClicked: questionEdit.submit() }]
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 12
                    TextField { Layout.fillWidth: true; label: qsTr("Question"); text: questionEdit.label; onTextChanged: questionEdit.label = text }
                    Select {
                        Layout.fillWidth: true
                        label: qsTr("Answer")
                        options: [{ value: "line", label: qsTr("One line") }, { value: "text", label: qsTr("Several lines") }, { value: "phone", label: qsTr("Phone number") }]
                        value: questionEdit.kind
                        onActivated: v => questionEdit.kind = v
                    }
                    Switch { text: qsTr("Required"); checked: questionEdit.required; onToggled: questionEdit.required = checked }
                }
            }
        }
    }
    Component {
        id: notifyTab
        ColumnLayout {
            spacing: 22
            Group {
                label: qsTr("Reminders to people who book")
                Repeater {
                    model: root.draft.config.reminders.filter(r => r.to === "invitee")
                    delegate: ItemRow {
                        id: reminder
                        required property var modelData
                        title: root.before(modelData.before)
                        actions: [IconButton {
                            size: "sm"; icon.name: "x"; text: qsTr("Remove the reminder")
                            onClicked: root.setConfig({ reminders: root.draft.config.reminders.filter(r => !(r.to === "invitee" && r.before === reminder.modelData.before)) })
                        }]
                    }
                }
                Button {
                    variant: "ghost"; size: "sm"; icon.name: "plus"
                    text: qsTr("Add a reminder")
                    onClicked: reminderMenu.popup()
                }
                Menu {
                    id: reminderMenu
                    Repeater {
                        model: [10, 30, 60, 120, 1440, 2880].filter(m => !root.draft.config.reminders.some(r => r.to === "invitee" && r.before === m))
                        delegate: MenuItem {
                            required property int modelData
                            text: root.before(modelData)
                            onTriggered: root.setConfig({ reminders: root.draft.config.reminders.concat([{ before: modelData, to: "invitee" }]).sort((a, b) => b.before - a.before) })
                        }
                    }
                }
            }
            SwitchRow {
                label: qsTr("Remind me too")
                hint: qsTr("The same reminders, by email to you.")
                checked: root.draft.config.reminders.some(r => r.to === "host")
                onToggled: on => root.setConfig({ reminders: root.draft.config.reminders.filter(r => r.to === "invitee").concat(on ? root.draft.config.reminders.filter(r => r.to === "invitee").map(r => ({ before: r.before, to: "host" })) : []) })
            }
            SwitchRow {
                label: qsTr("Email me about each booking")
                hint: qsTr("To %1. Notifications on this computer are in Settings › Booking.").arg(BookingKit.host?.email ?? "")
                checked: root.draft.config.notifyHost
                onToggled: on => root.setConfig({ notifyHost: on })
            }
            Group {
                label: qsTr("Email texts")
                hint: Object.values(root.draft.config.emails ?? {}).some(v => v) ? qsTr("Your own texts.") : qsTr("The confirmation, reminder and cancel emails use Hyperbox’s short texts.")
                Button { id: editTexts; size: "sm"; text: qsTr("Edit texts"); onClicked: textsEdit.open() }
            }
            Popover {
                id: textsEdit
                anchor: editTexts
                title: qsTr("Email texts")
                cardWidth: 420
                property var texts: Object.assign({}, root.draft.config.emails ?? {})
                onAboutToShow: texts = Object.assign({}, root.draft.config.emails ?? {})
                submit: () => { root.setConfig({ emails: texts }); accept() }
                footer: [Button { variant: "primary"; text: qsTr("Save"); onClicked: textsEdit.submit() }]
                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 12
                    Label { Layout.fillWidth: true; style: Theme.text.caption; color: Theme.fgMuted; wrapMode: Text.WordWrap; text: qsTr("Empty uses Hyperbox’s text. You can use {invitee_name}, {event_time} and {location}.") }
                    Repeater {
                        model: [["confirmation", qsTr("Confirmation")], ["reminder", qsTr("Reminder")], ["cancel", qsTr("Cancel")]]
                        delegate: BookingTextArea {
                            required property var modelData
                            Layout.fillWidth: true
                            label: modelData[1]
                            minLines: 2
                            text: textsEdit.texts[modelData[0]] ?? ""
                            onTextChanged: textsEdit.texts = Object.assign({}, textsEdit.texts, { [modelData[0]]: text || null })
                        }
                    }
                }
            }
        }
    }
    Component {
        id: advancedTab
        ColumnLayout {
            spacing: 22
            SwitchRow {
                label: qsTr("Link only")
                hint: qsTr("Not on your page. Only people with the link can book it.")
                checked: root.draft.secret
                onToggled: on => root.set({ secret: on })
            }
            SwitchRow {
                label: qsTr("Ask me before each booking")
                hint: qsTr("A booking waits for your OK. You get a notification and an email.")
                checked: root.draft.config.requiresApproval
                onToggled: on => root.setConfig({ requiresApproval: on })
            }
            SwitchRow {
                label: qsTr("People can cancel or move it")
                hint: qsTr("Not within 24 hours of the start.")
                checked: root.draft.config.allowInviteeCancel && root.draft.config.allowInviteeReschedule
                onToggled: on => root.setConfig({ allowInviteeCancel: on, allowInviteeReschedule: on, changeNotice: on ? 1440 : 0 })
            }
            Group {
                label: qsTr("After booking")
                Segmented {
                    label: qsTr("After booking")
                    options: [{ value: "confirm", label: qsTr("Show a confirmation") }, { value: "link", label: qsTr("Go to a link") }]
                    value: root.draft.config.redirectUrl ? "link" : "confirm"
                    onActivated: v => root.setConfig({ redirectUrl: v === "link" ? (root.draft.config.redirectUrl || "https://") : null })
                }
                TextField {
                    visible: !!root.draft.config.redirectUrl
                    Layout.fillWidth: true
                    label: qsTr("Link")
                    hideLabel: true
                    text: root.draft.config.redirectUrl ?? ""
                    onTextChanged: if (root.draft.config.redirectUrl !== null) root.setConfig({ redirectUrl: text })
                }
            }
            BookingTextArea {
                Layout.fillWidth: true
                label: qsTr("Note on the confirmation")
                placeholderText: qsTr("For example: I will send an agenda the day before.")
                minLines: 2
                text: root.draft.config.confirmationNote
                onTextChanged: if (text !== root.draft.config.confirmationNote) root.setConfig({ confirmationNote: text })
            }
            ColumnLayout {
                visible: !!root.saved
                Layout.fillWidth: true
                spacing: 20
                Separator { Layout.fillWidth: true }
                Button {
                    objectName: "bookingDeleteType"
                    variant: "danger"; size: "sm"
                    text: qsTr("Delete event type")
                    onClicked: deleteDialog.open()
                }
            }
            Dialog {
                id: deleteDialog
                title: qsTr("Delete %1?").arg(root.draft.title)
                body: qsTr("Its link stops working. Bookings stay in your calendar.")
                confirmText: qsTr("Delete event type")
                danger: true
                onAccepted: {
                    Booking.edit(JSON.stringify({ op: "deleteEventType", id: root.draft.id }))
                    root.message(qsTr("Deleted “%1”.").arg(root.draft.title), "trash")
                    root.back()
                }
            }
        }
    }
}
