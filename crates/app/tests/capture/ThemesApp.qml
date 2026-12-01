import QtCore
import QtQuick
import QtTest
import QtQuick.Templates as T
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Captures of the theme engine's screens (Hyperbox Screens canvas, artboards ThemePicker,
// ThemeEditor and ThemeImport) on the real window (Main.qml) in the demo. The out file's name picks
// the state, the mode and the window size:
//   TMPDIR=$(mktemp -d) hyperbox-capture file://$PWD/crates/app/tests/capture/ThemesApp.qml <dir>/picker-dark-1440x900.png 1440 900
// States: picker, picker-all (Show all), picker-stock (Nord in use), hover, add (the Add theme menu),
// menu (a card's menu), deleted, editor, editor-single,
// import, import-error. Run each with its own TMPDIR: the themes it saves stay in its home.
Item {
    id: test
    readonly property bool busy: true
    readonly property var args: Qt.application.arguments.filter(a => !a.startsWith("-qmljsdebugger="))
    readonly property string out: args[2]
    readonly property var parts: String(out).split("/").pop().replace(/\.png$/, "").match(/^([\w-]+)-(dark|light)-(\d+)x(\d+)$/)
    readonly property string state: parts[1]
    readonly property string mode: parts[2]
    readonly property int windowWidth: Number(parts[3])
    readonly property int windowHeight: Number(parts[4])

    // A theme of the person's own, with one single color below AAA, for the card and the editor.
    readonly property string moss: JSON.stringify({ format: "hyperbox-theme", version: 1, name: "Moss",
        dark: { accent: "oklch(0.80 0.12 150)", neutral: "oklch(0.20 0.02 150)", tokens: { "fg-subtle": "oklch(0.52 0.02 150)" } },
        light: { accent: "oklch(0.48 0.12 150)", neutral: "oklch(0.98 0.01 150)" } })
    readonly property string base16: "scheme: \"Everforest Hard\"\nauthor: \"example\"\nbase00: \"272e33\"\nbase01: \"2e383c\"\nbase02: \"414b50\"\nbase03: \"859289\"\n"
        + "base04: \"9da9a0\"\nbase05: \"d3c6aa\"\nbase06: \"e4e1cd\"\nbase07: \"fdf6e3\"\nbase08: \"e67e80\"\nbase09: \"e69875\"\nbase0A: \"dbbc7f\"\n"
        + "base0B: \"a7c080\"\nbase0C: \"83c092\"\nbase0D: \"7fbbb3\"\nbase0E: \"d699b6\"\nbase0F: \"9da9a0\"\n"

    Settings { id: look; location: AppInfo.settingsFile; category: "appearance" }
    Component.onCompleted: {
        look.setValue("mode", test.mode)
        look.setValue("theme", test.state === "picker-stock" ? "stock:nord" : test.state === "picker" ? "hyperbox" : "custom:moss-000001")
        look.setValue("themeLight", "")
        look.setValue("layout", "classic")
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
    TestEvent { id: input }
    TextEdit { id: clipboard; visible: false }

    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const child of item.children ?? []) {
            const hit = find(child, match)
            if (hit) return hit
        }
        return null
    }
    Item { id: probe; parent: test.main ? test.main.contentItem : null; readonly property var overlay: T.Overlay.overlay }
    function overlay() { return { visible: true, children: [main.contentItem, probe.overlay].filter(i => !!i) } }
    function section() { return find(main.contentItem, i => i.addButton !== undefined && i.cardMenu !== undefined) }
    function editor() { return find(main.contentItem, i => i.madeVersion !== undefined && i.draft !== undefined) }
    function importer() { return main.contentItem.children[0].children.find(c => c.preview !== undefined) }
    function card(name) { return find(section()?.grid, i => i.colors !== undefined && i.Accessible.name === name) }
    function button(item, text) { return find(item, i => i.clicked !== undefined && (i.text === text || i.Accessible.name === text)) }
    function shoot() {
        main.contentItem.grabToImage(result => {
            if (!result.saveToFile(test.out)) console.error("cannot write " + test.out)
            Qt.quit()
        })
    }
    property bool saved: false
    function prepare() {
        Themes.call(1, "save", JSON.stringify({ id: "moss-000001", theme: test.moss }))
    }
    function act() {
        const s = state
        if (s.startsWith("picker") || s === "menu" || s === "hover" || s === "add" || s === "deleted" || s.startsWith("import")) {
            main.openSettingsSection(qsTr("Appearance"))
        } else if (s.startsWith("editor")) {
            main.editTheme(main.contentItem.children[0].children.find(c => c.preview !== undefined).themes.entry("custom:moss-000001"), false)
        }
    }
    function act2() {
        const s = state
        if (s === "picker-all" || s === "menu-all") {
            section().expanded = true
        } else if (s === "hover") {
            input.mouseMove(card("Nord"), 40, 20, -1, Qt.NoButton, Qt.NoModifier)
        } else if (s === "add") {
            section().addButton.clicked()
        } else if (s === "menu") {
            const c = card("Moss")
            c.moreClicked()
        } else if (s === "deleted") {
            section().remove(section().themes.entry("custom:moss-000001"))
        } else if (s === "editor-single") {
            editor().singleColors = true
        } else if (s === "import") {
            clipboard.text = test.base16
            clipboard.selectAll()
            clipboard.copy()
            importer().start("clipboard")
        } else if (s === "import-error") {
            clipboard.text = "This text is no theme."
            clipboard.selectAll()
            clipboard.copy()
            importer().start("clipboard")
        }
        const sec = section()
        if (sec) {
            // The cards at the top of the page.
            const flick = (function up(i) { for (let p = i.parent; p; p = p.parent) if (p.contentY !== undefined) return p; return null })(sec)
            if (flick) flick.contentY = Math.max(0, sec.mapToItem(flick.contentItem, 0, 0).y - 24)
        }
    }

    property double mark: 0
    function since(ms) { return Date.now() - mark > ms }
    StepDriver {
        windows: test.main ? [test.main] : []
        timeout: 20000
        steps: [
            { what: "the window is up", until: () => !!test.main && !!test.main.contentItem && Themes.listJson !== "",
              then: () => { test.main.width = test.windowWidth; test.main.height = test.windowHeight; test.prepare() } },
            { what: "Moss is saved", until: () => Themes.listJson.includes("custom:moss-000001") && test.main.mailReady },
            { what: "the mail is there", until: () => !!test.main.mailReady, then: () => { test.act(); test.mark = Date.now() } },
            { what: "the page", until: () => test.since(900), then: () => { test.act2(); test.mark = Date.now() } },
            { what: "settled", until: () => test.since(1200), then: () => test.shoot() }
        ]
    }
}
