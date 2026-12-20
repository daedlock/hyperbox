import QtCore
import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// The app's window buttons (Windows, title bar hidden) on every page of the demo, at one window
// size: the mail (reader, drafts; a compact window's three pages), the calendar, each Settings
// section and Add account. The out file names the theme, the layout and the size; each still is
// <page>-<that name>.png beside it:
//   hb capture crates/app/tests/capture/WindowButtonsApp.qml /tmp/wb/dark-islands-1440x900.png 1440 900
// "maximized" shows the window maximized (give the offscreen platform a screen of the window's
// size: HYPERBOX_CAPTURE_PLATFORM=offscreen:configfile=<json>), "hover-close" and "hover-maximize"
// a button under the pointer, and fade-NN-TTTms-* the close button's fade-out, 8 times slower
// (run with QSG_USE_SIMPLE_ANIMATION_DRIVER=1). Before each still, every control under the
// buttons prints an "under:" line.
Item {
    id: test
    readonly property bool busy: driver.busy || pending > 0
    readonly property int timeout: 120000
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property string out: args[2]
    readonly property string folder: out.replace(/[^/]*$/, "")
    readonly property string name: out.split("/").pop().replace(/\.png$/, "")
    readonly property var parts: name.match(/^(dark|light)-(classic|islands|inverted)-(\d+)x(\d+)$/)
    readonly property int windowWidth: Number(parts[3])
    readonly property int windowHeight: Number(parts[4])
    property int pending: 0
    property int problems: 0

    Settings { id: look; location: AppInfo.settingsFile; category: "appearance" }
    Component.onCompleted: {
        look.setValue("mode", test.parts[1])
        look.setValue("theme", "hyperbox")
        look.setValue("layout", test.parts[2])
        look.setValue("motion", "full")
        look.sync()
        mainLoader.active = true
    }
    Loader {
        id: mainLoader
        active: false
        sourceComponent: Main { width: test.windowWidth; height: test.windowHeight }
    }
    readonly property var main: mainLoader.item
    readonly property var shell: main ? find(main.contentItem, i => i.compose !== undefined && i.readingVisible !== undefined) : null
    readonly property var chrome: main ? main.contentItem.children.find(c => c.appButtons !== undefined) : null
    readonly property var buttons: main ? main.contentItem.children.find(c => c.maximizeArea !== undefined) : null

    function find(item, match) {
        if (!item) return null
        if (match(item)) return item
        for (const child of item.children) {
            const found = find(child, match)
            if (found) return found
        }
        return null
    }

    property real since: 0
    function settled(ms) {
        if (!since) since = Date.now()
        if (Date.now() - since < ms) return false
        since = 0
        return true
    }

    // Every control a press would reach under the buttons: an item with a `clicked` signal or a
    // text cursor, shown and not cut off by a clipping parent.
    function under(page) {
        const area = Qt.rect(buttons.x, buttons.y, buttons.width, buttons.height)
        const found = []
        const walk = (item, clipRect) => {
            if (!item.visible || item.opacity === 0 || item === buttons) return
            const r = item.mapToItem(null, 0, 0, item.width, item.height)
            let clip = clipRect
            if (item.clip) {
                const x = Math.max(clip.x, r.x), y = Math.max(clip.y, r.y)
                clip = Qt.rect(x, y, Math.max(0, Math.min(clip.x + clip.width, r.x + r.width) - x),
                               Math.max(0, Math.min(clip.y + clip.height, r.y + r.height) - y))
                if (clip.width <= 0 || clip.height <= 0) return
            }
            const control = item.clicked !== undefined || item.cursorPosition !== undefined
            if (control && item.enabled && item.width > 0 && item.height > 0) {
                const x0 = Math.max(r.x, area.x, clip.x), y0 = Math.max(r.y, area.y, clip.y)
                const x1 = Math.min(r.x + r.width, area.x + area.width, clip.x + clip.width)
                const y1 = Math.min(r.y + r.height, area.y + area.height, clip.y + clip.height)
                if (x1 - x0 >= 1 && y1 - y0 >= 1) {
                    found.push(`${item.objectName || item.text || item.Accessible.name || String(item).split("(")[0]} at ${Math.round(r.x)},${Math.round(r.y)} ${Math.round(r.width)}x${Math.round(r.height)}`)
                    return
                }
            }
            for (const child of item.children) walk(child, clip)
        }
        walk(main.contentItem, Qt.rect(0, 0, main.width, main.height))
        for (const f of found) console.log(`under: ${page}-${name}: ${f}`)
        problems += found.length
    }
    function save(page) {
        under(page)
        pending++
        main.contentItem.grabToImage(r => {
            r.saveToFile(folder + page + "-" + name + ".png")
            pending--
        })
    }
    // `only` limits a page to the windows that have it (a compact window's Mailboxes).
    function still(page, setUp, until, only) {
        const has = () => only ? only() : true
        return [
            { what: page, then: () => { if (has()) setUp() } },
            { what: page + ": ready", timeout: 10000, until: () => !has() || (until ? until() : true) && test.settled(900), then: () => { if (has()) test.save(page) } },
            { what: page + ": saved", until: () => test.pending === 0 },
        ]
    }
    readonly property bool compact: !!shell && shell.compact
    TestEvent { id: events }
    function button(label) {
        return find(buttons, i => i.clicked !== undefined && i.text === label)
    }
    function hover(label) {
        const button = test.button(label)
        events.mouseMove(button, button.width / 2, button.height / 2, -1, Qt.NoButton, Qt.NoModifier)
    }

    Timer {
        id: strip
        property int frame: 0
        property real left: 0
        interval: 60
        repeat: true
        triggeredOnStart: true
        onTriggered: {
            const n = frame++
            const ms = Math.round((Date.now() - left) / 8)
            test.pending++
            test.main.contentItem.grabToImage(r => {
                r.saveToFile(`${test.folder}fade-${String(n).padStart(2, "0")}-${String(ms).padStart(3, "0")}ms-${test.name}.png`)
                test.pending--
            })
            if (frame >= 14) stop()
        }
    }

    StepDriver {
        id: driver
        windows: test.main ? [test.main] : []
        timeout: 15000
        steps: [
            { what: "the window is up", until: () => !!test.shell && !!test.chrome && test.settled(2000), then: () => {
                test.chrome.active = true
                test.chrome.appButtons = true
                test.main.width = test.windowWidth
                test.main.height = test.windowHeight
            } },
            ...test.still("inbox", () => { if (test.compact) test.shell.page = 1 }),
            ...test.still("reader", () => { if (test.compact) test.shell.page = 2 }),
            ...test.still("mailboxes", () => test.shell.page = 0, null, () => test.compact),
            ...test.still("drafts", () => { test.shell.goHere("drafts"); if (test.compact) test.shell.page = 1 }),
            ...test.still("inbox-again", () => { test.shell.goHere("inbox"); if (test.compact) test.shell.page = 2 }),
            ...test.still("hover-close", () => test.hover(qsTr("Close"))),
            ...test.still("hover-maximize", () => test.hover(qsTr("Maximize"))),
            { what: "the pointer leaves", then: () => events.mouseMove(test.main.contentItem, 300, 400, -1, Qt.NoButton, Qt.NoModifier) },
            ...test.still("calendar", () => test.main.requestWorkspace(true), () => test.main.displayingCalendar),
            ...test.still("settings", () => test.main.openSettingsSection(qsTr("General")), () => test.main.settingsOpen),
            ...[].concat(...["Appearance", "Accounts", "Notifications", "Privacy", "Booking", "AI", "Advanced", "About"]
                .map(section => test.still("settings-" + section.toLowerCase(), () => test.main.openSettingsSection(qsTr(section)), () => test.main.settingsOpen))),
            { what: "settings close", then: () => test.main.closeSettings() },
            { what: "settings closed", until: () => !test.main.settingsOpen && test.settled(600) },
            ...test.still("mail", () => test.main.requestWorkspace(false), () => !test.main.displayingCalendar),
            ...test.still("add-account", () => test.main.adding = true),
            { what: "add account closes", then: () => test.main.adding = false },
            { what: "add account closed", until: () => test.settled(800) },
            // The offscreen screen is smaller than the window: the window keeps its size, maximized.
            ...test.still("maximized", () => {
                test.main.showMaximized()
                test.main.width = test.windowWidth
                test.main.height = test.windowHeight
            }, () => test.buttons.maximized),
            ...test.still("hover-close-maximized", () => test.hover(qsTr("Close"))),
            { what: "the window is back", then: () => { test.main.showNormal(); events.mouseMove(test.main.contentItem, 300, 400, -1, Qt.NoButton, Qt.NoModifier) } },
            { what: "the pointer is on close", until: () => test.settled(600), then: () => test.hover(qsTr("Close")) },
            // The fade when the pointer leaves close, 8 times slower: 14 frames of the window from
            // the moment it leaves, each named with its time at normal speed (run with
            // QSG_USE_SIMPLE_ANIMATION_DRIVER=1, so the animation runs on the wall clock).
            { what: "close shows its hover", until: () => test.button(qsTr("Close")).hovered && test.settled(400), then: () => {
                Theme.motionScale = 8
                events.mouseMove(test.main.contentItem, 300, 400, -1, Qt.NoButton, Qt.NoModifier)
                strip.left = Date.now()
                strip.start()
            } },
            { what: "the frames are saved", timeout: 10000, until: () => !strip.running && test.pending === 0, then: () => Theme.motionScale = 1 },
            { what: "done", then: () => console.log(`under: ${test.name}: ${test.problems} control(s) under the buttons`) },
        ]
    }
}
