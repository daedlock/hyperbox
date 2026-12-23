// motion: it checks Theme.fade at full motion, a token function
import QtQuick
import Hyperbox.Ui

// Run by crates/app/tests/qml.rs. Each failed check prints an error, which fails the test.
Item {
    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }

    Component.onCompleted: {
        Theme.current = "dark"
        check(Theme.canvas.toString() === "#111115", "dark canvas is #111115, got " + Theme.canvas)
        Theme.current = "light"
        check(Theme.canvas.toString() === "#ffffff", "light canvas is #ffffff, got " + Theme.canvas)
        for (const id of Theme.themes) {
            Theme.current = id
            check(Theme.fg.a === 1 && Theme.canvas.a === 1, id + ": fg and canvas are opaque")
            check(Theme.shadow.card.layers.length > 0 && Theme.shadow.card.rings.length === 1, id + ": card shadow has layers and one ring")
            check(Theme.shadow.focus.rings.length === 2, id + ": focus has a gap ring and a color ring")
        }
        Theme.current = "no-such-theme"
        check(Theme.canvas.toString() === "#111115", "an unknown theme falls back to the first theme")
        Theme.current = "dark"

        Theme.motionScale = 1
        check(Theme.fade(Theme.duration.base) === 140, "fade at full motion is the duration")
        Theme.motionScale = 0
        check(Theme.fade(Theme.duration.base) === Theme.duration.exit, "fade at motion scale 0 is duration.exit")
        Theme.motionScale = 1

        check(Theme.text.title.font.pixelSize === 20 && Theme.text.title.lineHeight === 28 && Theme.text.title.font.weight === 600, "title style is 20/28 600")
        // QFont keeps letter spacing in 1/16 px steps: -0.2 px is stored as -0.1875.
        check(Math.abs(Theme.text.title.font.letterSpacing + 0.2) <= 1 / 16, "title letter spacing is -0.01em = -0.2px")
        check(Theme.easing.standard.length === 6 && Theme.easing.standard[4] === 1, "bezier curves end with 1, 1")
        check(Theme.radiusLg === 12 && Theme.space4 === 16 && Theme.rowCompact === 34, "static sizes")
    }
}
