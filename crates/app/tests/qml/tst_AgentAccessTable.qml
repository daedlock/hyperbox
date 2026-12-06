import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The access table of Settings › AI (board SettingsAgents) with
// real clicks and keys: the group and All boxes show on, off or a dash; a box whose base is off
// is locked and never changes; the base off clears its group in that column, with a note; All
// sets every account now and never Later; a preset sets the accounts now and never Later; Undo
// on the note puts the access back; Tab enters the table once, the arrows move by cell, Home
// and End go to the row's ends, Space sets the box.
Item {
    id: test
    width: 900
    height: 1100
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    TestEvent { id: events }

    property var access: ({
        accounts: { "1": ["read", "flags", "move", "trash", "draft", "signatures", "send", "see", "add"], "2": ["read", "flags", "move", "draft", "see"], "3": ["read", "draft"] },
        later: []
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
    function key(k, mods) { events.keyClick(k, mods ?? Qt.NoModifier, -1) }
    function has(col, action) { return (test.access.accounts[col] ?? []).includes(action) }

    Button { id: before; x: 20; y: 4; text: "Before" }
    AgentAccessTable {
        id: table
        x: 20
        y: 40
        width: 720
        columns: [{ id: 1, name: "Gmail", tone: 1, calendar: true }, { id: 2, name: "Fastmail", tone: 2, calendar: true },
                  { id: 3, name: "Work", tone: 3, calendar: false }]
        access: test.access
        onEdited: (access, note) => {
            test.access = access
            test.notes.push(note)
        }
    }

    Component.onCompleted: {
        check(table.preset === "custom", "the mix is Custom")
        check(box("mail", "1").checked && box("mail", "2").mixed && box("mail", "all").mixed, "group boxes: on for Gmail, a dash for Fastmail and All")
        check(box("trash", "3").checked === false && !box("trash", "3").locked, "Work: Delete is off, not locked (Search and read is on)")
        check(box("flags", "later").locked && box("see", "later").checked === false, "Later: everything locked under an empty base")
        check(!box("see", "3").visible && !box("cal", "3").visible, "Work has no calendar: no calendar boxes")
        check(box("send", "all").mixed && box("draft", "all").checked, "All: a dash where some accounts have it, on where all do")
        // A locked box changes nothing.
        click(box("trash", "later"))
        check(test.notes.length === 0 && test.access.later.length === 0, "a locked box never changes")
        // The base off: the column's group goes with it, with a note.
        click(box("read", "2"))
        check(!has("2", "read") && !has("2", "flags") && !has("2", "move") && !has("2", "draft") && has("2", "see"),
              "Fastmail's mail boxes are off; its calendar stays")
        check(test.notes[test.notes.length - 1] === "3 actions are now off for Fastmail", "the note: " + test.notes[test.notes.length - 1])
        check(box("flags", "2").locked, "Fastmail's other mail boxes are locked")
    }

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "Undo on the note puts Fastmail back", until: () => !!test.find(table, "agentBulkUndo") && test.find(table, "agentBulkUndo").visible,
              then: () => {
                  test.click(test.find(table, "agentBulkUndo"))
                  check(has("2", "read") && has("2", "flags") && has("2", "draft"), "Undo restores Fastmail's boxes")
                  // All on Delete: every account where it can be, never Later.
                  test.click(box("trash", "all"))
                  check(has("2", "trash") && has("3", "trash") && !test.access.later.includes("trash"), "All sets the accounts now, not Later")
                  check(test.notes[test.notes.length - 1] === "Delete is now on for 2 more accounts", "the note: " + test.notes[test.notes.length - 1])
                  test.click(box("trash", "all"))
                  check(!has("1", "trash") && !has("2", "trash") && !has("3", "trash"), "All again turns them all off")
                  // A preset: the accounts now, never Later.
                  test.access = Object.assign({}, test.access, { later: ["read"] })
                  table.choosePreset("read")
                  check(JSON.stringify(test.access.accounts["1"].slice().sort()) === JSON.stringify(["read", "see"])
                        && JSON.stringify(test.access.accounts["3"]) === JSON.stringify(["read"]), "Read only for every account (Work: no calendar)")
                  check(JSON.stringify(test.access.later) === JSON.stringify(["read"]), "Later stays")
                  check(table.preset === "read", "the Select shows Read only")
                  // Keyboard: one Tab stop for the whole table.
                  before.forceActiveFocus(Qt.TabFocusReason)
                  test.key(Qt.Key_Tab)
              } },
            { what: "Tab lands on the table once", until: () => test.find(table, "agentAccessGrid").activeFocus || test.find(table, "agentPreset").trigger.activeFocus,
              then: () => {
                  // The Preset select comes first; one more Tab enters the table.
                  if (!test.find(table, "agentAccessGrid").activeFocus) test.key(Qt.Key_Tab)
                  check(test.find(table, "agentAccessGrid").activeFocus, "the table has the focus")
                  table.moveTo(1, 1)
                  check(box("read", "1").forceState === "focus", "the current box shows the focus ring")
                  test.key(Qt.Key_Down)
                  test.key(Qt.Key_Right)
                  check(table.currentRow === 2 && table.currentCol === 2, "the arrows move by cell")
                  test.key(Qt.Key_Space)
                  check(has("2", "flags"), "Space sets the current box (Fastmail, Mark read and star)")
                  test.key(Qt.Key_End)
                  check(table.currentCol === table.cols.length - 1, "End goes to the row's last box")
                  test.key(Qt.Key_Home)
                  check(table.currentCol === 0, "Home goes to the row's first box")
                  test.key(Qt.Key_Tab)
                  check(!test.find(table, "agentAccessGrid").activeFocus, "Tab leaves the table in one step")
              } },
            { what: "the note's motion ends", until: () => true, then: () => {} },
        ]
    }
}
