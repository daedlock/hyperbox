import QtQuick
import Hyperbox
import Hyperbox.Ui

// Run by crates/app/tests/qml.rs. DesktopTheme reads the desktop on a thread and gives both System
// palettes in the shape of Theme's own; Theme uses them for the System themes only.
Item {
    // A singleton is made on first use: use it at load, as Main.qml does, so the read starts now.
    readonly property bool ready: DesktopTheme.ready

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }

    function verify() {
        check(DesktopTheme.ready, "the desktop is read within 400 ms")
        check(DesktopTheme.motionScale >= 0 && DesktopTheme.motionScale <= 1, "motion scale in 0…1, got " + DesktopTheme.motionScale)
        const palettes = JSON.parse(DesktopTheme.palettesJson)
        const want = Object.keys(Theme._palettes.dark).sort().join()
        for (const id of ["system-dark", "system-light"])
            check(palettes[id] && Object.keys(palettes[id]).sort().join() === want, id + " has every palette key")

        // A run-time palette replaces the System theme's colors, and no other theme's.
        const custom = Object.assign({}, palettes["system-dark"], { canvas: "#123456" })
        Theme.systemPalettes = { "system-dark": custom }
        Theme.current = "system-dark"
        check(Qt.colorEqual(Theme.canvas, "#123456"), "system-dark uses the run-time palette, got " + Theme.canvas)
        Theme.current = "dark"
        check(Qt.colorEqual(Theme.canvas, Theme._palettes.dark.canvas), "dark keeps its own palette")
        Theme.systemPalettes = {}
        Theme.current = "system-dark"
        check(Qt.colorEqual(Theme.canvas, Theme._palettes["system-dark"].canvas), "without a run-time palette, the tokens' palette")
        Theme.current = "dark"
    }

    Timer {
        running: true
        interval: 400
        onTriggered: parent.verify()
    }
}
