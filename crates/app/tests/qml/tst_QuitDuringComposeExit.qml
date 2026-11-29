import QtQuick
import Hyperbox
import "../../../ui/tests/support"

// Quit the demo's production window during the compose exit transition. The
// capture host is a second window, so end its event loop when Main has closed.
Item {
    id: test
    readonly property bool busy: driver.busy
    property bool closingWindow: false
    property bool windowClosed: false
    property var shell

    Loader { id: mainWindow; source: "qrc:/qt/qml/Hyperbox/qml/Main.qml" }
    Connections {
        target: mainWindow.item
        function onVisibleChanged() {
            if (!test.closingWindow || mainWindow.item.visible) return
            test.windowClosed = true
            Qt.callLater(Qt.quit)
        }
    }

    function shellOf(item) {
        if (item.compose && item.listPane) return item
        for (const child of item.children) {
            const found = shellOf(child)
            if (found) return found
        }
        return null
    }

    StepDriver {
        id: driver
        windows: [mainWindow.item]
        steps: [
            { what: "the window shows its accounts",
              until: () => mainWindow.item?.visible && (test.shell = test.shellOf(mainWindow.item.contentItem))?.nav.accounts.length,
              then: () => test.shell.compose.newMessageTo("sender@example.com") },
            // The last step quits the app; the driver ends the test on that quit.
            { what: "the sheet opens", until: () => test.shell.compose.sheet.opened,
              then: () => {
                  test.closingWindow = true
                  test.shell.compose.sheet.close()
                  test.shell.compose.quit()
                  // The close is synchronous; the host never destroys the test, so check it here.
                  if (!test.windowClosed) throw Error("the demo window never closed")
              } },
        ]
    }
}
