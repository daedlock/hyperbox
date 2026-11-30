import QtCore
import QtQuick
import QtTest
import QtQuick.Templates as T
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Captures of the Booking app artboards (Hyperbox Screens canvas, page "Booking app") and of the
// booking pages and states that have no artboard, on the real window (Main.qml) in the demo,
// islands layout, with the demo booking service (no network, no real account). The out file's
// name picks the board, the theme and the window size:
//   HYPERBOX_CAPTURE_TZ=Europe/Berlin hyperbox-capture file://$PWD/crates/app/tests/capture/BookingApp.qml \
//       <dir>/BookAppHubDark.png 1440 900 dark
//   … <dir>/Hours-light-1890x992.png 1890 992 light
// HubFull is 1440 × 1720. A name that ends in "xfull" (Hours-dark-1440xfull.png) grows the
// window until the page needs no scrolling.
// Before it saves, the capture prints what it finds wrong in the layout ("layout: …" lines):
// text wider than its box, controls the window cuts off, items of one layout on top of each
// other, and parts squeezed to less than half their own width.
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property string out: args[2]
    readonly property string file: String(out).split("/").pop().replace(/\.png$/, "")
    // "<Board>-<dark|light>-<w>x<h|full>" or the artboard names "BookApp<Board><Dark|Light>".
    readonly property var parts: file.match(/^(\w+)-(dark|light)-(\d+)x(\d+|full)$/)
    readonly property string theme: parts ? parts[2] : file.endsWith("Light") ? "light" : "dark"
    readonly property string board: parts ? parts[1] : file.replace(/^BookApp/, "").replace(/(Dark|Light)$/, "")
    readonly property bool full: !!parts && parts[4] === "full"
    readonly property int windowWidth: Number(args[3] ?? 1440)
    readonly property int windowHeight: Number(args[4] ?? 900)

    // Main reads these at start. A Settings property is written later, on a timer (sync() does
    // not write it): setValue() writes at once.
    Settings { id: look; location: AppInfo.settingsFile; category: "appearance" }
    Component.onCompleted: {
        look.setValue("theme", test.theme)
        look.setValue("layout", "islands")
        look.setValue("motion", "full")
        look.sync()
        mainLoader.active = true
    }
    Loader {
        id: mainLoader
        active: false
        sourceComponent: Main { width: test.windowWidth; height: test.windowHeight }
    }
    readonly property var main: mainLoader.item
    TestEvent { id: input }

    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const child of item.children ?? []) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }
    function findAll(item, match, out = []) {
        if (!item || !item.visible) return out
        if (match(item)) out.push(item)
        for (const child of item.children ?? []) findAll(child, match, out)
        return out
    }
    function root() { return main ? main.contentItem : null }
    // The window's content and its popups (the overlay of Main's window, through a probe in it).
    Item { id: probe; parent: test.main ? test.main.contentItem : null; readonly property var overlay: T.Overlay.overlay }
    function overlay() { return { visible: true, children: [main.contentItem, probe.overlay].filter(i => !!i) } }
    function named(name) { return find(overlay(), i => i.objectName === name) }
    function labelled(text) { return find(overlay(), i => i.clicked !== undefined && i.text === text) }
    function reveal(item) {
        for (let p = item.parent; p; p = p.parent) {
            if (p.flickableDirection === undefined || !p.contentItem) continue
            const y = item.mapToItem(p.contentItem, 0, 0).y
            if (y < p.contentY || y + item.height > p.contentY + p.height)
                p.contentY = Math.max(0, Math.min(p.contentHeight - p.height, y - p.height / 3))
        }
    }
    function click(item) {
        if (!item || !item.visible || !item.enabled) return false
        reveal(item)
        input.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
        return true
    }
    function hover(item) {
        if (!item) return false
        input.mouseMove(item, item.width / 2, item.height / 2, -1, Qt.NoButton, Qt.NoModifier)
        return true
    }
    function typeInto(field, text) {
        field.input.forceActiveFocus()
        field.text = text
        return true
    }
    readonly property var kit: BookingKit

    // The demo's booking state for the board.
    readonly property string demo: ({
        Off: "off", Resume: "off", SetupLink: "off", SetupLinkTaken: "off", SetupOffline: "off", SetupCalendars: "off",
        SetupHours: "off", SetupHoursPick: "off", SetupHoursOffline: "off", SetupTurning: "off", SetupError: "off",
        Done: "fresh", DoneReply: "fresh", HubNew: "fresh", BookingsEmpty: "fresh", CalendarOff: "off", ComposeMenuOff: "off"
    })[board] ?? "on"
    readonly property bool settings: ["Off", "Resume", "Done", "DoneReply", "TurnOff", "Recovery"].includes(board)
        || ["Setup", "Hub", "Editor", "Hours", "ChangeCalendars", "YourPage"].some(s => board.startsWith(s))
    readonly property bool calendar: !settings && (board.startsWith("Calendar") || board.startsWith("Card") || board.startsWith("Bookings"))
    readonly property var page: settings ? find(overlay(), i => i.objectName === "bookingSettingsPage") : null
    // The pages of Settings › Booking that open from the settings (the hub), with their button.
    readonly property var hubButtons: ({ Hours: "bookingHoursRow", HoursNew: "bookingNewHours", HoursLong: "bookingHoursRow", HoursAddDate: "bookingHoursRow",
        ChangeCalendars: "bookingChangeCalendars", YourPage: "bookingEditPage", YourPageTaken: "bookingEditPage", EditorNew: "bookingNewEventType" })
    readonly property var hubPages: ({ bookingHoursRow: "hours", bookingNewHours: "hours", bookingChangeCalendars: "calendars",
        bookingEditPage: "page", bookingNewEventType: "editor" })

    function shoot() {
        audit()
        main.contentItem.grabToImage(result => {
            if (!result.saveToFile(test.out)) console.error("cannot write " + test.out)
            Qt.quit()
        })
    }
    // A setup at `step`, made from the defaults (the "Set up booking" click).
    function setupAt(step) {
        if (!kit.setup) return false
        if (kit.setup.step !== step) Booking.call("saveSetup", JSON.stringify(Object.assign({}, kit.setup, { step: step })))
        return true
    }

    StepDriver {
        id: driver
        windows: test.main ? [test.main] : []
        timeout: 8000
        steps: [
            { what: "the window is up", until: () => !!test.main && !!test.root(), then: () => { test.main.width = test.windowWidth; test.main.height = test.windowHeight } },
            { what: "its size", until: () => test.main.width === test.windowWidth && test.main.height === test.windowHeight },
            { what: "the demo state", then: () => Booking.useDemo(test.demo) },
            { what: "the state shows", until: () => kit.loaded && kit.turnedOn === (test.demo !== "off") },
            { what: "network", then: () => {
                if (["SetupOffline", "SetupHoursOffline", "HubOffline"].includes(test.board)) Booking.useDemo("offline")
                if (test.board === "HubUnreachable") Booking.useDemo("unreachable")
                if (test.board === "HubPaused") Booking.useDemo("paused")
                if (test.board === "HubCalError") Booking.useDemo("calError")
                if (test.board === "Recovery") Booking.useDemo("auth")
                if (test.board === "SetupError") Booking.useDemo("failAccess")
                if (test.board === "SetupTurning") Booking.useDemo("holdAccess")
            } },
            { what: "the service answers", then: () => { if (test.board !== "Recovery") Booking.reload() } },
            { what: "a setup", then: () => { if (test.demo === "off" && !["Off", "CalendarOff", "ComposeMenuOff"].includes(test.board) && !kit.setup) Booking.call("setup", "{}") } },
            { what: "the setup exists", until: () => test.demo !== "off" || ["Off", "CalendarOff", "ComposeMenuOff"].includes(test.board) || !!kit.setup },
            { what: "its step", until: () => {
                if (test.demo !== "off" || !kit.setup) return true
                const step = test.board === "Resume" ? 3 : test.board.startsWith("SetupCalendars") ? 2
                    : test.board.startsWith("SetupHours") || test.board === "SetupTurning" || test.board === "SetupError" ? 3 : 1
                return test.setupAt(step)
            } },
            { what: "the screen", then: () => test.open() },
            { what: "the screen is there", until: () => test.ready() },
            { what: "the board's state", until: () => test.act(0) },
            { what: "then", until: () => test.act(1) },
            { what: "then", until: () => test.act(2) },
            { what: "then", until: () => test.act(3) },
            { what: "the screen settles (checks answer, motions end)", until: () => driver.waited >= 1200 },
            { what: "the whole page", until: () => test.grow() },
            { what: "the page settles", until: () => !test.full || driver.waited >= 600 },
            { what: "the capture", then: () => Qt.callLater(test.shoot) }
        ]
    }

    function open() {
        if (settings) {
            const page = board.startsWith("Editor") && board !== "EditorNew" ? "editor"
                : board.startsWith("Setup") ? "setup" : board.startsWith("Done") ? "done" : "auto"
            main.openBookingAt(page === "editor" ? "et:et1" : "settings")
            Qt.callLater(() => {
                const p = find(overlay(), i => i.objectName === "bookingSettingsPage")
                if (!p) return
                if (page === "setup" || page === "done") p.open(page)
                if (board === "DoneReply") p.reply = "Lena"
            })
        } else if (calendar) {
            main.requestWorkspace(true)
            if (board.startsWith("Bookings")) Qt.callLater(() => main.openBookingAt("bookings"))
        }
    }
    function ready() {
        if (settings) {
            const p = find(overlay(), i => i.objectName === "bookingSettingsPage")
            return !!p && p.visible && !!p.shown
        }
        if (calendar) return board.startsWith("Bookings") ? !!named("bookingList") : !!named("bookingPanel") || !!calendarPage()?.compact
        return !!find(overlay(), i => i.objectName === "threadList" || i.listPane !== undefined)
    }
    // The calendar page; in a compact window its panel (with Booking) is behind the navigation.
    function calendarPage() { return find(overlay(), i => i.navigationOpen !== undefined && i.compact !== undefined) }
    function showPanel() {
        const p = calendarPage()
        if (p?.compact) p.navigationOpen = true
        return !!named("bookingPanel")
    }
    // A page of Settings › Booking, opened with its button on the settings; through the page when
    // the window is too narrow to show the button.
    function openFromHub() {
        const name = hubButtons[board]
        const to = hubPages[name]
        return [() => {
            const button = named(name)
            if (button && button.mapToItem(null, button.width / 2, 0).x < main.width) return click(button)
            page.open(to, to === "hours" && name === "bookingHoursRow" ? kit.schedules[0].id : "")
            return true
        }, () => page?.shown === to]
    }
    function tab(label) { return () => click(find(named("bookingTabs"), i => i.clicked !== undefined && i.text === label)) }
    function editor() { return named("bookingEditor") }
    // An event type with a lot in it: a long name and description, every place, many questions
    // and reminders.
    function fillEditor() {
        const e = editor()
        if (!e) return false
        e.set({ title: "Quarterly planning review with the whole product and design team",
                description: "We go through the roadmap, the open questions from last quarter and what each team needs next. "
                    + "Bring the numbers you want to talk about. If you cannot make it, send someone who can decide for your team." })
        e.setConfig({ durations: [15, 20, 30, 45, 60, 90],
                      locations: [{ kind: "address", value: "Example Street 1, 10115 Berlin, second floor, ring twice" }, { kind: "meet" }, { kind: "phone_invitee" }, { kind: "phone_host" }],
                      questions: [{ id: "q1", label: "What would you like to talk about?", kind: "text", required: true },
                                  { id: "q2", label: "Which team are you on, and who else from your team should join this call?", kind: "line", required: false },
                                  { id: "q3", label: "Phone number", kind: "phone", required: false },
                                  { id: "q4", label: "Anything we should read before?", kind: "text", required: false }],
                      reminders: [{ before: 2880, to: "invitee" }, { before: 1440, to: "invitee" }, { before: 120, to: "invitee" },
                                  { before: 60, to: "invitee" }, { before: 30, to: "invitee" }, { before: 10, to: "invitee" }] })
        return true
    }
    // Hours with two ranges on some days and four dates with other hours.
    function fillHours() {
        const step = named("bookingHoursStep")
        if (!step) return false
        step.edited(Object.assign({}, step.schedule, {
            weekly: [[], [[480, 720], [780, 1080]], [[540, 1020]], [[480, 720], [780, 1260]], [[540, 1020]], [[540, 780]], [[600, 840]]],
            overrides: { "2026-12-24": [], "2026-12-25": [], "2026-12-31": [[540, 720]], "2027-01-01": [] }
        }))
        return true
    }
    function view(label) { return () => click(find(named("bookingViews"), i => i.clicked !== undefined && i.text === label)) }
    // The board's own steps: true when the step is done (and the next one may run).
    function act(n) {
        const steps = ({
            SetupLinkTaken: [() => { const f = named("bookingSetupSlug"); return !!f && typeInto(f, "meet") }, () => named("bookingSlugState")?.text === qsTr("Taken")],
            SetupHoursPick: [() => {
                const wed = find(overlay(), i => i.objectName === "bookingEndTime" && i.dayIndex === 3)
                return !!wed && click(wed)
            }],
            SetupTurning: [() => click(named("bookingSetupNext")), () => kit.turning?.step === 2],
            SetupError: [() => click(named("bookingSetupNext")), () => !!kit.turning && kit.turning.error !== ""],
            HubMenu: [() => click(named("bookingLinkMore"))],
            HubLoading: [() => { Booking.useDemo("loading"); return true }],
            TurnOff: [() => click(named("bookingTurnOff")), () => { const hub = named("bookingHub"); if (hub) hub.contentY = 0; return true }],
            Hours: openFromHub(),
            HoursNew: openFromHub(),
            HoursLong: [...openFromHub(), () => fillHours()],
            HoursAddDate: [...openFromHub(), () => click(named("bookingAddDate")), () => (probe.overlay?.children ?? []).some(p => p.visible && p.height > 200)],
            // Hours that no event type uses, and the question before they go.
            HoursDelete: [() => {
                Booking.edit(JSON.stringify({ op: "putSchedule", schedule: { id: "s-weekends", name: "Weekends", timezone: "Europe/Berlin",
                    weekly: [[[600, 840]], [], [], [], [], [], [[600, 840]]], overrides: {} } }))
                return true
            }, () => !!kit.schedule("s-weekends") && (page.open("hours", "s-weekends"), true),
                () => page?.shown === "hours" && click(named("bookingDeleteHours")), () => (probe.overlay?.children ?? []).some(p => p.visible && p.height > 100 && p.opacity === 1)],
            ChangeCalendars: openFromHub(),
            YourPage: openFromHub(),
            YourPageTaken: [...openFromHub(), () => {
                const f = find(page, i => i.input !== undefined && i.label === qsTr("Link"))
                return !!f && typeInto(f, "meet")
            }, () => !!find(page, i => i.input !== undefined && i.label === qsTr("Link") && i.error !== "")],
            EditorNew: openFromHub(),
            EditorDirty: [() => { const e = editor(); return !!e && (e.setConfig({ durations: [30, 60] }), true) },
                () => { const tabs = named("bookingTabs"); return !!tabs && (tabs.activated("when"), true) },
                () => { const seg = named("bookingIncrement"); return !!seg && (seg.activated(15), true) }],
            // Save once the unsaved bar has risen (a click on a moving bar can miss).
            EditorError: [() => { const f = named("bookingEditorSlug"); return !!f && typeInto(f, "intro-call") }, () => named("bookingEditorBar")?.opacity === 1 && driver.waited >= 400,
                () => click(named("bookingEditorSave"))],
            EditorWhen: [tab(qsTr("When"))],
            EditorLimits: [tab(qsTr("Limits"))],
            EditorQuestions: [tab(qsTr("Questions"))],
            EditorQuestion: [tab(qsTr("Questions")), () => click(labelled(qsTr("Add a question"))), () => !!find(probe.overlay, i => i.text === qsTr("Add a question"))],
            EditorNotify: [tab(qsTr("Notifications"))],
            EditorTexts: [tab(qsTr("Notifications")), () => click(labelled(qsTr("Edit texts"))), () => !!find(probe.overlay, i => i.text === qsTr("Email texts"))],
            EditorAdvanced: [tab(qsTr("Advanced"))],
            EditorLong: [() => fillEditor()],
            EditorLongQuestions: [() => fillEditor(), tab(qsTr("Questions"))],
            EditorLongNotify: [() => fillEditor(), tab(qsTr("Notifications"))],
            Calendar: [() => showPanel()],
            CalendarOff: [() => showPanel()],
            Card: [() => openCard("Lena")],
            CardMove: [() => openCard("Lena"), () => click(named("bookingReschedule")), () => {
                const slots = []
                const collect = item => { if (!item || !item.visible) return; if (item.objectName === "bookingMoveSlot") slots.push(item); for (const c of item.children ?? []) collect(c) }
                collect(overlay())
                return slots.length >= 4 && click(slots[3])
            }],
            CardAsk: [() => openCard("Lena"), () => click(named("bookingAskReschedule"))],
            CardCancel: [() => openCard("Lena"), () => click(named("bookingCancel"))],
            CardPast: [() => openCard("Omar")],
            BookingsSelected: [() => { const rows = findAll(overlay(), i => i.objectName === "bookingRow"); return rows.length > 2 && click(rows[2]) }],
            BookingsPending: [view(qsTr("Needs your OK"))],
            BookingsPast: [view(qsTr("Past"))],
            BookingsCanceled: [view(qsTr("Canceled"))],
            BookingsMove: [() => click(named("bookingDetailReschedule"))],
            BookingsAsk: [() => click(named("bookingDetailAsk"))],
            BookingsCancel: [() => click(named("bookingDetailCancel"))],
            BookingsNoMatch: [() => { const f = named("bookingSearch"); return !!f && typeInto(f, "nobody here") }],
            ComposeMenu: [() => openReply(), () => click(named("replyMore")), () => hover(find(overlay(), i => i.subMenu !== undefined && i.subMenu !== null && i.text === qsTr("Insert booking link"))), () => !!named("bookingInsertLink")],
            ComposeMenuOff: [() => openReply(), () => click(named("replyMore"))],
            ComposeShare: [() => openReply(), () => { shell()?.compose.shareBookingTimes(); return true }, () => pickTimes()],
            ComposeInserted: [() => openReply(), () => { shell()?.compose.shareBookingTimes(); return true }, () => pickTimes(), () => click(named("bookingShareInsert"))]
        })[board] ?? []
        return n >= steps.length ? true : steps[n]()
    }
    function shell() { return find(overlay(), i => i.compose !== undefined && i.listPane !== undefined) }
    function openCard(who) {
        const block = find(overlay(), i => i.booked === true && String(i.occurrence?.title ?? "").startsWith(who))
        return !!block && click(block)
    }
    function openReply() {
        const reply = find(overlay(), i => i.objectName === "replyButton" || i.text === qsTr("Reply"))
        return !!reply && click(reply)
    }
    function pickTimes() {
        const slots = []
        const collect = item => { if (!item || !item.visible) return; if (item.objectName === "bookingShareSlot") slots.push(item); for (const c of item.children ?? []) collect(c) }
        collect(overlay())
        if (slots.length < 8) return false
        click(slots[1]); click(slots[6]); click(slots[slots.length - 4])
        return true
    }

    // "xfull": the window grows until the page's own scroller has nothing left to scroll; true
    // when it fits.
    function grow() {
        if (!full) return true
        const scope = settings ? page : named("bookingList")
        let more = 0
        for (const f of findAll(scope, i => i.flickableDirection !== undefined && i.contentHeight !== undefined))
            more = Math.max(more, Math.ceil(f.contentHeight + (f.topMargin ?? 0) + (f.bottomMargin ?? 0) - f.height))
        if (more <= 0) return true
        main.height += more
        return false
    }

    // What looks broken in the layout, printed as "layout: <what>: <item> …" lines.
    function audit() {
        const w = main.width
        const name = item => item.objectName || String(item).replace(/(_QMLTYPE_\d+|_QML_\d+)?\(0x[0-9a-f]+.*$/, "").replace(/^QQuick/, "")
        const path = item => {
            const out = []
            for (let p = item, n = 0; p && n < 4; p = p.parent, n++) out.unshift(name(p))
            return out.join(" › ")
        }
        const where = (item, r) => `${path(item)} (${Math.round(r.x)}, ${Math.round(r.y)} ${Math.round(r.width)}×${Math.round(r.height)})`
        const said = new Set()
        const say = text => { if (!said.has(text)) { said.add(text); console.warn("layout: " + text) } }
        const isText = item => item.text !== undefined && item.contentWidth !== undefined && item.wrapMode !== undefined && item.elide !== undefined
        const isControl = item => item.clicked !== undefined && item.text !== undefined
        const texts = []
        // `clip`: the part of the window the item can draw in (its clipping parents and the window).
        const walk = (item, clip, scrolls, card, layer) => {
            if (item === probe.overlay) return // its popups are layers of their own
            if (!item || !item.visible || item.opacity === 0 || item.width <= 0 && item.height <= 0 && !(item.children?.length)) return
            const r = item.mapToItem(null, 0, 0, item.width, item.height)
            const shown = r.y + r.height > clip.top && r.y < clip.bottom && r.x + r.width > clip.left && r.x < clip.right
            if (shown && isText(item) && item.text !== "") {
                const label = `“${String(item.text).replace(/<[^>]+>/g, "").slice(0, 40)}”`
                if (item.wrapMode === Text.NoWrap && item.elide === Text.ElideNone && item.contentWidth > item.width + 1)
                    say(`text wider than its box: ${label} ${where(item, r)}, needs ${Math.ceil(item.contentWidth)}`)
                else if (item.wrapMode !== Text.NoWrap && item.contentWidth > item.width + 1)
                    say(`a word wider than its box: ${label} ${where(item, r)}, needs ${Math.ceil(item.contentWidth)}`)
                if (item.contentHeight > item.height + 2 && item.maximumLineCount > 1000)
                    say(`text taller than its box: ${label} ${where(item, r)}, needs ${Math.ceil(item.contentHeight)}`)
                if (item.truncated) say(`elided: ${label} ${where(item, r)}`)
                // Where the glyphs are, by the text's alignment.
                const cw = Math.min(item.contentWidth, item.elide === Text.ElideNone ? item.contentWidth : r.width)
                const ch = item.contentHeight
                const gx = r.x + (item.horizontalAlignment === Text.AlignHCenter ? (r.width - cw) / 2 : item.horizontalAlignment === Text.AlignRight ? r.width - cw : 0)
                const gy = r.y + (item.verticalAlignment === Text.AlignVCenter ? (r.height - ch) / 2 : item.verticalAlignment === Text.AlignBottom ? r.height - ch : 0)
                texts.push({ item: item, label: label, layer: layer, x: gx, y: gy, right: gx + cw, bottom: gy + ch, clip: clip })
            }
            if (shown && !scrolls && (isText(item) && item.text !== "" || isControl(item)) && (r.x + Math.min(r.width, item.contentWidth ?? r.width) > clip.right + 1 || r.x < clip.left - 1))
                say(`cut off at the side: ${where(item, r)}, can show ${Math.round(clip.left)}–${Math.round(clip.right)}`)
            if (shown && !isText(item) && item.implicitWidth > 40 && item.width < item.implicitWidth / 2 && item.width > 0)
                say(`squeezed: ${where(item, r)}, its own width is ${Math.round(item.implicitWidth)}`)
            // A card's content stays on the card (a Surface, or a filled, rounded Rectangle); a
            // focus ring draws around its control on purpose.
            if (/^(FocusRing|Rings)/.test(name(item))) return
            if (shown && card && (isText(item) && item.text !== "" || isControl(item) || item.border !== undefined && item.width > 0)
                    && (r.x + Math.min(r.width, item.contentWidth ?? r.width) > card.right + 1 || r.x < card.left - 1))
                say(`spills out of its card: ${where(item, r)}, the card is ${Math.round(card.left)}–${Math.round(card.right)}`)
            // Items of one layout or positioner never overlap (a control's own parts do).
            if (shown && item.spacing !== undefined && item.contentItem === undefined && item.background === undefined) {
                const kids = (item.children ?? []).filter(c => c.visible && c.opacity > 0 && c.width > 0 && c.height > 0)
                for (let a = 0; a < kids.length; a++)
                    for (let b = a + 1; b < kids.length; b++) {
                        const ka = kids[a], kb = kids[b]
                        const dx = Math.min(ka.x + ka.width, kb.x + kb.width) - Math.max(ka.x, kb.x)
                        const dy = Math.min(ka.y + ka.height, kb.y + kb.height) - Math.max(ka.y, kb.y)
                        if (dx > 1 && dy > 1) say(`overlap: ${path(ka)} and ${name(kb)} in ${name(item)} (${Math.round(dx)}×${Math.round(dy)})`)
                    }
            }
            const inner = item.clip ? { left: Math.max(clip.left, r.x), right: Math.min(clip.right, r.x + r.width), top: Math.max(clip.top, r.y), bottom: Math.min(clip.bottom, r.y + r.height) } : clip
            const sideways = scrolls || item.flickableDirection !== undefined && item.contentWidth > item.width + 1
            // A Surface's content is in its last child; the shadows around it are not content.
            const isCard = item.level !== undefined && item.content !== undefined || item.radius > 0 && item.border !== undefined && item.color.a > 0
            const inCard = isCard ? { left: r.x, right: r.x + r.width } : card
            const kids = item.level !== undefined && item.content !== undefined ? [item.children[item.children.length - 1]] : item.children ?? []
            for (const child of kids) walk(child, inner, sideways, inCard, layer)
        }
        // The window's content is one layer, and each popup another: a popup covers the page. (Qt
        // keeps the overlay in the content item.)
        const window = { left: 0, right: w, top: 0, bottom: main.height }
        walk(main.contentItem, window, false, null, main.contentItem)
        for (const popup of probe.overlay?.children ?? []) walk(popup, window, false, null, popup)
        // Two texts never draw on each other (a placeholder shows only while its field is empty).
        for (let a = 0; a < texts.length; a++)
            for (let b = a + 1; b < texts.length; b++) {
                const ta = texts[a], tb = texts[b]
                if (ta.layer !== tb.layer) continue
                const dx = Math.min(ta.right, tb.right, ta.clip.right, tb.clip.right) - Math.max(ta.x, tb.x, ta.clip.left, tb.clip.left)
                const dy = Math.min(ta.bottom, tb.bottom, ta.clip.bottom, tb.clip.bottom) - Math.max(ta.y, tb.y, ta.clip.top, tb.clip.top)
                if (dx > 2 && dy > 2) say(`texts on each other: ${ta.label} ${path(ta.item)} and ${tb.label} ${path(tb.item)} (${Math.round(dx)}×${Math.round(dy)} at ${Math.round(Math.max(ta.x, tb.x))}, ${Math.round(Math.max(ta.y, tb.y))})`)
            }
    }
}
