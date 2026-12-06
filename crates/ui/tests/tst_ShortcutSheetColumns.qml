import QtQuick
import Hyperbox.Ui
import "support"

// Run by crates/app/tests/qml.rs. The shortcut sheet fits its window: in a 700 px window its
// groups go in two columns and no label is cut; at 1280 px every group has a column. Each key
// cap shows the platform's own label of the key (KeyLabel), and KeyLabel gives Qt's native text.
Item {
    id: test
    readonly property bool busy: driver.busy

    function check(ok, what) { if (!ok) throw Error(what) }
    // Every item under `root`, depth first.
    function walk(root, out = []) {
        for (const child of root.children) { out.push(child); walk(child, out) }
        return out
    }
    function named(root, type) { return walk(root).filter(i => String(i).startsWith(type)) }
    function grid() { return named(sheet.contentItem, "QQuickGridLayout")[0] }
    function checkFits(width) {
        check(grid().columns === (width < 1024 ? 2 : 4), `${width} px: ${grid().columns} columns`)
        check(sheet.y >= 16 && sheet.y + sheet.height <= window.height - 16, `${width} px: the sheet is inside the window, y ${sheet.y} height ${sheet.height}`)
        check(sheet.contentItem.width <= window.width - 32, `${width} px: the card is inside the window, ${sheet.contentItem.width} wide`)
        const cut = named(sheet.contentItem, "Label_QMLTYPE").filter(l => l.truncated).map(l => l.text)
        check(cut.length === 0, `${width} px: cut labels: ${cut.join(", ")}`)
        for (const kbd of named(sheet.contentItem, "Kbd_QMLTYPE")) {
            const shown = kbd.children.filter(c => c.contentItem).map(c => c.contentItem.text)
            check(shown.join("|") === KeyLabel.caps(kbd.keys).join("|"), `${kbd.keys} shows ${shown.join(" ")}`)
        }
    }

    Window {
        id: window
        width: 700
        height: 900
        visible: true
        color: Theme.surface
        ShortcutSheet { id: sheet }
    }

    StepDriver {
        id: driver
        windows: [window]
        steps: [
            { what: "the labels are the platform's", then: () => {
                // Qt's native text; the words on a Linux keyboard, the symbols on a Mac keyboard.
                if (Qt.platform.os === "linux") {
                    check(KeyLabel.native("Ctrl+N") === "Ctrl+N", "native Ctrl+N: " + KeyLabel.native("Ctrl+N"))
                    check(KeyLabel.caps("Shift Ctrl Enter").join("|") === "Ctrl|Shift|Enter", "caps in Qt's order: " + KeyLabel.caps("Shift Ctrl Enter"))
                } else if (Qt.platform.os === "osx") {
                    check(KeyLabel.native("Ctrl+N") === "⌘N", "native Ctrl+N: " + KeyLabel.native("Ctrl+N"))
                    check(KeyLabel.caps("Shift Ctrl Enter").join("|") === "⇧|⌘|↵", "caps in Qt's order: " + KeyLabel.caps("Shift Ctrl Enter"))
                }
                check(KeyLabel.caps("Page Up").length === 1, "Page Up is one cap")
                check(KeyLabel.caps("G I").join("|") === "G|I", "two keys stay two caps: " + KeyLabel.caps("G I"))
                check(KeyLabel.text("Ctrl ,") === KeyLabel.caps("Ctrl ,").join(" "), "text joins the caps")
                sheet.open()
            } },
            { what: "the sheet opens at 700 px", until: () => sheet.opened, then: () => { checkFits(700); sheet.close() } },
            { what: "the sheet closes", until: () => !sheet.visible, then: () => window.width = 1280 },
            { what: "the window is 1280 px", until: () => window.width === 1280, then: () => sheet.open() },
            { what: "the sheet opens at 1280 px", until: () => sheet.opened, then: () => { checkFits(1280); sheet.close() } },
            { what: "the sheet closes again", until: () => !sheet.visible },
        ]
    }
}
