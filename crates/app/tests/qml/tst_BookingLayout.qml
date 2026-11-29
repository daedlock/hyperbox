import QtQuick
import QtQuick.Layouts
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The booking parts keep their size in a layout (the screen check
// of 2026-11-28). The drawings keep their own width: on the hours page "Your week" fell to about
// 100 px and its seven day columns lay on each other; the free times and the page card fell the same
// way on "Change calendars" and "Your page". Each drawing sits as those pages placed it: in a column
// that fills, beside a form that fills too. The week's day columns stay at least 36 px and their
// names apart; the free times' start labels never touch; the page card holds its rows. BookingGrid
// keeps the form at 360 px and the drawing at the rest, and puts the drawing under the form when the
// page is too narrow for both. A description of several lines shows every line (it showed only the
// first). The hours' times of different widths still line up from day to day. The bookings list
// in a 958 px pane (a 1280 px window with the sidebar) keeps its filter and export in the pane.
Item {
    id: test
    width: 1000
    height: 3000
    readonly property bool busy: driver.busy
    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function find(item, match, out = []) {
        if (!item || !item.visible) return out
        if (match(item)) out.push(item)
        for (const child of item.children ?? []) find(child, match, out)
        return out
    }
    // Where the glyphs of a centered or left-aligned label are, in `to`'s coordinates.
    function glyphs(label, to) {
        const p = label.mapToItem(to, 0, 0)
        const x = p.x + (label.horizontalAlignment === Text.AlignHCenter ? (label.width - label.contentWidth) / 2 : 0)
        return { left: x, right: x + label.contentWidth }
    }
    function apart(labels, to) {
        const boxes = labels.map(l => glyphs(l, to)).sort((a, b) => a.left - b.left)
        return boxes.every((b, i) => i === 0 || b.left >= boxes[i - 1].right)
    }

    // A form that fills by default (a layout with a part that fills), 360 px wide by choice.
    component Form: ColumnLayout {
        Layout.preferredWidth: 360
        Layout.alignment: Qt.AlignTop
        Item { Layout.fillWidth: true; implicitHeight: 20 }
    }

    ColumnLayout {
        width: 880
        spacing: 24
        RowLayout {
            Layout.fillWidth: true
            spacing: 48
            Form {}
            ColumnLayout {
                Layout.fillWidth: true
                Label { text: "Your week" }
                BookingWeek {
                    id: week
                    Layout.fillWidth: true
                    weekly: [[], [[540, 1020]], [[540, 1020]], [[540, 1020]], [[540, 1020]], [[540, 1020]], [[600, 840]]]
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            spacing: 48
            Form {}
            ColumnLayout {
                Layout.fillWidth: true
                Label { text: "How Hyperbox finds your free times" }
                BookingFreeTimes {
                    id: free
                    Layout.fillWidth: true
                    weekly: [[480, 1080]].concat([1, 2, 3, 4, 5, 6].map(() => [[480, 1080]]))
                    choices: [{ connectionId: "9", remoteId: "a", checkBusy: true }]
                }
            }
        }
        RowLayout {
            Layout.fillWidth: true
            spacing: 48
            Form {}
            ColumnLayout {
                Layout.fillWidth: true
                Label { text: "Your page" }
                BookingPageCard {
                    id: card
                    Layout.fillWidth: true
                    slug: "hossam"
                    name: "Hossam Saraya"
                    welcome: "Pick a time that works for you, or write to me if none of them do."
                    types: [{ title: "30 min meeting", meta: "30 min · Google Meet", color: 1 },
                            { title: "Consulting session", meta: "60 or 90 min · Example Street 1, Berlin", color: 3 }]
                }
            }
        }
        BookingGrid {
            id: grid
            Layout.fillWidth: true
            label: "Your week"
            // A form part that wants far more than its column.
            form: [Item { Layout.fillWidth: true; implicitWidth: 2000; implicitHeight: 40 }]
            drawing: [BookingWeek { id: gridWeek; Layout.fillWidth: true; weekly: week.weekly }]
        }
        BookingTextArea { id: description; Layout.preferredWidth: 470; label: "Description" }
        BookingHoursStep {
            id: hours
            Layout.preferredWidth: 360
            schedule: ({ timezone: Booking.zone, overrides: {},
                         weekly: [[], [[480, 720], [780, 1080]], [[540, 1020]], [[600, 1260]], [], [], []] })
        }
    }

    BookingList { id: bookings; y: 2560; width: 958; height: 400 }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            // The free times read the demo's busy times once at start; then the test's own.
            { what: "the drawings are made", until: () => driver.waited >= 1000, then: () => {
                // Free from 8 AM, then from 10:30 and 11:30: starts too close for a label each.
                free.busy = [{ account: 9, remoteId: "a", start: 600, end: 630 }, { account: 9, remoteId: "a", start: 660, end: 690 },
                             { account: 9, remoteId: "a", start: 900, end: 960 }]
              } },
            { what: "the week keeps its width", then: () => {
                check(week.width >= 352, "the week is at least 352 px: " + week.width)
                const days = find(week, i => i.ranges !== undefined && i.modelData !== undefined)
                check(days.length === 7, "seven day columns: " + days.length)
                check(days.every(d => d.width >= 36), "each day column is at least 36 px: " + days.map(d => Math.round(d.width)))
                const names = find(week, i => i.text !== undefined && i.contentWidth !== undefined && BookingKit.dayShort.includes(i.text))
                check(names.length === 7, "seven day names: " + names.length)
                check(names.every(n => n.contentWidth <= n.width), "each day name fits its column")
                check(apart(names, week), "the day names do not touch")
              } },
            { what: "the free times keep their width", then: () => {
                check(free.width >= 352, "the free times are at least 352 px: " + free.width)
                const starts = find(free, i => i.text !== undefined && i.contentWidth !== undefined && /^\d/.test(i.text) && i.font.weight === Font.Medium)
                check(starts.length >= 2, "free stretches have start labels: " + starts.map(s => s.text))
                check(apart(starts, free), "the start labels do not touch: " + starts.map(s => s.text + "@" + Math.round(glyphs(s, free).left)))
                check(find(free, i => i.contentWidth !== undefined && i.text !== undefined).every(l => l.mapToItem(free, 0, 0).x + Math.min(l.width, l.contentWidth) <= free.width + 1),
                      "every label is on the card")
              } },
            { what: "the page card keeps its width", then: () => {
                check(card.width >= 352, "the page card is at least 352 px: " + card.width)
                const rows = find(card, i => i.border !== undefined && i.implicitHeight === 56)
                check(rows.length === 2, "two event types: " + rows.length)
                check(rows.every(r => r.mapToItem(card, 0, 0).x + r.width <= card.width), "the event types are on the card")
              } },
            { what: "the grid's columns", then: () => {
                const form = grid.children[0], drawing = grid.children[1]
                check(!grid.stacked, "880 px holds both")
                check(form.width === 360, "the form is 360 px beside a part that fills: " + form.width)
                check(gridWeek.width === 880 - 360 - 48, "the drawing takes the rest: " + gridWeek.width)
                check(drawing.x === 360 + 48, "48 px apart: " + drawing.x)
                grid.Layout.fillWidth = false
                grid.Layout.preferredWidth = 1000
              } },
            { what: "a wider grid", until: () => grid.width === 1000, then: () => {
                check(grid.children[0].width === 360, "the form stays 360 px: " + grid.children[0].width)
                check(gridWeek.width === 1000 - 360 - 48, "the drawing takes the rest: " + gridWeek.width)
                grid.Layout.preferredWidth = 600
              } },
            { what: "a narrow grid stacks", until: () => grid.width === 600, then: () => {
                const form = grid.children[0], drawing = grid.children[1]
                check(grid.stacked, "600 px is too narrow for both")
                check(drawing.y >= form.y + form.height, "the drawing is under the form")
                check(drawing.x === 0 && gridWeek.width === 600, "the drawing takes the width: " + gridWeek.width)
                // Set as the editor sets it: after the box is made.
                description.text = "We go through the roadmap, the open questions from last quarter and what each team needs next. "
                    + "Bring the numbers you want to talk about. If you cannot make it, send someone who can decide for your team."
              } },
            { what: "a long description", until: () => description.input.lineCount > 2, then: () => {
                const input = description.input
                check(input.height >= input.contentHeight, "the text is as high as its lines: " + input.height + " of " + input.contentHeight)
                check(input.parent.parent.height >= input.contentHeight, "the box shows every line: " + input.parent.parent.height)
              } },
            { what: "the hours line up", then: () => {
                const starts = find(hours, i => i.objectName === "bookingStartTime")
                const ends = find(hours, i => i.objectName === "bookingEndTime")
                const removes = find(hours, i => i.objectName === "bookingRemoveRange")
                const xs = items => items.map(i => Math.round(i.mapToItem(hours, 0, 0).x))
                check(starts.length === 4 && ends.length === 4 && removes.length === 4, "four ranges: " + starts.length)
                check(new Set(starts.concat(ends).map(b => b.width)).size === 1, "every time is as wide as the widest: " + starts.concat(ends).map(b => b.width))
                check(new Set(xs(ends)).size === 1, "the ends start at one x: " + xs(ends))
                check(new Set(xs(removes)).size === 1, "the remove buttons are at one x: " + xs(removes))
              } },
            { what: "the bookings header fits its pane", then: () => {
                for (const name of ["bookingTypeFilter", "bookingExport"]) {
                    const item = find(bookings, i => i.objectName === name)[0]
                    const right = item.mapToItem(bookings, item.width, 0).x
                    check(right <= bookings.width, name + " ends in the pane: " + Math.round(right) + " of " + bookings.width)
                }
              } }
        ]
    }
}
