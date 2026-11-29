import QtQuick
import QtQuick.Layouts
import QtTest
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. ListRow: a click fires once; the title, its line and the chevron
// show; `selected` takes the pane's selected fill; a checkable row toggles and is a check box for
// screen readers; a hidden trailing part (a badge on some rows) takes no room from the line. Tabs: a click shows a tab, Left and Right move between tabs and wrap, an error
// shows a dot and is named. Button `tonal` turns primary when checked. Badge `icon` leads the text.
Item {
    id: test
    width: 700
    height: 600
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const child of item.children ?? []) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }
    TestEvent { id: events }
    property int clicks: 0
    property string tab: "basics"

    ColumnLayout {
        x: 20; y: 20; width: 600
        ListRow { id: row; Layout.fillWidth: true; text: "Working hours"; meta: "Mon–Fri, 9 AM – 5 PM"; onClicked: test.clicks += 1 }
        ListRow { id: picked; Layout.fillWidth: true; onCard: false; radius: Theme.radiusMd; chevron: false; selected: true; text: "Lena Fischer" }
        ListRow { id: checkRow; Layout.fillWidth: true; checkable: true; chevron: false; text: "Personal" }
        ListRow { id: plain; Layout.preferredWidth: 300; chevron: false; text: "Daniel Weber"; meta: "30 min meeting · Google Meet · Room 2" }
        ListRow {
            id: hiddenBadge
            Layout.preferredWidth: 300; chevron: false; text: "Daniel Weber"; meta: "30 min meeting · Google Meet · Room 2"
            trailing: [Badge { visible: false; text: "Needs your OK" }]
        }
        ListRow {
            id: shownBadge
            Layout.preferredWidth: 300; chevron: false; text: "Karim Mansour"; meta: "30 min meeting · Google Meet · Room 2"
            trailing: [Badge { text: "Needs your OK" }]
        }
        Tabs {
            id: tabs
            label: "Event type settings"
            options: [{ value: "basics", label: "Basics", error: true }, { value: "when", label: "When" }, { value: "limits", label: "Limits" }]
            value: test.tab
            onActivated: v => test.tab = v
        }
        Button { id: tonal; variant: "tonal"; text: "9:00 AM"; checkable: true }
        Badge { id: tag; icon: "lock"; text: "Link only" }
    }

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "a row's click", then: () => events.mouseClick(row, row.width / 2, row.height / 2, Qt.LeftButton, Qt.NoModifier, -1) },
            { what: "it fired once", then: () => {
                check(test.clicks === 1, "one click: " + test.clicks)
                check(row.height === 60, "a row is 60 px: " + row.height)
                check(!!find(row, i => i.name === "chevron-right"), "the chevron shows")
                check(!find(picked, i => i.name === "chevron-right"), "no chevron when off")
                check(picked.background.color === Theme.surfaceSelected, "a selected pane row has the selected fill")
                check(checkRow.Accessible.role === Accessible.CheckBox, "a checkable row is a check box")
                events.mouseClick(checkRow, 20, checkRow.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "the checkable row toggled", then: () => {
                check(checkRow.checked, "checked after a click")
                const when = find(tabs, i => i.text === "When" && i.clicked !== undefined)
                events.mouseClick(when, when.width / 2, when.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
              } },
            { what: "a click shows the tab", then: () => {
                check(test.tab === "when", "When shows: " + test.tab)
                const basics = find(tabs, i => i.text === "Basics" && i.clicked !== undefined)
                check(basics.Accessible.name === "Basics, has an error", "the error is named")
                find(tabs, i => i.text === "When" && i.clicked !== undefined).forceActiveFocus(Qt.TabFocusReason)
                events.keyClick(Qt.Key_Right, Qt.NoModifier, -1)
              } },
            { what: "Right moves on", then: () => {
                check(test.tab === "limits", "Limits shows: " + test.tab)
                events.keyClick(Qt.Key_Right, Qt.NoModifier, -1)
              } },
            { what: "it wraps", then: () => {
                check(test.tab === "basics", "back to Basics: " + test.tab)
                check(tonal.background.color === Theme.surfaceSelected, "tonal is filled with surface-selected")
                tonal.checked = true
                check(tonal.background.color === Theme.primary && tonal.foreground === Theme.fgOnPrimary, "checked tonal is primary")
                check(!!find(tag, i => i.name === "lock"), "the badge's icon shows")
                const line = row => find(row, i => i.text === "30 min meeting · Google Meet · Room 2")
                check(line(hiddenBadge).width === line(plain).width, "a hidden badge takes no room: " + line(hiddenBadge).width + " of " + line(plain).width)
                check(!line(hiddenBadge).truncated, "the line shows in full")
                check(line(shownBadge).width < line(plain).width - 60, "a badge that shows takes its room: " + line(shownBadge).width)
              } }
        ]
    }
}
