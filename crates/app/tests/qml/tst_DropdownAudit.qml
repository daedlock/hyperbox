import QtQuick
import QtTest
import QtQuick.Templates as T
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Exercise the actual rail and panel, command palette, and attachment hit targets.
Item {
    id: test
    readonly property bool busy: driver.busy
    property int downloads: 0
    readonly property var overlay: T.Overlay.overlay

    TestEvent { id: events }
    QtObject { id: fakeWindow; signal closing(var event); function close() {} }
    Component.onCompleted: shell.compose.window = fakeWindow
    RailedShell {
        id: workspace
        anchors.fill: parent
        Component.onCompleted: shell.sidebarExpanded = true
    }
    readonly property var shell: workspace.shell
    Attachment {
        id: file
        anchors.centerIn: parent
        name: "invoice.pdf"
        size: "40 KB"
        visible: driver.step >= 7
        onDownloadClicked: test.downloads++
    }

    function find(item, match) {
        for (const child of item.children) {
            if (!child.visible || !child.opacity) continue
            if (match(child)) return child
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }
    function button(item, label) {
        return find(item, child => child.clicked !== undefined && (child.text === label || child.Accessible.name === label))
    }
    function click(item, button = Qt.LeftButton) {
        events.mouseClick(item, item.width / 2, item.height / 2, button, Qt.NoModifier, -1)
    }
    StepDriver {
        id: driver
        interval: 30
        timeout: 4000
        steps: [
            { what: "expanded More", until: () => shell.nav.accounts.length > 0 && button(workspace, "More"), then: () => click(button(workspace, "More")) },
            { what: "More has the palette", until: () => button(overlay, "Command palette"), then: () => click(button(overlay, "Command palette")) },
            { what: "palette opens", until: () => find(overlay, c => c.Accessible.name === "Command palette"),
              then: () => {
                  for (const c of "shortcuts") events.keyClickChar(c, Qt.NoModifier, -1)
                  events.keyClick(Qt.Key_Return, Qt.NoModifier, -1)
              } },
            { what: "palette runs Keyboard shortcuts", until: () => find(overlay, c => c.Accessible.name === "Keyboard shortcuts" && c.Accessible.role === Accessible.Dialog),
              then: () => click(button(find(overlay,c => c.Accessible.name === "Keyboard shortcuts" && c.Accessible.role === Accessible.Dialog), "Close")) },
            { what: "collapse sidebar", until: () => !shell.globalMenusOpen && button(workspace, "Collapse sidebar"),
              then: () => click(button(workspace, "Collapse sidebar")) },
            { what: "rail More", until: () => !shell.sidebarExpanded && button(workspace, "Expand sidebar") && button(workspace, "More"),
              then: () => click(button(workspace, "More")) },
            { what: "rail menu opens", until: () => button(overlay, "Keyboard shortcuts"),
              then: () => events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1) },
            { what: "file takes right click", until: () => !shell.globalMenusOpen && file.visible, then: () => click(file, Qt.RightButton) },
            { what: "Download action", until: () => button(overlay, "Download"), then: () => click(button(overlay, "Download")) },
            { what: "file gets one download", until: () => downloads === 1 && !button(overlay, "Download"),
              then: () => {
                  file.offline = true
                  file.forceActiveFocus()
                  events.keyClick(Qt.Key_F10, Qt.ShiftModifier, -1)
              } },
            { what: "keyboard menu explains offline download", until: () => button(overlay, "Download") && !button(overlay, "Download").enabled,
              then: () => events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1) },
            { what: "compose to a sender", until: () => !button(overlay, "Download"),
              then: () => shell.compose.newMessageTo("lina@example.com") },
            { what: "To contains the sender", until: () => shell.compose.sheet.visible && shell.compose.sheet.recipients[0]?.email === "lina@example.com",
              then: () => click(button(overlay, "From")) },
            { what: "the From selector offers the other accounts", until: () => button(overlay, "Fastmail, sam@example.net"),
              then: () => click(button(overlay, "Fastmail, sam@example.net")) },
            { what: "the selected account sends the draft", until: () => shell.compose.sheet.fromAddress === shell.accounts.find(a => a.name === "Fastmail").address,
              then: () => shell.compose.sheet.close() },
            { what: "compose finishes closing", until: () => !shell.compose.sheet.visible },
            // The draft's toast lives 6 s, longer than a step: F6 and Esc close it before the end.
            { what: "the draft's toast opens", until: () => shell.toast.opened,
              then: () => events.keyClick(Qt.Key_F6, Qt.NoModifier, -1) },
            { what: "F6 moves the focus to the toast", until: () => button(overlay, "Open")?.activeFocus,
              then: () => events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1) },
            { what: "the toast closes", until: () => !shell.toast.visible }
        ]
    }
}
