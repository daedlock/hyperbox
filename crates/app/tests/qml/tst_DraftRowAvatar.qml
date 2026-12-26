import QtQuick
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. In Drafts, in the Outbox and in Scheduled the avatar of a row has
// the letters of the first person the mail goes to, not the T of "To".
Item {
    id: test
    readonly property bool busy: driver.busy
    width: 900
    height: 600

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function find(item, match) {
        if (!item) return null
        if (match(item)) return item
        for (const child of item.children) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }
    function letters(pane) {
        return [0, 1, 2].map(i => {
            const avatar = find(pane.listView.itemAtIndex(i), item => item instanceof Avatar)
            return find(avatar, item => item instanceof Label)?.text ?? "none"
        }).join()
    }

    DraftListModel {
        id: drafts
        active: true
        local: [{ id: "a", account: 1, thread: 9, kind: "reply", updated: 3, to: ["Lara Haddad"], subject: "Plan", snippet: "" },
                { id: "b", account: 1, thread: -1, kind: "new", updated: 2, to: ["Omar Farouk", "Noor Visser"], subject: "Budget", snippet: "" },
                { id: "c", account: 1, thread: -1, kind: "new", updated: 1, to: [], subject: "", snippet: "" }]
    }
    OutboxListModel {
        id: outbox
        active: true
        items: [{ id: 1, account: 1, subject: "Plan", to: ["Lara Haddad"], sendAt: 1800000000, state: "queued" },
                { id: 2, account: 1, subject: "Budget", to: ["Omar Farouk", "Noor Visser"], sendAt: 1800000100, state: "queued" },
                { id: 3, account: 1, subject: "", to: [], sendAt: 1800000200, state: "queued" }]
    }

    Column {
        ListPane { id: draftPane; width: 900; height: 300; plainRows: true; density: "comfortable"; model: drafts }
        ListPane { id: outboxPane; width: 900; height: 300; plainRows: true; density: "comfortable"; model: outbox }
    }

    StepDriver {
        id: driver
        steps: [
            { what: "the rows show", until: () => [draftPane, outboxPane].every(pane => pane.listView.itemAtIndex(2) !== null), then: () => {
                  check(letters(draftPane) === "LH,OF,?", "Drafts: " + letters(draftPane))
                  check(letters(outboxPane) === "LH,OF,?", "the Outbox: " + letters(outboxPane))
                  draftPane.density = outboxPane.density = "compact"
              } },
            { what: "the compact rows", then: () => {
                  check(letters(draftPane) === "L,O,?", "Drafts, compact: " + letters(draftPane))
                  check(letters(outboxPane) === "L,O,?", "the Outbox, compact: " + letters(outboxPane))
              } },
        ]
    }
}
