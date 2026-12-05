import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The setup's link step keeps its form in its own column at any
// window size: with three long free links (a Mac at 1540 × 820 showed the name field, the link
// field and the "Free links" chips running under the "Your page" card, and the card's note
// drawn over the chips), every part of the form stays left of the drawing, and the free links
// stay inside the form's width. An event type's editor keeps its preview at its own width beside
// the form, with wide rows in the form (six reminders) and with the form's one-column cap (a
// grid that starts in one column stayed there, capped by its form at 520 px).
Item {
    id: test
    readonly property bool busy: driver.busy
    onBusyChanged: if (!busy) app.close()
    BookingHarness { id: app }
    readonly property var kit: app.kit
    function check(ok, what) { app.check(ok, what) }
    LayoutAudit { id: audit }

    readonly property var links: ["hyperboxdemo-hyperboxdemo", "hyperboxdemo-meet", "hyperboxdemo-call"]
    function setup() { return app.named("bookingSetup") }
    function form() { return app.named("bookingSetupName")?.parent }
    function drawing() { return app.find(i => i.slug !== undefined && i.types !== undefined) }
    // Every visible item under `item`, the deepest first.
    function parts(item, out = []) {
        if (!item || !item.visible) return out
        for (const c of item.children ?? []) parts(c, out)
        if (item.width > 0 && item.height > 0) out.push(item)
        return out
    }
    function rightOf(item) { return item.mapToItem(null, item.width, 0).x }
    function leftOf(item) { return item.mapToItem(null, 0, 0).x }

    StepDriver {
        id: driver
        windows: app.main ? [app.main] : []
        timeout: 8000
        steps: [
            { what: "the app is up", until: () => !!app.main && !!app.shell(), then: () => {
                app.main.width = 1540
                app.main.height = 820
                Booking.useDemo("off")
              } },
            { what: "booking is off", until: () => kit.loaded && !kit.turnedOn && app.main.width === 1540, then: () => app.main.openBookingAt("settings") },
            { what: "Settings › Booking shows off", until: () => !!app.named("bookingSetUp"), then: () => app.click(app.named("bookingSetUp")) },
            { what: "step 1 opens", until: () => !!app.named("bookingSetupSlug") && app.named("bookingSlugState")?.text === qsTr("Free"), then: () => {
                const s = setup()
                s.suggestions = test.links
                s.slugState = "taken"
              } },
            { what: "three long free links show", until: () => app.all(i => i.objectName === "bookingSlugSuggestion").length === 3 && app.all(i => i.objectName === "bookingSlugSuggestion").every(b => b.width > 0) },
            { what: "the form stays in its column", then: () => {
                const card = drawing()
                const column = form()
                check(!!card && !!column, "the page card and the form are there")
                const edge = leftOf(card)
                for (const part of parts(column))
                    check(rightOf(part) <= edge + 0.5, `${part.objectName || part} ends at ${Math.round(rightOf(part))}, past the card's left edge ${Math.round(edge)}`)
                const chips = app.all(i => i.objectName === "bookingSlugSuggestion")
                check(chips.every(c => rightOf(c) <= rightOf(column) + 0.5 && leftOf(c) >= leftOf(column) - 0.5),
                      "the free links stay inside the form: " + chips.map(c => Math.round(leftOf(c)) + "–" + Math.round(rightOf(c))).join(", ") + " in " + Math.round(leftOf(column)) + "–" + Math.round(rightOf(column)))
                check(chips.every(c => !c.contentItem?.truncated), "no free link is cut")
                const lines = audit.run(app.main, null)
                check(lines.length === 0, "the layout audit finds nothing: " + lines.join(" | "))
                Booking.useDemo("on")
              } },
            { what: "booking is on", until: () => kit.turnedOn, then: () => app.main.openBookingAt("et:et1") },
            { what: "the editor opens", until: () => !!app.named("bookingEditor") && !!app.named("bookingEditorGrid"), then: () => {
                const e = app.named("bookingEditor")
                e.set({ title: "Quarterly planning review with the whole product and design team" })
                e.setConfig({ reminders: [2880, 1440, 120, 60, 30, 10].map(m => ({ before: m, to: "invitee" })) })
                app.named("bookingTabs").activated("notify")
              } },
            { what: "the preview keeps its column", until: () => app.named("bookingTabs").value === "notify" && driver.waited > 300, then: () => {
                const grid = app.named("bookingEditorGrid")
                const preview = app.named("bookingPreview")
                check(grid.columns === 2, "the form and the preview sit side by side: " + grid.columns + " columns at " + Math.round(grid.width))
                check(Math.round(preview.width) === 320, "the preview is 320 px wide: " + Math.round(preview.width))
                const form = grid.children[0]
                check(leftOf(preview) >= rightOf(form) + 31, "the preview is 32 px right of the form: " + Math.round(leftOf(preview)) + " vs " + Math.round(rightOf(form)))
                for (const part of parts(form))
                    check(rightOf(part) <= leftOf(preview) + 0.5, `${part.objectName || part} ends at ${Math.round(rightOf(part))}, past the preview's left edge ${Math.round(leftOf(preview))}`)
              } }
        ]
    }
}
