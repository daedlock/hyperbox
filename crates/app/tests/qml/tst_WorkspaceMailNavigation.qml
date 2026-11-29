import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Mail keeps its reader and its open draft across a workspace change. The medium panel floats
// beside the rail (sidebar.md S4) and gives keyboard focus back to its original control.
Item {
    id: test
    readonly property bool busy: driver.busy
    property real readerThread: -1
    property int cancelRequests: 0
    property int retryReason: -1
    property string draftId: ""
    property real accountId: -1
    property var savedDraft
    Connections {
        target: Composer
        function onDraftOpened(json) { test.savedDraft = JSON.parse(json) }
    }
    readonly property var sheet: shell.compose.sheet
    TestEvent { id: events }
    RailedShell {
        id: workspace
        width: test.width
        height: test.height
        Component.onCompleted: shell.sidebarExpanded = true
    }
    readonly property var shell: workspace.shell
    Connections {
        target: workspace.shell
        function onMailRequested() { test.cancelRequests++ }
        function onCalendarRequested(reason) {
            test.retryReason = reason
            test.check(workspace.shell.prepareWorkspaceLeave(reason), "retry could not save the corrected draft")
        }
    }

    function control(parent, name) {
        if (!parent || !parent.visible || !parent.enabled) return null
        if (parent.objectName === name) return parent
        for (const child of parent.children) {
            const found = control(child, name)
            if (found) return found
        }
        return null
    }
    function click(button) {
        events.mouseClick(button, button.width / 2, button.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function check(ok, reason) {
        if (!ok) throw Error(reason)
    }
    StepDriver {
        id: driver
        interval: 25
        timeout: 3250
        steps: [
            { what: "the docked shell opens a thread", until: () => shell.thread && shell.docked,
              then: () => {
                  readerThread = shell.currentThread
                  shell.toggleSidebar()
              } },
            { what: "the rail shows with focus on its toggle", until: () => control(workspace, "workspaceToggle")?.activeFocus && shell.listPane.mapToItem(workspace, 0, 0).x === Theme.railWidth,
              then: () => {
                  const button = control(workspace, "workspaceToggle")
                  workspace.width = Theme.widthExpanded - 1
                  button.forceActiveFocus(Qt.TabFocusReason)
                  events.keyClick(Qt.Key_L, Qt.NoModifier, -1)
              } },
            { what: "L opens the drawer", until: () => shell.sidebarOverlay.opened,
              then: () => {
                  check(shell.sidebarOverlay.x === 0 && shell.sidebarOverlay.width === Theme.sidebarWidth, "drawer geometry")
                  const focused = shell.sidebarOverlay.contentItem.Window.activeFocusItem
                  check(focused?.current === true && focused.text === "Unified Inbox", "the drawer focuses the selected mailbox, got " + focused?.text)
                  events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
              } },
            { what: "Esc closes the drawer to its toggle", until: () => !shell.sidebarOverlay.visible && control(workspace, "workspaceToggle")?.activeFocus,
              then: () => {
                  shell.calendarPending = true
                  check(!shell.listPane.enabled && !shell.readerPane.enabled && !shell.mailKeys, "cold Mail still accepts input")
                  click(control(workspace, "railMail"))
                  check(cancelRequests === 1, "Mail button could not cancel cold Calendar")
                  shell.calendarPending = false
                  workspace.width = Theme.widthMedium - 1
                  shell.showPage(2)
                  shell.toggleSidebar()
              } },
            { what: "compact Mail shows its Mailboxes page", until: () => shell.page === 0 && control(workspace, "railMail"),
              then: () => {
                  check(shell.prepareWorkspaceLeave(), "could not leave compact Mail")
                  shell.workspaceActive = false
                  shell.workspaceActive = true
                  shell.restoreWorkspaceFocus()
                  check(shell.page === 2 && shell.currentThread === readerThread, "compact Mail lost the reader")
                  shell.compose.newMessage()
              } },
            { what: "the new draft opens", until: () => sheet.opened && shell.compose.sheetState,
              then: () => {
                  sheet.bodyEditor.insert(0, "Unsent workspace draft")
                  sheet.bodyEditor.cursorPosition = 6
                  sheet.bodyEditor.forceActiveFocus()
                  draftId = shell.compose.sheetState.draftId
                  check(shell.prepareWorkspaceLeave(), "draft was not saved on a workspace change")
                  shell.workspaceActive = false
              } },
            { what: "leaving Mail hides the draft", until: () => !sheet.visible,
              then: () => {
                  check(shell.compose.sheetSuspended && shell.compose.sheetState?.draftId === draftId, "draft was closed")
                  shell.workspaceActive = true
                  shell.restoreWorkspaceFocus()
              } },
            { what: "back in Mail the draft opens again", until: () => sheet.opened,
              then: () => {
                  check(sheet.bodyEditor.getText(0, sheet.bodyEditor.length) === "Unsent workspace draft", "draft text changed")
                  check(sheet.bodyEditor.activeFocus && sheet.bodyEditor.cursorPosition === 6, "draft caret or focus lost")
                  check(shell.compose.sheetState.draftId === draftId, "Mail created a duplicate draft")
                  Composer.openDraft(draftId)
              } },
            { what: "the saved draft opens", until: () => savedDraft,
              then: () => {
                  check(savedDraft.text === "Unsent workspace draft",
                        "durable Mail draft lost the latest typed text")
                  sheet.close()
                  workspace.width = Theme.widthExpanded - 1
                  Theme.motionScale = 1
              } },
            { what: "the draft closes", until: () => !sheet.visible,
              then: () => click(control(workspace, "workspaceToggle")) },
            // Acts while the drawer slides in: its motion schedules a polish on every frame.
            { what: "the drawer is mid-way", layout: false, until: () => shell.sidebarOverlay.progress > 0 && shell.sidebarOverlay.progress < 1,
              then: () => {
                  check(shell.listPane.mapToItem(workspace, 0, 0).x === Theme.railWidth, "the floating panel reflowed the message list")
                  events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
                  events.keyClick(Qt.Key_L, Qt.NoModifier, -1)
              } },
            { what: "the reversed drawer opens", until: () => shell.sidebarOverlay.opened,
              then: () => {
                  check(shell.sidebarOverlay.x === 0, "reversed drawer missed its endpoint")
                  events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
              } },
            // Turns off motion while the drawer slides out: its motion schedules a polish on every frame.
            { what: "the drawer starts to close", layout: false, until: () => shell.sidebarOverlay.progress < 1,
              then: () => {
                  Theme.motionScale = 0
                  check(shell.sidebarOverlay.progress === 0, "reduced motion did not settle drawer")
              } },
            { what: "the drawer hides", until: () => !shell.sidebarOverlay.visible,
              then: () => {
                  Theme.motionScale = 1
                  workspace.width = test.width
              } },
            { what: "the toggle shows", until: () => control(workspace, "workspaceToggle"),
              then: () => click(control(workspace, "workspaceToggle")) },
            { what: "a click expands the sidebar", until: () => control(workspace, "workspaceToggle")?.activeFocus && shell.sidebarExpanded,
              then: () => {
                  check(!control(workspace, "workspaceToggle").visualFocus, "pointer toggle painted a keyboard focus ring")
                  events.keyClick(Qt.Key_L, Qt.NoModifier, -1)
              } },
            { what: "L collapses the sidebar", until: () => control(workspace, "workspaceToggle")?.activeFocus && !shell.sidebarExpanded,
              then: () => {
                  check(control(workspace, "workspaceToggle").visualFocus, "keyboard toggle lost its focus ring")
                  shell.compose.newMessage()
              } },
            { what: "a second draft opens", until: () => sheet.opened,
              then: () => {
                  accountId = shell.compose.sheetState.account
                  sheet.bodyEditor.insert(0, "Keep this draft if saving fails")
                  shell.compose.sheetState = Object.assign({}, shell.compose.sheetState, {account: -1})
                  check(!shell.prepareWorkspaceLeave(), "switched away after sender became unavailable")
              } },
            { what: "the draft error opens", until: () => shell.workspaceDraftError.opened,
              then: () => {
                  check(sheet.visible && !shell.compose.sheetSuspended, "failed save dismissed the editor")
                  events.keyClick(Qt.Key_Escape, Qt.NoModifier, -1)
              } },
            { what: "Esc keeps editing", until: () => !shell.workspaceDraftError.visible,
              then: () => {
                  check(sheet.bodyEditor.getText(0, sheet.bodyEditor.length).includes("Keep this draft if saving fails"), "Keep editing lost text")
                  check(!shell.prepareWorkspaceLeave(Qt.MouseFocusReason), "missing sender no longer blocks retry")
              } },
            { what: "the draft error opens again", until: () => shell.workspaceDraftError.opened,
              then: () => {
                  shell.compose.sheetState = Object.assign({}, shell.compose.sheetState, {account: accountId})
                  shell.workspaceDraftError.confirm()
              } },
            { what: "retry saves the draft and leaves Mail", until: () => retryReason >= 0 && !sheet.visible,
              then: () => check(retryReason === Qt.MouseFocusReason, "saving a draft on retry changed activation provenance") },
            // The retry leaves a toast open; the driver waits for open popups at the end.
            { what: "the toast closes", then: () => shell.toast.dismiss() },
            { what: "the toast is closed", until: () => !shell.toast.visible },
        ]
    }
}
