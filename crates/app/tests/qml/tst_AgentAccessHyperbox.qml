import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The access table's Change signatures row and Hyperbox group,
// with real clicks: Change signatures follows its base (Search and read), the account columns,
// All and Later like the other mail rows; the Hyperbox group has one box per row in the first
// column, and its group box sets the three with a note and Undo. Everything turns on Change
// signatures, Appearance and themes and Compose, mail list and snippets, never Privacy and
// notifications; Read only turns them off; no preset changes Later. With one account the
// Hyperbox boxes are in that account's column.
Item {
    id: test
    width: 900
    height: 1300
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    TestEvent { id: events }

    // Stored by the version before these rows: no signatures, no Hyperbox group.
    property var access: ({
        accounts: { "1": ["read", "flags", "see"], "2": ["see"] },
        later: ["read"]
    })
    property var notes: []

    function find(item, name) {
        if (item.objectName === name) return item
        for (const c of item.children) {
            const f = find(c, name)
            if (f) return f
        }
        return null
    }
    function box(row, col) { return find(table, "box:" + row + "/" + col) }
    function click(item) { events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }
    function has(col, action) { return (test.access.accounts[col] ?? []).includes(action) }
    function app() { return (test.access.hyperbox ?? []).slice().sort().join(",") }

    AgentAccessTable {
        id: table
        x: 20
        y: 20
        width: 720
        columns: [{ id: 1, name: "Gmail", tone: 1, calendar: true }, { id: 2, name: "Work", tone: 3, calendar: true }]
        access: test.access
        onEdited: (access, note) => {
            test.access = access
            test.notes.push(note)
        }
    }

    AgentAccessTable {
        id: single
        x: 20
        y: 20
        visible: false
        width: 720
        columns: [{ id: 7, name: "Gmail", tone: 1, calendar: true }]
        access: ({ accounts: { "7": ["read"] }, later: [], hyperbox: ["privacy"] })
    }

    Component.onCompleted: {
        check(box("signatures", "1").visible && !box("signatures", "1").checked && !box("signatures", "1").locked,
              "old access: Change signatures is off for Gmail")
        check(box("signatures", "2").locked, "Work has no Search and read: Change signatures is locked")
        check(!box("signatures", "later").locked && !box("signatures", "later").checked, "Later has Search and read: Change signatures is off, not locked")
        for (const k of ["app", "appearance", "compose", "privacy"]) {
            check(box(k, "all").visible && !box(k, "all").checked && !box(k, "all").mixed, k + ": one box, off")
            check(!box(k, "1").visible && !box(k, "2").visible && !box(k, "later").visible, k + ": no account or Later box")
        }
        // A real click on Change signatures for Gmail.
        click(box("signatures", "1"))
        check(has("1", "signatures") && !has("2", "signatures"), "Gmail gets Change signatures, Work does not")
        check(box("mail", "1").mixed && box("signatures", "all").mixed, "the group and All show a dash")
        // A real click on one Hyperbox box.
        click(box("appearance", "all"))
        check(app() === "appearance", "Appearance and themes is on: " + app())
        check(box("app", "all").mixed, "the Hyperbox group box shows a dash")
        check(test.notes[test.notes.length - 1] === "", "one box leaves no note")
        // The group box turns on the three, with a note.
        click(box("app", "all"))
        check(app() === "appearance,compose,privacy", "the group box turns on every Hyperbox box: " + app())
        check(test.notes[test.notes.length - 1] === "3 actions are now on for Hyperbox", "the note: " + test.notes[test.notes.length - 1])
        check(table.preset === "custom", "with Privacy on, no preset matches")
    }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "Undo on the note puts the group back", until: () => !!test.find(table, "agentBulkUndo") && test.find(table, "agentBulkUndo").visible,
              then: () => {
                  test.click(test.find(table, "agentBulkUndo"))
                  check(app() === "appearance", "Undo restores the Hyperbox boxes: " + app())
                  // Everything: signatures, appearance, compose; never privacy; Later stays.
                  table.choosePreset("all")
                  check(has("1", "signatures") && has("2", "signatures"), "Everything turns on Change signatures in every account")
                  check(app() === "appearance,compose", "Everything turns on Appearance and Compose, not Privacy: " + app())
                  check(JSON.stringify(test.access.later) === JSON.stringify(["read"]), "Later stays")
                  check(table.preset === "all", "the Select shows Everything")
                  test.click(box("privacy", "all"))
                  check(app() === "appearance,compose,privacy", "the person ticks Privacy alone")
                  check(table.preset === "custom", "then the access is Custom")
                  table.choosePreset("read")
                  check(app() === "" && !has("1", "signatures"), "Read only turns the new boxes off")
                  table.choosePreset("organize")
                  check(app() === "" && !has("1", "signatures"), "Read and organize turns the new boxes off")
                  check(JSON.stringify(test.access.later) === JSON.stringify(["read"]), "Later stays")
                  // One account: the Hyperbox boxes are in its column.
                  check(single.cols[0].key === "7", "no All column with one account")
                  check(test.find(single, "box:privacy/7").checked && !test.find(single, "box:appearance/7").checked, "the boxes sit in the account's column")
              } },
            { what: "the note's motion ends", until: () => true, then: () => {} },
        ]
    }
}
