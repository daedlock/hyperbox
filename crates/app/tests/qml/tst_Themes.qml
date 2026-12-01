import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"
import "../../../ui/tests/support/reveal.js" as Scroll

// Run by crates/app/tests/qml.rs. The theme engine in the real window (docs/adr/0019): the picker
// shows one row until Show all; a click on a stock theme's tile puts its colors on the app, and the
// row keeps the theme in use after Show fewer; Add theme › New theme opens the editor beside the
// mail; New theme opens the editor beside the mail, a
// quick hue changes the accent at once, and Save and use keeps the theme and puts it in use; the
// card menu deletes it, and Undo brings it back; Paste from clipboard imports a base16 scheme.
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function findBy(item, test) {
        for (const c of item.children) {
            if (test(c)) return c
            const found = findBy(c, test)
            if (found) return found
        }
        return null
    }
    function find(item, text) {
        return findBy(item, c => c.visible && c.clicked !== undefined && (c.text === text || c.Accessible.name === text))
    }
    function click(item) {
        check(item !== null, "a control to click")
        if (!item) return
        Scroll.reveal(item)
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    TestEvent { id: events }
    TextEdit { id: clipboard; visible: false }

    Main { id: main }

    readonly property Item stage: main.contentItem.children[0]
    readonly property var settings: stage.children.find(c => c.item && c.item.removeDialog)?.item ?? null
    readonly property var section: settings ? findBy(settings, c => c.addButton !== undefined && c.cardMenu !== undefined) : null
    readonly property var editor: stage.children.find(c => c.item && c.item.madeVersion !== undefined)?.item ?? null
    readonly property var importer: stage.children.find(c => c.preview !== undefined) ?? null
    readonly property var list: Themes.listJson ? JSON.parse(Themes.listJson) : []
    property color accentBefore
    property string savedId

    function card(name) { return section ? findBy(section.grid, c => c.visible && c.Accessible.name === name && c.colors !== undefined) : null }
    function paletteOf(id) { return list.find(e => e.id === id)?.[main.contentItem.Theme.dark ? "dark" : "light"]?.palette }

    StepDriver {
        id: driver
        windows: [main]
        timeout: 4000
        steps: [
            { what: "the inbox loads and the themes are read", until: () => main.visible && Themes.listJson !== "" && JSON.parse(MailService.accountsJson).length > 0,
              then: () => {
                  check(test.list.filter(e => e.kind === "stock").length === 10, "ten stock themes")
                  check(test.list.every(e => (e.dark.fails?.length ?? 0) === 0 && (e.light.fails?.length ?? 0) === 0), "every stock theme meets the audit")
                  test.click(test.find(main.contentItem, "Settings"))
              } },
            { what: "Settings shows one row of themes", until: () => test.section !== null && test.card("Hyperbox") !== null && test.settings.parent.opacity === 1,
              then: () => {
                  check(test.card("Desktop"), "Hyperbox and Desktop come first")
                  check(test.section.shown.length === test.section.columns && test.card("Kanagawa") === null, "one row shows, got " + test.section.shown.length)
                  test.click(test.section.moreToggle)
              } },
            { what: "Show all shows every theme", until: () => test.card("Kanagawa") !== null,
              then: () => test.click(test.card("Kanagawa")) },
            { what: "a click on Kanagawa puts it in use", until: () => test.settings.appearance.theme === "stock:kanagawa" && test.card("Kanagawa").selected,
              then: () => test.click(test.section.moreToggle) },
            { what: "Show fewer keeps the theme in use in the row", until: () => !test.section.expanded && test.card("Kanagawa") !== null && test.section.shown.length === test.section.columns },
            { what: "Kanagawa's colors are on the app", until: () => Theme.current.startsWith("system-") && Qt.colorEqual(Theme.canvas, Theme.systemPalettes[Theme.current].canvas)
                      && Theme.systemPalettes[Theme.current].canvas === test.list.find(e => e.id === "stock:kanagawa")[Theme.current === "system-dark" ? "dark" : "light"].palette.canvas,
              then: () => {
                  test.accentBefore = Theme.accentSolid
                  test.click(test.section.addButton)
              } },
            { what: "the Add theme menu opens", until: () => test.section.addMenu.opened,
              then: () => test.click(test.find(test.section.addMenu.contentItem, "New theme…")) },
            { what: "New theme opens the editor beside the mail", until: () => test.editor !== null && test.editor.made !== null && !main.settingsOpen,
              then: () => {
                  check(test.editor.draft.name === "Untitled theme", "a new theme is untitled, got " + test.editor.draft.name)
                  test.click(test.find(test.editor, "Hue 152°"))
              } },
            { what: "a quick hue changes the accent at once", until: () => test.editor.dirty && test.editor.made && !Qt.colorEqual(Theme.accentSolid, test.accentBefore),
              then: () => test.click(test.find(test.editor, "Save and use")) },
            { what: "Save and use keeps the theme and puts it in use", until: () => test.settings !== null && test.settings.appearance.theme.startsWith("custom:") && test.editor === null && main.settingsOpen && test.card("Untitled theme") !== null,
              then: () => {
                  test.savedId = test.settings.appearance.theme
                  const c = test.card("Untitled theme")
                  check(c.selected, "the new card is selected")
                  check(c.result === "Saved", "the tile says Saved, got " + c.result)
                  // A right click opens the tile's menu, as its … button does.
                  events.mouseClick(c, c.width / 2, 20, Qt.RightButton, Qt.NoModifier, -1)
              } },
            { what: "the card menu opens", until: () => test.section.cardMenu.opened,
              then: () => test.click(test.find(test.section.cardMenu.contentItem, "Delete")) },
            { what: "Delete goes back to Hyperbox with Undo", until: () => test.settings.appearance.theme === "hyperbox" && !test.list.some(e => e.id === test.savedId)
                      && test.card("Untitled theme")?.deleted && (Theme.current === "dark" || Theme.current === "light"),
              then: () => {
                  test.click(test.find(test.card("Untitled theme"), "Undo"))
              } },
            { what: "Undo brings the theme back in use", until: () => test.list.some(e => e.id === test.savedId) && test.settings.appearance.theme === test.savedId,
              then: () => {
                  clipboard.text = "scheme: \"Gruvbox test\"\nauthor: \"example\"\nbase00: \"282828\"\nbase01: \"3c3836\"\nbase02: \"504945\"\nbase03: \"665c54\"\n"
                      + "base04: \"bdae93\"\nbase05: \"d5c4a1\"\nbase06: \"ebdbb2\"\nbase07: \"fbf1c7\"\nbase08: \"fb4934\"\nbase09: \"fe8019\"\nbase0A: \"fabd2f\"\n"
                      + "base0B: \"b8bb26\"\nbase0C: \"8ec07c\"\nbase0D: \"83a598\"\nbase0E: \"d3869b\"\nbase0F: \"d65d0e\"\n"
                  clipboard.selectAll()
                  clipboard.copy()
                  test.click(test.section.addButton)
              } },
            { what: "the Add theme menu opens for an import", until: () => test.section.addMenu.opened,
              then: () => test.click(test.find(test.section.addMenu.contentItem, "Paste from clipboard…")) },
            { what: "the clipboard text shows in the import dialog", until: () => test.importer.dialog.opened,
              then: () => {
                  check(test.importer.preview.name === "Gruvbox test", "the scheme's name, got " + test.importer.preview.name)
                  check(test.importer.dialog.title === "Import Gruvbox test", "the title names it, got " + test.importer.dialog.title)
                  test.click(test.find(test.importer.dialog.contentItem, "Import and use"))
              } },
            { what: "Import and use puts the imported theme in use", until: () => !test.importer.dialog.visible && test.list.some(e => e.name === "Gruvbox test" && e.id === test.settings.appearance.theme),
              then: () => check(test.card("Gruvbox test")?.result === "Imported", "the tile says Imported") }
        ]
    }
}
