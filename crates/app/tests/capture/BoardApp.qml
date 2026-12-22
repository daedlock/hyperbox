import QtCore
import QtQuick
import QtQuick.Templates as T
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Captures of the Board (MailBoard) on the real window in the demo. The out file's name picks the
// view, the theme, the layout and the window size; `layout:` lines name layout problems:
//   hb.py capture $PWD/crates/app/tests/capture/BoardApp.qml <dir>/board-dark-classic-1440x900.png 1440 900 dark
// Views: board, cursor (J), reading (a thread open), last (the last column's thread open), selected
// (threads of two columns checked), summary (the same with a thread open), hover, menu (a row's
// menu), sidebar (the panel closed), palette.
// States: HYPERBOX_DEMO_STATE=empty | loading | offline | fix-outlook | paged, with the view `board`.
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property string out: args[2]
    readonly property var parts: String(out).split("/").pop().replace(/\.png$/, "").match(/^(\w+)-(dark|light)-(classic|islands|inverted)-(\d+)x(\d+)/)
    readonly property string view: parts[1]
    readonly property int windowWidth: Number(parts[4])
    readonly property int windowHeight: Number(parts[5])

    Settings { id: look; location: AppInfo.settingsFile; category: "appearance" }
    Component.onCompleted: {
        look.setValue("mode", parts[2])
        look.setValue("theme", "hyperbox")
        look.setValue("layout", parts[3])
        look.sync()
        mainLoader.active = true
    }
    Loader { id: mainLoader; active: false; sourceComponent: Main {} }
    readonly property var main: mainLoader.item
    readonly property var shell: main?.contentItem.children[0].children.find(c => c.item && c.item.compose)?.item ?? null
    Item { id: probe; parent: test.main ? test.main.contentItem : null; readonly property var overlay: T.Overlay.overlay }
    LayoutAudit { id: audit }

    property double mark: 0
    function since(ms) { return Date.now() - mark > ms }
    function show() {
        const board = shell.board
        const columns = board.columnList()
        const last = columns[columns.length - 1]
        if (view === "cursor") shell.next()
        else if (view === "reading") open(columns[1], 0)
        else if (view === "last") open(last, 0)
        else if (view === "selected" || view === "summary") {
            if (view === "summary") open(columns[1], 0)
            columns[0].toggleRequested(1)
            columns[0].toggleRequested(2)
            columns[1].toggleRequested(2)
        } else if (view === "hover") columns[0].listView.itemAtIndex(1).forceState = "hover"
        else if (view === "menu") columns[0].threadMenuRequested(columns[0].threads.threadId(0), columns[0].listView.itemAtIndex(0), 120, 40, true)
        else if (view === "sidebar") shell.sidebarExpanded = false
        else if (view === "palette") shell.openCommandPalette("shortcut")
    }
    function open(column, row) {
        column.currentIndex = row
        column.threadOpened(row, -1)
    }
    StepDriver {
        windows: test.main ? [test.main] : []
        timeout: 14000
        steps: [
            { what: "the window is up", until: () => !!test.shell && test.main.visible && test.shell.nav.accounts.length === 3, then: () => {
                main.width = test.windowWidth
                main.height = test.windowHeight
                test.shell.sidebarExpanded = true
                test.shell.go(-1, "board", "")
                if (test.shell.compact) test.shell.showPage(1)
                test.mark = Date.now()
            } },
            { what: "the board has its rows", until: () => test.since(1500) && !!test.shell.board, then: () => {
                test.show()
                test.mark = Date.now()
            } },
            // Long enough for an open thread to be read.
            { what: "settled", until: () => test.since(2500), then: () => {
                audit.run(main, probe.overlay)
                main.contentItem.grabToImage(result => {
                    if (!result.saveToFile(test.out)) console.error("cannot write " + test.out)
                    Qt.exit(0)
                })
            } }
        ]
    }
}
